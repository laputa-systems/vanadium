use super::space;
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Element, Result};

pub(super) enum Token {
    Doctype,
    Start(Element),
    End(String),
    Comment(String),
    Text(String),
}

#[derive(Clone, Copy, PartialEq)]
enum ReferenceContext { Text, Attribute }

#[derive(Clone, Copy, PartialEq)]
enum Name { Tag, Attribute }

fn numeric(text: &str) -> Option<(char, &str)> {
    let digits = text.strip_prefix('#')?;
    let (digits, radix) = match digits.strip_prefix(['x', 'X']) {
        Some(hex) => (hex, 16),
        None => (digits, 10),
    };
    let mut number = 0u32;
    let mut len = 0;
    for c in digits.chars() {
        let Some(digit) = c.to_digit(radix) else { break };
        number = number.saturating_mul(radix).saturating_add(digit);
        len += 1;
    }
    if len == 0 { return None; }
    let tail = &digits[len..];
    // HTML numeric character reference end state, including the C1 replacements.
    let value = match number {
        0 => char::REPLACEMENT_CHARACTER,
        0x80..=0x9f => "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ"
            .chars().nth((number - 0x80) as usize)?,
        _ => char::from_u32(number).unwrap_or(char::REPLACEMENT_CHARACTER),
    };
    Some((value, tail.strip_prefix(';').unwrap_or(tail)))
}

fn named(text: &str, context: ReferenceContext) -> Option<(&'static str, &str)> {
    use super::entities::NAMED;

    // The longest name contains 31 ASCII letters plus a semicolon.
    let mut len = text.bytes().take(31).take_while(u8::is_ascii_alphanumeric).count();
    if text[len..].starts_with(';') { len += 1; }
    while len > 0 {
        let (key, tail) = text.split_at(len);
        if let Ok(i) = NAMED.binary_search_by_key(&key, |&(name, _)| name) {
            if context == ReferenceContext::Attribute && !key.ends_with(';') && tail.starts_with(|c: char| c == '=' || c.is_ascii_alphanumeric()) {
                return None;
            }
            return Some((NAMED[i].1, tail));
        }
        len -= 1;
    }
    None
}

fn references(text: &str, context: ReferenceContext) -> String {
    let mut rest = text;
    let mut output = String::new();
    while let Some((prefix, after)) = rest.split_once('&') {
        output.push_str(prefix);
        if let Some((value, tail)) = numeric(after) {
            output.push(value);
            rest = tail;
        } else if let Some((value, tail)) = named(after, context) {
            output.push_str(value);
            rest = tail;
        } else {
            output.push('&');
            rest = after;
        }
    }
    output.push_str(rest);
    output
}

fn name(input: &mut &str, kind: Name) -> Result<String> {
    // A leading equals sign is itself the first character of an attribute name.
    let skip = usize::from(kind == Name::Attribute && input.starts_with('='));
    let len = skip + input[skip..].find(|c| space(c) || matches!(c, '/' | '>') || (kind == Name::Attribute && c == '='))
        .unwrap_or(input.len() - skip);
    let limit = match kind { Name::Tag => 128, Name::Attribute => web_dom::MAX_ATTRIBUTE_NAME };
    if len == 0 || len > limit { return Err(Unsupported("HTML name")); }
    let value = input[..len].to_ascii_lowercase();
    *input = &input[len..];
    Ok(value)
}

fn value(input: &mut &str) -> Result<String> {
    *input = input.trim_start_matches(space);
    if let Some(quote @ ('\'' | '"')) = input.chars().next() {
        let (value, rest) = input[1..].split_once(quote).ok_or(Unsupported("unterminated attribute"))?;
        *input = rest;
        Ok(references(value, ReferenceContext::Attribute))
    } else {
        let len = input.find(|c| space(c) || c == '>').ok_or(Unsupported("unterminated tag"))?;
        let value = &input[..len];
        *input = &input[len..];
        Ok(references(value, ReferenceContext::Attribute))
    }
}

