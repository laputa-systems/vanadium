use web_dom::{Element, MAX_NODES, Result};
use web_dom::Error::{Limit, Unsupported};

const MAX_SCRIPTS: usize = 256;

pub(super) struct Budget {
    scripts: usize,
    visits: usize,
}

impl Budget {
    pub(super) fn new() -> Self {
        Self { scripts: MAX_SCRIPTS, visits: MAX_NODES * 128 }
    }

    pub(super) fn charge(&mut self, nodes: usize) -> Result<()> {
        self.scripts = self.scripts.checked_sub(1).ok_or(Limit)?;
        // The current node count bounds the full open ancestor chain.
        self.visits = self.visits.checked_sub(nodes).ok_or(Limit)?;
        Ok(())
    }
}

fn javascript_type(value: &str) -> bool {
    ["application/ecmascript", "application/javascript", "application/x-ecmascript",
        "application/x-javascript", "text/ecmascript", "text/javascript", "text/javascript1.0",
        "text/javascript1.1", "text/javascript1.2", "text/javascript1.3", "text/javascript1.4",
        "text/javascript1.5", "text/jscript", "text/livescript", "text/x-ecmascript",
        "text/x-javascript"].iter().any(|mime| value.eq_ignore_ascii_case(mime))
}

pub(super) fn classic(element: &Element) -> Result<Option<String>> {
    if ["nomodule", "for", "event", "blocking", "attributionsrc"].iter().any(|name| element.attr(name).is_some()) {
        return Err(Unsupported("script options"));
    }
    let valid = match (element.attr("type"), element.attr("language")) {
        (Some(""), _) | (None, None | Some("")) => true,
        (Some(value), _) => javascript_type(value.trim_ascii()),
        (None, Some(language)) => javascript_type(&format!("text/{language}")),
    };
    if !valid { return Err(Unsupported("script type")); }
    let Some(src) = element.attr("src") else { return Ok(None) };
    if ["async", "defer", "crossorigin", "integrity", "referrerpolicy", "fetchpriority"]
        .iter().any(|name| element.attr(name).is_some()) {
        return Err(Unsupported("external script options"));
    }
    if element.attr("charset").is_some_and(|label| !label.trim_ascii().eq_ignore_ascii_case("utf-8")) {
        return Err(Unsupported("script encoding"));
    }
    let reference = src.trim_ascii();
    if reference.is_empty() { return Err(Unsupported("empty script URL")); }
    Ok(Some(reference.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse_with_scripts, serialize};
    use js_engine::Context;

    #[test]
    fn escaped_and_double_escaped_script_data_preserve_literal_text() {
        let cx = Context::new(8 << 20, false).unwrap();
        let text = "a < b && x !== '</scriptx>'; <!-- <ScRiPt>quoted</SCRIPT> --> &amp; 😀";
        let source = format!("<head></head><SCRIPT>{text}</sCrIpT \t><body><script>second</script><script>eof");
        let mut seen = String::new();
        let tree = parse_with_scripts(&cx, source.as_bytes(), |tree, source| -> Result<()> {
            let last = tree.node(tree.count() - 1)?;
            assert!(matches!(&*last.data(), web_dom::Data::Text(value) if value == source));
            seen.push_str(source);
            Ok(())
        }).unwrap();
        assert_eq!(seen, format!("{text}second"));
        assert_eq!(serialize(&tree).unwrap(), format!(
            "<html><head><script>{text}</script></head><body><script>second</script><script>eof</script></body></html>"));
    }

    #[test]
    fn script_count_and_total_checkpoint_work_are_bounded() {
        let cx = Context::new(32 << 20, false).unwrap();
        let source = "<script>x</script>".repeat(MAX_SCRIPTS);
        let mut calls = 0;
        let mut execute = |_: &web_dom::Tree<'_>, _: &str| -> Result<()> {
            calls += 1;
            Ok(())
        };
        parse_with_scripts(&cx, source.as_bytes(), &mut execute).unwrap();
        assert_eq!(calls, MAX_SCRIPTS);
        let empty = "<script></script>".repeat(MAX_SCRIPTS + 1);
        let nested = format!("{}{source}", "<div>".repeat(5000));
        for text in [empty, nested] {
            assert!(matches!(parse_with_scripts(&cx, text.as_bytes(), |_, _| Ok(())), Err(Limit)));
        }
    }
}
