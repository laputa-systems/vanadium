use web_dom::Error::{Limit, Unsupported};
use web_dom::{Error, Result};

use crate::{charge, declaration_parts, declarations, syntax};

const INVALID: Error = Unsupported("CSS supports condition");

fn separator(c: char) -> bool { c.is_ascii_whitespace() || c == syntax::BOUNDARY }

fn keyword<'a>(input: &'a str, word: &str) -> Option<&'a str> {
    let (name, tail) = input.split_at_checked(word.len())?;
    if !name.eq_ignore_ascii_case(word) || !tail.starts_with(separator) {
        return None;
    }
    Some(tail.trim_start_matches(separator))
}

pub(super) fn rule<'a>(input: &'a str, budget: &mut usize) -> Result<(bool, &'a str, &'a str)> {
    let (at, tail) = input.split_at_checked("@supports".len()).ok_or(Unsupported("CSS at-rule"))?;
    if !at.eq_ignore_ascii_case("@supports") || !tail.starts_with(|c| c == '(' || separator(c)) {
        return Err(Unsupported("CSS at-rule"));
    }
    let (enabled, tail) = condition(tail.trim_start_matches(separator), 0, budget)?;
    if !tail.starts_with('{') { return Err(INVALID); }
    let (body, tail) = syntax::block(tail, '{')?;
    Ok((enabled, body, tail))
}

fn condition<'a>(input: &'a str, depth: usize, budget: &mut usize) -> Result<(bool, &'a str)> {
    if let Some(rest) = keyword(input, "not") {
        let (value, tail) = operand(rest, depth, budget)?;
        return Ok((!value, tail));
    }
    let (mut value, mut tail) = operand(input, depth, budget)?;
    let conjunction = keyword(tail, "and").is_some();
    while let Some(rest) = keyword(tail, if conjunction { "and" } else { "or" }) {
        // Parse every operand, even if the result is already determined.
        let (right, next) = operand(rest, depth, budget)?;
        value = if conjunction { value && right } else { value || right };
        tail = next;
    }
    Ok((value, tail))
}

fn operand<'a>(input: &'a str, depth: usize, budget: &mut usize) -> Result<(bool, &'a str)> {
    if depth >= 16 { return Err(Limit); }
    charge(budget, 1)?;
    if !input.starts_with('(') { return Err(Unsupported("CSS supports feature")); }
    let (body, tail) = syntax::block(input, '(')?;
    let value = if body.starts_with('(') || keyword(body, "not").is_some() {
        let (value, rest) = condition(body, depth + 1, budget)?;
        if !rest.is_empty() { return Err(INVALID); }
        value
    } else {
        declaration(body)?
    };
    Ok((value, tail))
}

fn declaration(body: &str) -> Result<bool> {
    if body.len() > 4096 { return Err(Limit); }
    if body.is_empty() { return Err(INVALID); }
    if body.contains(';') && syntax::has_top_level_semicolon(body)? { return Ok(false); }
    match declarations(body) {
        Ok(parsed) => Ok(!parsed.as_slice().is_empty()),
        Err(Limit) => Err(Limit),
        Err(error) => {
            let lower = body.to_ascii_lowercase();
            let (name, value, _) = declaration_parts(&lower)?;
            if invalid_value(name, value) { Ok(false) } else { Err(error) }
        }
    }
}

