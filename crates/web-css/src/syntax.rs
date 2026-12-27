use web_dom::Error::{Limit, Unsupported};
use web_dom::Result;

use crate::selector::{Parsed, SelectorError};
use SelectorError::Invalid;

fn stylesheet_error(error: SelectorError) -> web_dom::Error {
    match error {
        Invalid => Unsupported("CSS string"),
        SelectorError::Failed(error) => error,
    }
}

fn find_unquoted(input: &str, matches: impl FnMut(char, &str) -> bool) -> Result<Option<usize>> {
    scan(input, matches).map_err(stylesheet_error)
}

fn scan(input: &str, mut matches: impl FnMut(char, &str) -> bool) -> Parsed<Option<usize>> {
    let mut chars = input.char_indices();
    while let Some((index, c)) = chars.next() {
        match c {
            '\'' | '"' => loop {
                match chars.next() {
                    Some((_, quote)) if quote == c => break,
                    Some((_, '\\')) => {
                        if !matches!(chars.next(), Some((_, '\\' | '\'' | '"'))) {
                            return Err(Unsupported("CSS string escape").into());
                        }
                    }
                    Some((_, '\n' | '\r' | '\x0c')) | None => return Err(Invalid),
                    Some((_, '\0')) => return Err(Unsupported("CSS string").into()),
                    _ => {}
                }
            },
            '\\' => return Err(Unsupported("CSS escape").into()),
            _ if matches(c, chars.as_str()) => return Ok(Some(index)),
            _ => {}
        }
    }
    Ok(None)
}

pub(super) fn uncomment(input: &str) -> Result<String> {
    selector_source(input).map_err(stylesheet_error)
}

// A comment terminates a token without emitting whitespace. NUL cannot
// occur in preprocessed CSS. Reject raw NUL outside comments so input
// cannot manufacture this internal separator.
pub(super) const BOUNDARY: char = '\0';

pub(super) fn is_name_code_point(c: char) -> bool {
    !c.is_ascii() || c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

fn needs_boundary(left: &str, right: &str) -> bool {
    let (Some(a), Some(b)) = (left.chars().next_back(), right.chars().next()) else { return false; };
    // Names, dimensions, hashes, at-keywords, functions and percentages.
    if is_name_code_point(b) && (is_name_code_point(a) || matches!(a, '#' | '@'))
        || is_name_code_point(a) && b == '('
        || a.is_ascii_digit() && b == '%' {
        return true;
    }
    // Signs and decimal points can start a number. A sign can also
    // complete an exponent, as in 1e/**/+2.
    let number = |s: &str| s.strip_prefix('.').unwrap_or(s).starts_with(|c: char| c.is_ascii_digit());
    if matches!(a, '+' | '-') && number(right) || a == '.' && b.is_ascii_digit()
        || a.is_ascii_digit() && b == '.' && number(right)
        || matches!(a, 'e' | 'E') && b == '+' && number(&right[1..]) {
        return true;
    }
    matches!(a, '~' | '|' | '^' | '$' | '*') && b == '='
}

pub(super) fn selector_source(mut input: &str) -> Parsed<String> {
    let mut out = String::with_capacity(input.len());
    while let Some(start) = scan(input, |c, rest| c == BOUNDARY || c == '/' && rest.starts_with('*'))? {
        out.push_str(&input[..start]);
        input = &input[start..];
        if input.starts_with(BOUNDARY) { return Err(Unsupported("CSS NUL").into()); }
        while let Some(comment) = input.strip_prefix("/*") {
            input = comment.split_once("*/").ok_or(Unsupported("CSS comment"))?.1;
        }
        if needs_boundary(&out, input) { out.push(BOUNDARY); }
    }
    out.push_str(input);
    Ok(out)
}

pub(super) fn block(input: &str, open: char) -> Result<(&str, &str)> {
    let invalid = Unsupported("CSS conditional block");
    let input = input.strip_prefix(open).ok_or(invalid)?;
    let mut stack = [' '; 32];
    let mut depth = 0;
    let end = find_unquoted(input, |c, _| {
        let close = match c {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            ')' | ']' | '}' => {
                if depth == 0 || stack[depth - 1] != c { return true; }
                depth -= 1;
                return false;
            }
            _ => return false,
        };
        if depth == stack.len() { return true; }
        stack[depth] = close;
        depth += 1;
        false
    })?.ok_or(invalid)?;
    let (body, tail) = input.split_at(end);
    if tail.starts_with(['(', '[', '{']) { return Err(Limit); }
    if depth != 0 { return Err(invalid); }
    let close = if open == '(' { ')' } else { '}' };
    Ok((body.trim_ascii(), tail.strip_prefix(close).ok_or(invalid)?.trim_ascii_start()))
}

pub(super) fn only_strings(input: &str) -> bool {
    matches!(find_unquoted(input, |c, _| !c.is_ascii_whitespace()), Ok(None))
}

// The surrounding block has already checked balanced delimiters.
pub(super) fn has_top_level_semicolon(input: &str) -> Result<bool> {
    let mut depth = 0usize;
    Ok(find_unquoted(input, |c, _| {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => return true,
            _ => {}
        }
        false
    })?.is_some())
}

