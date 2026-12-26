use super::{space, void};
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Element, Result};

pub(super) enum Token {
    Doctype,
    Start(Element),
    End(String),
    Comment(String),
    Text(String),
}

fn references(text: &str) -> Result<String> {
    let mut rest = text;
    let mut output = String::new();
    while let Some((prefix, after)) = rest.split_once('&') {
        output.push_str(prefix);
        if !after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '#') {
            output.push('&');
            rest = after;
            continue;
        }
        let (name, tail) = after.split_once(';').ok_or(Unsupported("HTML character reference"))?;
        output.push(match name {
            "amp" | "AMP" => '&',
            "lt" | "LT" => '<',
            "gt" | "GT" => '>',
            "quot" | "QUOT" => '"',
            "apos" => '\'',
            "nbsp" => '\u{a0}',
            _ => {
                let digits = name.strip_prefix('#').ok_or(Unsupported("named character reference"))?;
                let (digits, radix) = match digits.strip_prefix(['x', 'X']) {
                    Some(hex) => (hex, 16),
                    None => (digits, 10),
                };
                u32::from_str_radix(digits, radix).ok().and_then(char::from_u32)
                    .filter(|c| !matches!(*c, '\0' | '\u{80}'..='\u{9f}') && !digits.starts_with('+'))
                    .ok_or(Unsupported("numeric character reference"))?
            }
        });
        rest = tail;
    }
    output.push_str(rest);
    Ok(output)
}

fn name(input: &mut &str) -> Result<String> {
    let len = input.find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | ':'))
        .unwrap_or(input.len());
    if len == 0 || len > 128 { return Err(Unsupported("HTML name")); }
    let value = input[..len].to_ascii_lowercase();
    *input = &input[len..];
    Ok(value)
}

fn value(input: &mut &str) -> Result<String> {
    *input = input.trim_start_matches(space);
    if let Some(quote @ ('\'' | '"')) = input.chars().next() {
        let (value, rest) = input[1..].split_once(quote).ok_or(Unsupported("unterminated attribute"))?;
        *input = rest;
        references(value)
    } else {
        let len = input.find(|c| space(c) || c == '>').ok_or(Unsupported("unterminated tag"))?;
        let value = &input[..len];
        if value.is_empty() || value.contains(['<', '"', '\'', '=', '\u{60}']) {
            return Err(Unsupported("unquoted attribute"));
        }
        *input = &input[len..];
        references(value)
    }
}

pub(super) fn next(input: &mut &str) -> Result<Token> {
    if let Some(rest) = input.strip_prefix("<!--") {
        let (comment, tail) = rest.split_once("-->").ok_or(Unsupported("unterminated comment"))?;
        if comment.contains("--") || comment.starts_with(['>', '-']) {
            return Err(Unsupported("malformed comment"));
        }
        *input = tail;
        return Ok(Token::Comment(comment.into()));
    }
    if let Some(rest) = input.strip_prefix("<!") {
        let (declaration, tail) = rest.split_once('>').ok_or(Unsupported("HTML declaration"))?;
        let mut words = declaration.split(space).filter(|word| !word.is_empty());
        if !words.next().is_some_and(|s| s.eq_ignore_ascii_case("doctype"))
            || !words.next().is_some_and(|s| s.eq_ignore_ascii_case("html")) || words.next().is_some() {
            return Err(Unsupported("HTML declaration"));
        }
        *input = tail;
        return Ok(Token::Doctype);
    }
    if let Some(rest) = input.strip_prefix("</") {
        *input = rest;
        let tag = name(input)?;
        *input = input.trim_start_matches(space).strip_prefix('>').ok_or(Unsupported("HTML end tag"))?;
        return Ok(Token::End(tag));
    }
    if !input.starts_with('<') {
        let len = input.find('<').unwrap_or(input.len());
        let text = references(&input[..len])?;
        *input = &input[len..];
        return Ok(Token::Text(text));
    }
    *input = &input[1..];
    let tag = name(input)?;
    let mut attributes = Buf::new();
    loop {
        *input = input.trim_start_matches(space);
        if let Some(rest) = input.strip_prefix('>') {
            *input = rest;
            break;
        }
        if void(&tag) && let Some(rest) = input.strip_prefix("/>") {
            *input = rest;
            break;
        }
        if attributes.as_slice().len() >= 64 { return Err(Limit); }
        let key = name(input)?;
        if key.starts_with("on") { return Err(Unsupported("event handler")); }
        *input = input.trim_start_matches(space);
        let text = match input.strip_prefix('=') {
            Some(rest) => {
                *input = rest;
                value(input)?
            }
            None => String::new(),
        };
        if !attributes.as_slice().iter().any(|(old, _)| *old == key) {
            attributes.push((key, text));
        }
    }
    Ok(Token::Start(Element { tag, attributes }))
}

/// In raw text only an appropriate closing tag ends the element.
pub(super) fn raw(input: &mut &str, tag: &str) -> Result<String> {
    for (i, _) in input.match_indices("</") {
        let tail = &input[i + 2..];
        if tail.get(..tag.len()).is_some_and(|name| name.eq_ignore_ascii_case(tag))
            && let Some(rest) = tail[tag.len()..].trim_start_matches(space).strip_prefix('>') {
            let text = &input[..i];
            *input = rest;
            return if tag == "title" { references(text) } else { Ok(text.into()) };
        }
    }
    Err(Unsupported("unclosed raw text"))
}