// A parser gap must not enable the negated branch of a feature query.
// Only classify failures whose syntax we know to be invalid.
fn invalid_value(name: &str, value: &str) -> bool {
    if name.contains(syntax::BOUNDARY) { return true; }
    if name.starts_with("--") { return false; }
    if value.is_empty() { return true; }
    // A split literal or function name cannot be a single component.
    // Separators inside functions still require the function's grammar.
    let head = value.split_once('(').map_or(value, |(head, _)| head);
    if head.contains(syntax::BOUNDARY) && matches!(name,
        "color" | "background-color" | "width" | "height" | "inline-size" | "block-size") {
        return true;
    }
    match name {
        "color" | "background-color" => {
            if value.starts_with('-')
                || matches!(value, "inherit" | "initial" | "unset" | "revert" | "revert-layer" | "revert-rule") {
                return false;
            }
            if value.starts_with(['\'', '"']) { return syntax::only_strings(value); }
            let Some((function, args)) = value.split_once('(') else { return true };
            let Some(args) = args.strip_suffix(')') else { return false };
            if function == "color-mix" { return crate::color::Mix::invalid_weight(args); }
            // Signed numbers and percentages can form distinct tokens without spaces.
            matches!(function, "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab" | "oklch")
                && args.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_whitespace() || b == b',')
                && args.split(',').flat_map(str::split_ascii_whitespace).count() < 3
        }
        "width" | "height" | "inline-size" | "block-size" => {
            value.strip_suffix("px").and_then(|n| n.parse::<f64>().ok()).is_some_and(|n| n < 0.0)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Buf, Cascade, Color, Element, Length, Source, Styles, TEST_VIEWPORT};

    fn enabled(condition: &str) -> Result<bool> {
        let source = syntax::uncomment(&format!("@supports {condition} {{ div {{ width:1px }} }}"))?;
        Ok(rule(&source, &mut 64)?.0)
    }

    #[test]
    fn feature_tests_use_real_declarations_and_require_a_single_value() {
        for text in [
            "color:ActiveBorder", "color: AccentColor", "color: Highlight", "color: currentColor",
            "color:graytext", "color:SelectedItem", "color:ThreeDLightShadow", "color:WindowText",
            "color: red !IMPORTANT", "background: rgb(300 0 0)", "display:block", "width:1em",
            "background-color:color(display-p3 0 1 0)", "margin: calc(2px + 1%) auto",
            "border:1px solid ButtonBorder",
        ] {
            assert!(declarations(text).is_ok(), "{text}");
            assert_eq!(enabled(&format!("({text})")), Ok(true), "{text}");
        }
        for text in [
            "color: no-such-color", "color: GreyText", "color: #zzff77", "color: rgb(0 0)",
            "color:rgb(0,0)", "color:rgb(0 1 2);", "color: red;", "color:red; display:block",
            "color:", "color:'red'", "width:-1px",
            "background-color:#12345", "color: none",
        ] {
            assert_eq!(enabled(&format!("({text})")), Ok(false), "{text}");
        }
    }

    #[test]
    fn color_mix_queries_distinguish_weights_from_unsupported_interpolation() -> Result<()> {
        for (pair, expected) in [
            ("red, blue", true), ("red 100%, blue 100%", true), ("red 0%, blue 0%", true),
            ("red -1%, blue", false), ("red, 101% blue", false), ("red calc(-1%), blue", true),
        ] {
            let condition = format!("(color:color-mix(in srgb, {pair}))");
            assert_eq!(enabled(&condition), Ok(expected), "{pair}");
            assert_eq!(enabled(&format!("not {condition}")), Ok(!expected), "{pair}");
        }
        for args in ["in lab, red, blue", "in srgb, var(--ink) -1%, blue"] {
            let condition = format!("(background-color:color-mix({args}))");
            assert!(matches!(enabled(&condition), Err(Unsupported(_))));
            assert!(matches!(enabled(&format!("not {condition}")), Err(Unsupported(_))));
        }

        let mut styles = Styles::default();
        styles.add(b"@supports (color:color-mix(in srgb, red, blue)) {
            div { color:color-mix(in srgb, red, blue) }
        }
        @supports (color:color-mix(in srgb, red 0%, blue 0%)) {
            div { background-color:color-mix(in srgb, red 0%, blue 0%) }
        }
        @supports (color:color-mix(in srgb, red -1%, blue)) {
            div { color:green; background-color:green }
        }")?;
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element, TEST_VIEWPORT);
        for rule in styles.rules.as_slice() {
            cascade.apply(rule.declarations.as_slice(), Source::Sheet(rule.selectors.as_slice()[0].specificity));
        }
        let style = cascade.compute(None);
        assert_eq!(style.color, Color([128, 0, 128, 255]));
        assert_eq!(style.background, Color([128, 0, 128, 0]));
        Ok(())
    }

    #[test]
    fn comments_can_separate_keywords_but_cannot_build_properties_or_literals() -> Result<()> {
        for text in ["wid/**/th:0", "color:r/**/ed", "width:+/**/3px", "width:1e/**/+2px",
                     "height:2/**/px", "color:rgb/**/(255 0 0)"] {
            assert!(!enabled(&format!("({text})"))?, "{text}");
            assert!(enabled(&format!("not/**/({text})"))?, "{text}");
        }
        assert!(enabled("(color/**/:/**/red)/**/and/**//**/(width:1px)")?);
        let source = syntax::uncomment("@supports/**/not/**/(color:r/**/ed){p{color:blue}}")?;
        assert!(rule(&source, &mut 8)?.0);
        for input in ["@/**/supports (width:0){}", "@sup/**/ports (width:0){}"] {
            assert!(matches!(Styles::default().add(input.as_bytes()), Err(Unsupported(_))));
        }
        Ok(())
    }

    #[test]
    fn logical_conditions_respect_groups_tokens_and_quoted_delimiters() {
        for (text, expected) in [
            ("(color: red)and (color:blue)", true),
            ("(color:blue)/* a */AnD/**/(display:block)", true),
            ("NOT/**/(color:bad)", true),
            ("not (color:'};(!!')", true),
            (r#"not (color:"};/* ) { */ \"(")"#, true),
            ("(color:red) or ((color:bad) and (color:blue))", true),
            ("((color:red) or (color:bad)) and (color:bad)", false),
            ("(not (color:red)) OR (color:bad) or (color:CanvasText)", true),
            ("(color:bad) and (display:block) and (color:red)", false),
        ] {
            assert_eq!(enabled(text), Ok(expected), "{text}");
        }
    }

    #[test]
    fn malformed_groups_and_unimplemented_features_cannot_select_a_branch() {
        for text in [
            "", "()", "not(color:red)", "(color:red) and(color:blue)", "(color:red) or",
            "(color:red) and (color:blue) or (color:bad)", "(color:red) or (color:blue) and (color:bad)",
            "not (color:red) and (color:blue)", "(color:red) (color:blue)", "not not (color:red)",
            "(color:red]", "(color:red", "(color:red))", "(color:red) and not (color:blue)",
            "selector(div)", "not (display:grid)", "(color:inherit)", "(color:-webkit-link)",
            "(color:revert-rule)", "(color:rgb(1+2+3))", "(color:rgb(1%2%3%))", "(color:rgb(1e400 2 3))",
            "(color:if(style(--x: red): red; else: blue))", "(color:var(--ink))", "(color:'a' var(--ink))",
            "(color:rgb(from red r g b))", "(color:rgb(calc(1 + 2) 0 0))",
            "(color:light-dark(red, blue))",
            "(color: red) or (display:flex)", "(color:bad) and (transform:none)", "(--custom:foo)",
        ] {
            assert!(matches!(enabled(text), Err(Unsupported(_))), "{text}");
        }
        for sheet in [
            "@supports (color:red) {div{display:grid}}", "@supports (color:bad) {a{color:red}",
            "@supports (color:bad) {a{content:'broken}}", "@supports (color:red);",
            "@supportsX(color:red) {}", "@media screen {div{width:1px}}",
        ] {
            assert!(matches!(Styles::default().add(sheet.as_bytes()), Err(Unsupported(_))), "{sheet}");
        }
    }

    #[test]
    fn nested_rules_keep_source_order_and_selector_specificity() -> Result<()> {
        let mut styles = Styles::default();
        styles.add(br#"
            .test { background-color:red; width:12em; height:6em }
            @SUPPORTS/**/(color: ActiveBorder) {
                .test { background-color:ActiveBorder; width:8px }
                @supports not (color: #zzz) { #box { height:7px } }
            }
            @supports (color:bad) {
                @media screen { [title="}"] { content:"{"; display:grid } }
            }
            .test { width:5px; height:9px }
        "#)?;
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element, TEST_VIEWPORT);
        assert_eq!(styles.rules.as_slice().len(), 4);
        for rule in styles.rules.as_slice() {
            let specificity = rule.selectors.as_slice()[0].specificity;
            cascade.apply(rule.declarations.as_slice(), Source::Sheet(specificity));
        }
        let style = cascade.compute(None);
        assert_eq!(style.background, Color([0, 0, 0, 255]));
        assert_eq!(style.width, Length::Px(5.0));
        assert_eq!(style.height, Length::Px(7.0));
        Ok(())
    }

    #[test]
    fn feature_queries_bound_bytes_depth_and_work_even_on_false_conditions() -> Result<()> {
        let nested = |n| format!("{}color:red{}", "(".repeat(n), ")".repeat(n));
        assert_eq!(enabled(&nested(16)), Ok(true));
        assert_eq!(enabled(&nested(17)), Err(Limit));
        let blocks = |n| format!("{}{}", "@supports(color:red){".repeat(n), "}".repeat(n));
        Styles::default().add(blocks(16).as_bytes())?;
        assert_eq!(Styles::default().add(blocks(17).as_bytes()), Err(Limit));
        let long = |bytes: usize| format!("(color:{}red)", " ".repeat(bytes - 9));
        assert_eq!(enabled(&long(4096)), Ok(true));
        assert_eq!(enabled(&long(4097)), Err(Limit));
        let mut styles = Styles::default();
        let skipped = "@supports(color:bad){}";
        styles.add(skipped.repeat(4096).as_bytes())?;
        styles.begin_layout();
        assert_eq!(styles.add(skipped.as_bytes()), Err(Limit));
        assert_eq!(rule("@supports(color:red) or (color:blue){}", &mut 1), Err(Limit));
        let deep = format!("@supports(color:bad){{{}{}}}", "[".repeat(33), "]".repeat(33));
        assert_eq!(Styles::default().add(deep.as_bytes()), Err(Limit));
        let oversized = format!("@supports(color:bad){{/*{}*/}}", "x".repeat(crate::STYLE_BYTES));
        assert_eq!(Styles::default().add(oversized.as_bytes()), Err(Limit));
        Ok(())
    }
}