pub(super) fn selector_part(input: &str) -> Parsed<(&str, &str)> {
    split_selector(input, |c| matches!(c, ',' | ')'))
}

fn split_selector(input: &str, boundary: impl Fn(char) -> bool) -> Parsed<(&str, &str)> {
    let mut closing = [' '; 16];
    let mut depth = 0;
    let end = scan(input, |c, _| {
        if depth == 0 && boundary(c) { return true; }
        let close = match c {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            _ => {
                if depth != 0 && closing[depth - 1] == c { depth -= 1; }
                return false;
            }
        };
        if depth == closing.len() { return true; }
        closing[depth] = close;
        depth += 1;
        false
    })?.unwrap_or(input.len());
    let (part, tail) = input.split_at(end);
    if depth != 0 && !tail.is_empty() { return Err(Limit.into()); }
    if depth != 0 { return Err(Invalid); }
    Ok((part.trim_ascii(), tail))
}

pub(super) fn selector_list(mut input: &str, mut selector: impl FnMut(&str) -> Parsed<()>) -> Parsed<()> {
    loop {
        let (part, tail) = selector_part(input)?;
        if part.is_empty() { return Err(Invalid); }
        selector(part)?;
        if tail.is_empty() { return Ok(()); }
        input = tail.strip_prefix(',').ok_or(Invalid)?;
    }
}

