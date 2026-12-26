use web_dom::Error::Unsupported;
use web_dom::Result;

fn find_unquoted(input: &str, matches: impl Fn(char, &str) -> bool) -> Result<Option<usize>> {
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
        if !out.ends_with([' ', '\t', '\n', '\r', '\x0c', '{', '}', ';', ':', ',', '>', '('])
            && !out.is_empty() && !right.starts_with([' ', '\t', '\n', '\r', '\x0c', '{', '}', ';', ':', ',', '>', ')'])
            && !right.is_empty() {
            return Err(Unsupported("comment within CSS token sequence"));
        }
        input = right;
    }
    out.push_str(input);
    Ok(out)
}

pub(super) fn selector_list(mut input: &str, mut selector: impl FnMut(&str) -> Result<()>) -> Result<Option<&str>> {
    loop {
        let end = find_unquoted(input, |c, _| matches!(c, ',' | '{' | '}'))?.unwrap_or(input.len());
        let part = input[..end].trim_ascii();
        if part.is_empty() || input.as_bytes().get(end) == Some(&b'}') {
            return Err(Unsupported("CSS selector list"));
        }
        selector(part)?;
        if end == input.len() { return Ok(None); }
        let rest = &input[end + 1..];
        if input.as_bytes()[end] == b'{' { return Ok(Some(rest)); }
        input = rest;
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
            "ab/**/cd{}", "a{wid/**/th:0}",
        ] {
            assert!(matches!(uncomment(input), Err(Unsupported(_))), "{input}");
        }
        for input in ["a,{}", ",a{}", "a,,b{}", "a}", "a{", "a{title:'}"] {
            assert!(matches!(rule(input, |_| Ok(())), Err(Unsupported(_))), "{input}");
        }
    }
}
