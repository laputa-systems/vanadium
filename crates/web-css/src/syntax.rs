use web_dom::Error::{Limit, Unsupported};
use web_dom::Result;

fn find_unquoted(input: &str, mut matches: impl FnMut(char, &str) -> bool) -> Result<Option<usize>> {
    let mut chars = input.char_indices();
    while let Some((index, c)) = chars.next() {
        match c {
            '\'' | '"' => loop {
                match chars.next() {
                    Some((_, quote)) if quote == c => break,
                    Some((_, '\\')) => {
                        if !matches!(chars.next(), Some((_, '\\' | '\'' | '"'))) {
                            return Err(Unsupported("CSS string escape"));
                        }
                    }
                    Some((_, '\0' | '\n' | '\r' | '\x0c')) | None => return Err(Unsupported("CSS string")),
                    _ => {}
                }
            },
            '\\' => return Err(Unsupported("CSS escape")),
            _ if matches(c, chars.as_str()) => return Ok(Some(index)),
            _ => {}
        }
    }
    Ok(None)
}

pub(super) fn uncomment(mut input: &str) -> Result<String> {
    let mut out = String::new();
    while let Some(start) = find_unquoted(input, |c, rest| c == '/' && rest.starts_with('*'))? {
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
            return Err(Unsupported("comment within CSS token sequence"));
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

pub(super) fn selector_part(input: &str) -> Result<(&str, &str)> {
    let mut closing = [' '; 16];
    let mut depth = 0;
    let end = find_unquoted(input, |c, _| {
        match c {
            '(' | '[' => {
                if depth == closing.len() { return true; }
                closing[depth] = if c == '(' { ')' } else { ']' };
                depth += 1;
            }
            ')' | ']' if depth != 0 && closing[depth - 1] == c => depth -= 1,
            ',' | ')' if depth == 0 => return true,
            '{' | '}' => return true,
            _ => {}
        }
        false
    })?.unwrap_or(input.len());
    let (part, tail) = input.split_at(end);
    if tail.starts_with(['(', '[']) { return Err(Limit); }
    if depth != 0 { return Err(Unsupported("unclosed CSS selector block")); }
    Ok((part.trim_ascii(), tail))
}

pub(super) fn selector_list(mut input: &str, mut selector: impl FnMut(&str) -> Result<()>) -> Result<Option<&str>> {
    loop {
        let (part, tail) = selector_part(input)?;
        if part.is_empty() || tail.starts_with(['}', ')']) {
            return Err(Unsupported("CSS selector list"));
        }
        selector(part)?;
        if tail.is_empty() { return Ok(None); }
        if let Some(rest) = tail.strip_prefix('{') { return Ok(Some(rest)); }
        input = &tail[1..];
    }
}

pub(super) fn rule(input: &str, selector: impl FnMut(&str) -> Result<()>) -> Result<(&str, &str)> {
    let rest = selector_list(input, selector)?.ok_or(Unsupported("CSS rule"))?;
    let close = find_unquoted(rest, |c, _| c == '}')?.ok_or(Unsupported("unterminated CSS rule"))?;
    Ok((&rest[..close], rest[close + 1..].trim_ascii_start()))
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
        let (body, tail) = rule(&source, |part| {
            assert_eq!(expected.next(), Some(part));
            Ok(())
        })?;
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
        let (body, tail) = rule(&source, |part| {
            assert_eq!(expected.next(), Some(part));
            Ok(())
        })?;
        assert_eq!(expected.next(), None);
        assert_eq!(body, "color:red");
        assert_eq!(tail, "p{}");
        for bad in [":is(a,b {} p{})", "p:not(a)){}", "p:where([x,y){}", ":is(a,b{color:red} q{}"] {
            assert!(matches!(rule(bad, |_| Ok(())), Err(Unsupported(_))), "{bad}");
        }
        Ok(())
    }

    #[test]
    fn quoted_closing_brace_cannot_end_a_declaration_block() -> Result<()> {
        let source = uncomment("p{content:'} a{height:0}';width:2px} div{}")?;
        let (body, tail) = rule(&source, |_| Ok(()))?;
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
        for input in ["a,{}", ",a{}", "a,,b{}", "a}", "a{", "a{title:'}"] {
            assert!(matches!(rule(input, |_| Ok(())), Err(Unsupported(_))), "{input}");
        }
    }
}