pub(super) fn rule(input: &str) -> Result<Option<(&str, &str, &str)>> {
    // CSS Syntax consumes component values until a top-level block.
    // An unclosed function or bracket consumes the remaining input.
    let (prelude, rest) = match split_selector(input, |c| matches!(c, '{' | '}')) {
        Ok(parts) => parts,
        Err(Invalid) => return Ok(None),
        Err(SelectorError::Failed(error)) => return Err(error),
    };
    if rest.is_empty() { return Ok(None); }
    let (body, tail) = block(rest, '{')?;
    Ok(Some((prelude, body, tail)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_punctuation_and_comment_text_reach_the_selector_parser() -> Result<()> {
        let first = "[a='x /* foo */ y']";
        let second = r#"[title="a, {b} /* } */ ; 'xy'"]"#;
        let third = r#"[a='λ\'\\,µ /*']"#;
        let input = format!(r#"/* " */ {first}, /* ' */ {second},{third}{{width:1px}} /* tail */ b{{}}"#);
        let source = uncomment(&input)?;
        let mut expected = [first, second, third].into_iter();
        let (prelude, body, tail) = rule(&source)?.unwrap();
        selector_list(prelude, |part| {
            assert_eq!(expected.next(), Some(part));
            Ok(())
        }).unwrap();
        assert_eq!(expected.next(), None);
        assert_eq!(body, "width:1px");
        assert_eq!(tail, "b{}");
        Ok(())
    }

    #[test]
    fn logical_selector_lists_only_split_at_their_own_commas() -> Result<()> {
        let first = r#":is([x="),\"],{"], :not(a,b), .x[a, #b])"#;
        let second = ":where(.y, :is(a, b))";
        let source = format!("{first},{second}{{color:red}} p{{}}");
        let mut expected = [first, second].into_iter();
        let (prelude, body, tail) = rule(&source)?.unwrap();
        selector_list(prelude, |part| {
            assert_eq!(expected.next(), Some(part));
            Ok(())
        }).unwrap();
        assert_eq!(expected.next(), None);
        assert_eq!(body, "color:red");
        assert_eq!(tail, "p{}");
        for bad in [":is(a,b {} p{})", "p:where([x,y){}", ":is(a,b{color:red} q{}"] {
            assert_eq!(rule(bad)?, None, "{bad}");
        }
        assert_eq!(selector_list(rule("p:not(a)){}")?.unwrap().0, |_| Ok(())), Err(Invalid));
        Ok(())
    }

    #[test]
    fn quoted_closing_brace_cannot_end_a_declaration_block() -> Result<()> {
        let source = uncomment("p{content:'} a{height:0}';width:2px} div{}")?;
        let (_, body, tail) = rule(&source)?.unwrap();
        assert_eq!(body, "content:'} a{height:0}';width:2px");
        assert_eq!(tail, "div{}");
        assert!(matches!(crate::declarations(body), Err(Unsupported("CSS declaration string"))));
        Ok(())
    }

    #[test]
    fn malformed_strings_comments_and_lists_do_not_consume_other_rules() {
        for input in [
            "a[title='x]{}", "[a=\"x\n\"]{}", "'x\\", "[a='x\\2c y']{}", "a\\,b{}", "a{ /*",
            "p\0q", "[x='\0']", "a{width:1\0px}",
        ] {
            assert!(matches!(uncomment(input), Err(Unsupported(_))), "{input}");
        }
        for input in ["a,", ",a", "a,,b", "a{", "a{title:'}"] {
            assert_eq!(selector_list(input, |_| Ok(())), Err(Invalid), "{input}");
        }
        for input in ["a}", "a{", "a{title:'}"] {
            assert!(matches!(rule(input), Err(Unsupported(_))), "{input}");
        }
    }

    #[test]
    fn removed_comments_still_spend_the_aggregate_byte_budget() -> Result<()> {
        let mut styles = crate::Styles::default();
        styles.add("/**/".repeat(crate::STYLE_BYTES / 4).as_bytes())?;
        assert_eq!(styles.add(b"x"), Err(Limit));
        Ok(())
    }

    #[test]
    fn comments_neither_merge_tokens_nor_create_descendants() -> Result<()> {
        for (input, expected) in [
            ("p/**/.box", "p.box"), ("p/**//**/ .box", "p .box"),
            ("p /**//**/.box", "p .box"), ("[x/**/~=a]", "[x~=a]"),
            ("p/**/+/**/.other", "p+.other"), ("./**/box", ".box"),
            ("p/*\0*/.box", "p.box"), ("a/**/b", "a\0b"), ("#/**/probe", "#\0probe"),
            ("[x~/**/=a]", "[x~\0=a]"), ("1/**/.2", "1\0.2"), ("1e/**/+2", "1e\0+2"),
            ("1e+/**/2", "1e+\x002"), ("1/**/%", "1\0%"), ("+/**/3px", "+\x003px"),
            ("1/**//**/px", "1\0px"), ("rgb/**/(0 0 0)", "rgb\0(0 0 0)"),
            ("é/**/x", "é\0x"), ("@/**/supports", "@\0supports"),
        ] {
            assert_eq!(uncomment(input)?, expected, "{input}");
        }
        for body in [
            "color:r/**/ed", "wid/**/th:0", "width:+/**/3px", "color:rgb(1e/**/+2 0 0)",
            "width:1/**/px", "width:1e/**/-2px", "height:./**/8px", "height:2/**/%",
            "color:#/**/f00", "color:rgb/**/(255 0 0)", "color:red!im/**/portant",
        ] {
            assert!(matches!(crate::declarations(&uncomment(body)?), Err(Unsupported(_))), "{body}");
        }
        Ok(())
    }
}
