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

pub(super) fn selector_source(mut input: &str) -> Parsed<String> {
    let mut out = String::new();
    while let Some(start) = scan(input, |c, rest| c == '/' && rest.starts_with('*'))? {
        out.push_str(&input[..start]);
        let (_, right) = input[start + 2..].split_once("*/").ok_or(Unsupported("CSS comment"))?;
        // A comment can separate a condition keyword from the next
        // parenthesis without turning the keyword into a function.
        let at_supports = out.get(out.len().saturating_sub("@supports".len())..)
            .is_some_and(|s| s.eq_ignore_ascii_case("@supports"));
        if at_supports || (right.starts_with('(') && out.ends_with(|c: char| c.is_ascii_alphabetic())) {
            out.push(' ');
        }
        // Removing a comment must not create a signed number, exponent or ~= operator.
        let after_plus = right.strip_prefix('+').or_else(|| out.ends_with('+').then_some(right));
        let sibling = out.ends_with('~') && !right.starts_with('=')
            || after_plus.is_some_and(|s| !s.strip_prefix('.').unwrap_or(s).starts_with(|c: char| c.is_ascii_digit()));
        if !sibling && !out.ends_with([' ', '\t', '\n', '\r', '\x0c', '{', '}', ';', ':', ',', '>', '(', ')'])
            && !out.is_empty() && !right.starts_with([' ', '\t', '\n', '\r', '\x0c', '{', '}', ';', ':', ',', '>', '~', ')'])
            && !right.is_empty() {
            return Err(Unsupported("comment within CSS token sequence").into());
        }
        input = right;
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
            "[x~/**/=a]{}", "a{width:+/**/3px}", "a{color:rgb(1e/**/+2 0 0)}",
            "ab/**/cd{}", "a{wid/**/th:0}",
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
}