pub(super) fn next(input: &mut &str) -> Result<Token> {
    if let Some(rest) = input.strip_prefix("<!--") {
        for (end, _) in rest.match_indices('>') {
            let prefix = &rest[..end];
            let comment = match prefix {
                "" | "-" => "",
                _ => match prefix.strip_suffix("--").or_else(|| prefix.strip_suffix("--!")) {
                    Some(text) => text,
                    None => continue,
                },
            };
            *input = &rest[end + 1..];
            return Ok(Token::Comment(comment.into()));
        }
        *input = "";
        let comment = rest.strip_suffix("--!").or_else(|| rest.strip_suffix("--"))
            .or_else(|| rest.strip_suffix('-')).unwrap_or(rest);
        return Ok(Token::Comment(comment.into()));
    }
    if input.starts_with("<?") || (input.starts_with("<!")
        && !input.get(2..9).is_some_and(|s| s.eq_ignore_ascii_case("doctype"))) {
        let rest = &input[if input.starts_with("<?") { 1 } else { 2 }..];
        let (comment, tail) = rest.split_once('>').unwrap_or((rest, ""));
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
        let tag = name(input, Name::Tag)?;
        *input = input.trim_start_matches(space).strip_prefix('>').ok_or(Unsupported("HTML end tag"))?;
        return Ok(Token::End(tag));
    }
    let len = input.match_indices('<').find(|(i, _)| {
        input[i + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '!' | '/' | '?'))
    }).map_or(input.len(), |(i, _)| i);
    if len != 0 {
        let text = references(&input[..len], ReferenceContext::Text);
        *input = &input[len..];
        return Ok(Token::Text(text));
    }
    *input = &input[1..];
    let tag = name(input, Name::Tag)?;
    let mut attributes = Buf::new();
    loop {
        *input = input.trim_start_matches(space);
        if let Some(rest) = input.strip_prefix('>') {
            *input = rest;
            break;
        }
        if let Some(rest) = input.strip_prefix("/>") {
            *input = rest;
            break;
        }
        let key = name(input, Name::Attribute)?;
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
            if attributes.as_slice().len() >= 64 { return Err(Limit); }
            attributes.push((key, text));
        }
    }
    Ok(Token::Start(Element { tag, attributes }))
}

/// In raw text and RCDATA only an appropriate closing tag ends the element.
fn raw_text<'a>(input: &mut &'a str, tag: &str) -> Result<&'a str> {
    for (i, _) in input.match_indices("</") {
        let tail = &input[i + 2..];
        if !tail.get(..tag.len()).is_some_and(|name| name.eq_ignore_ascii_case(tag)) { continue; }
        let end = &tail[tag.len()..];
        if !end.starts_with(|c| space(c) || matches!(c, '/' | '>')) { continue; }
        let end = end.trim_start_matches(space);
        let text = &input[..i];
        *input = end.strip_prefix('>').or_else(|| end.strip_prefix("/>"))
            .ok_or(Unsupported("raw text closing tag"))?;
        return Ok(text);
    }
    Ok(std::mem::take(input))
}

pub(super) fn raw(input: &mut &str, tag: &str) -> Result<String> {
    let text = raw_text(input, tag)?;
    if super::raw_text(tag) { return Ok(text.into()); }
    let mut decoded = references(text, ReferenceContext::Text);
    if tag == "textarea" && decoded.starts_with('\n') { decoded.remove(0); }
    Ok(decoded)
}

#[test]
fn named_reference_table_is_complete_sorted_and_reachable() {
    use super::entities::NAMED;
    assert_eq!(NAMED.len(), 2231);
    assert!(NAMED.windows(2).all(|pair| pair[0].0 < pair[1].0));
    for &(name, value) in NAMED {
        assert_eq!(named(name, ReferenceContext::Attribute), Some((value, "")), "{name}");
    }
}

pub(super) enum ScriptData<'a> {
    Closed(&'a str),
    Eof(&'a str),
}

#[derive(Clone, Copy, PartialEq)]
enum Escape { None, Single, Double }

fn script_name(text: &str) -> Option<&str> {
    if !text.get(..6)?.eq_ignore_ascii_case("script") { return None; }
    let rest = &text[6..];
    rest.starts_with(|c| space(c) || matches!(c, '/' | '>')).then_some(rest)
}

/// Script data is literal even inside JS strings. HTML comment escapes can
/// enter a double-escaped state where the first end tag only leaves that state.
pub(super) fn script<'a>(input: &mut &'a str) -> Result<ScriptData<'a>> {
    let mut escape = Escape::None;
    for (i, byte) in input.bytes().enumerate() {
        if byte == b'-' && escape != Escape::None && input[i..].starts_with("-->") {
            escape = Escape::None;
        }
        if byte != b'<' { continue; }
        let tail = &input[i + 1..];
        if let Some(end) = tail.strip_prefix('/').and_then(script_name) {
            if escape == Escape::Double {
                escape = Escape::Single;
                continue;
            }
            let end = end.trim_start_matches(space);
            let text = &input[..i];
            *input = end.strip_prefix('>').or_else(|| end.strip_prefix("/>"))
                .ok_or(Unsupported("script closing tag"))?;
            return Ok(ScriptData::Closed(text));
        }
        if escape == Escape::None && tail.starts_with("!--") {
            escape = Escape::Single;
        } else if escape == Escape::Single && script_name(tail).is_some() {
            escape = Escape::Double;
        }
    }
    Ok(ScriptData::Eof(std::mem::take(input)))
}
