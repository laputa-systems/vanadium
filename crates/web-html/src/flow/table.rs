//! HTML tree construction, "in table" through "in cell". Use the tree's
//! open ancestors as the insertion modes. Each table hides the surrounding
//! flow scopes until its own end tag, including tables inside cells.

use super::{ButtonScope, Flow, Start, implied, open_tag};
use crate::token::Token;
use std::num::NonZeroU32;
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Result, Tree};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Part { Table, Caption, Columns, Column, Section, Row, Cell }

pub(super) fn part(tag: &str) -> Option<Part> {
    Some(match tag {
        "table" => Part::Table,
        "caption" => Part::Caption,
        "colgroup" => Part::Columns,
        "col" => Part::Column,
        "thead" | "tbody" | "tfoot" => Part::Section,
        "tr" => Part::Row,
        "td" | "th" => Part::Cell,
        _ => return None,
    })
}

fn at(tree: &Tree<'_>, index: usize) -> Result<Option<Part>> {
    let data = tree.node(index)?.data();
    Ok(part(open_tag(&data)?))
}

struct Scope {
    key: NonZeroU32,
    outer: Option<usize>,
    paragraph: Option<NonZeroU32>,
    button: Option<ButtonScope>,
    anchor: bool,
}

// One entry per table element, bounded by the document node budget.
pub(super) struct Tables {
    scopes: Buf<Scope>,
    current: Option<usize>,
}

impl Tables {
    pub(super) fn new() -> Self { Self { scopes: Buf::new(), current: None } }

    fn active(&self) -> Result<Option<&Scope>> {
        self.current.map(|index| self.scopes.as_slice().get(index).ok_or(Limit)).transpose()
    }

    pub(super) fn contains_above(&self, key: NonZeroU32) -> Result<bool> {
        Ok(self.active()?.is_some_and(|scope| scope.key > key))
    }
}

impl Flow {
    pub(crate) fn in_table(&self) -> bool { self.tables.current.is_some() }

    pub(super) fn restricted_table_parent(&self, tree: &Tree<'_>) -> Result<bool> {
        Ok(self.in_table() && matches!(at(tree, tree.current())?,
            Some(Part::Table | Part::Columns | Part::Section | Part::Row)))
    }

    pub(crate) fn prepare_table_token(&mut self, tree: &mut Tree<'_>, token: &Token) -> Result<()> {
        if !self.restricted_table_parent(tree)? { return Ok(()); }
        // In column group mode keep comments, whitespace and columns in
        // place. Reprocess other tags after the implied colgroup end.
        match token {
            Token::Text(text) if !text.chars().all(crate::space) => {
                return Err(Unsupported("table foster parenting"));
            }
            Token::Start(element) if matches!(element.tag.as_str(), "title" | "link" | "meta") => {
                return Err(Unsupported("table foster parenting"));
            }
            Token::Start(element) if element.tag != "col" => {}
            Token::End(tag) if !matches!(tag.as_str(), "col" | "colgroup") => {}
            _ => return Ok(()),
        }
        if at(tree, tree.current())? == Some(Part::Columns) { self.close(tree, tree.current())?; }
        Ok(())
    }

    pub(super) fn closing_table_part(&self, tree: &Tree<'_>, target: usize) -> Result<bool> {
        Ok(self.in_table() && at(tree, target)?.is_some())
    }

    fn close_part(&mut self, tree: &mut Tree<'_>, target: usize) -> Result<()> {
        // A caption or cell clears its active formatting marker. Unlike
        // ordinary flow, no formatting needs reconstruction across this end.
        self.close(tree, target)?;
        self.anchor = false;
        if let Some(scope) = self.tables.active()? && scope.key == tree.node(target)?.key() {
            self.paragraph = scope.paragraph;
            self.button = scope.button;
            self.anchor = scope.anchor;
            self.tables.current = scope.outer;
        }
        Ok(())
    }

    pub(super) fn table_start(&mut self, tree: &mut Tree<'_>, incoming: Part, standards: bool) -> Result<Start> {
        use Part::*;
        if self.in_select() { return Err(Unsupported("table inside select")); }
        if incoming == Table {
            if self.restricted_table_parent(tree)? { return Err(Unsupported("misplaced nested table")); }
            if standards && let Some(p) = self.paragraph { self.close(tree, tree.parser_position(p)?)?; }
            let outer = self.tables.current.replace(self.tables.scopes.as_slice().len());
            self.tables.scopes.push(Scope {
                key: tree.next_key()?, outer, paragraph: self.paragraph.take(),
                button: self.button.take(), anchor: std::mem::take(&mut self.anchor),
            });
            return Ok(Start::Insert);
        }
        if !self.in_table() { return Err(Unsupported("misplaced table element")); }

        // Reprocessing after implied ends only walks as far as the nearest
        // legal parent. Close its outermost open child in one operation.
        let mut index = tree.current();
        let mut child = None;
        let parent = loop {
            self.work = self.work.checked_sub(1).ok_or(Limit)?;
            if let Some(current) = at(tree, index)?
                && (current == Table || matches!((incoming, current),
                    (Column, Columns) | (Row | Cell, Section) | (Cell, Row))) {
                break current;
            }
            child = Some(index);
            index = tree.node(index)?.parent().filter(|&p| p < index).ok_or(Limit)?;
        };
        if let Some(target) = child { self.close_part(tree, target)?; }
        if incoming == Column && parent == Table { implied(tree, "colgroup")?; }
        if matches!(incoming, Row | Cell) && parent == Table { implied(tree, "tbody")?; }
        if incoming == Cell && parent != Row { implied(tree, "tr")?; }
        Ok(Start::Insert)
    }

    pub(super) fn table_end(&mut self, tree: &mut Tree<'_>, tag: &str) -> Result<()> {
        let Some(scope) = self.tables.active()? else { return Err(Unsupported("misplaced table end tag")); };
        if self.in_select() { return Err(Unsupported("table end inside select")); }
        let mut index = tree.current();
        loop {
            self.work = self.work.checked_sub(1).ok_or(Limit)?;
            let node = tree.node(index)?;
            if open_tag(&node.data())? == tag {
                return self.close_part(tree, index);
            }
            // Ignore unmatched ends within this table without splitting text.
            if node.key() == scope.key { return Ok(()); }
            index = node.parent().filter(|&p| p < index).ok_or(Limit)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{current_is, parse, parse_with_scripts, serialize};
    use js_engine::Context;
    use web_dom::Error::{Limit, Unsupported};
    use web_dom::{Data, MAX_NODES, Result, Tree};

    #[test]
    fn missing_table_scope_is_distinct_from_an_invalid_scope_index() {
        let mut tables = super::Tables::new();
        assert_eq!(tables.contains_above(super::NonZeroU32::MIN), Ok(false));
        tables.current = Some(0);
        assert_eq!(tables.contains_above(super::NonZeroU32::MIN), Err(Limit));
    }

    #[test]
    fn table_scope_distinguishes_non_elements_from_ordinary_elements() -> Result<()> {
        let cx = Context::new(8 << 20, true).unwrap();
        let mut tree = Tree::new(&cx)?;
        crate::implied(&mut tree, "body")?;
        crate::implied(&mut tree, "table")?;
        tree.append(Data::Comment("not open".into()))?;
        tree.append(Data::Text(" ".into()))?;
        cx.heap().collect();
        for index in [0, 3, 4, tree.count(), usize::MAX] {
            assert!(matches!(super::at(&tree, index), Err(Limit)), "node {index}");
        }
        assert!(super::at(&tree, 1)?.is_none());
        assert!(matches!(super::at(&tree, tree.current())?, Some(super::Part::Table)));
        Ok(())
    }

    fn check(cx: &Context, source: &str, body: &str) {
        let html = format!("<!doctype html>{source}");
        let expected = format!("<!DOCTYPE html><html><head></head><body>{body}</body></html>");
        let tree = parse(cx, html.as_bytes()).unwrap();
        assert_eq!(serialize(&tree).unwrap(), expected, "{source}");
        let again = parse(cx, expected.as_bytes()).unwrap();
        assert_eq!(serialize(&again).unwrap(), expected);
    }

    #[test]
    fn captions_columns_sections_and_cells_imply_their_ends() {
        let cx = Context::new(8 << 20, true).unwrap();
        check(&cx, "<table></table>", "<table></table>");
        check(&cx, "<table><caption>C<caption>D<col><col span=2><colgroup><col><tr><td>A",
            concat!("<table><caption>C</caption><caption>D</caption>",
                "<colgroup><col><col span=\"2\"></colgroup><colgroup><col></colgroup>",
                "<tbody><tr><td>A</td></tr></tbody></table>"));
        check(&cx, "<table><thead><tr><th>H<tbody><td>B<tfoot><tr><td>F</table>",
            concat!("<table><thead><tr><th>H</th></tr></thead><tbody><tr><td>B</td></tr></tbody>",
                "<tfoot><tr><td>F</td></tr></tfoot></table>"));
        check(&cx, "<table><th scope=row>A<td>B<tr><th>C<td colspan=2>D</table>",
            concat!("<table><tbody><tr><th scope=\"row\">A</th><td>B</td></tr>",
                "<tr><th>C</th><td colspan=\"2\">D</td></tr></tbody></table>"));
        check(&cx, "<table> \n <tr><!--a-->  <td>A<!--b--></td> <td>B </tr>\n</table>",
            "<table> \n <tbody><tr><!--a-->  <td>A<!--b--></td> <td>B </td></tr>\n</tbody></table>");
    }

    #[test]
    fn open_scopes_survive_insertions_between_checkpoints() {
        use super::{Flow, Start};
        use web_dom::InsertionPoint::{AppendTo, BeforeTable};
        use web_dom::{Buf, Element};

        fn start(flow: &mut Flow, tree: &mut Tree<'_>, tag: &str) {
            assert!(matches!(flow.start(tree, tag, true).unwrap(), Start::Insert));
            crate::implied(tree, tag).unwrap();
        }

        let cx = Context::new(8 << 20, true).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        let mut flow = Flow::new();
        crate::implied(&mut tree, "body").unwrap();
        start(&mut flow, &mut tree, "table");
        crate::implied(&mut tree, "script").unwrap();
        tree.append(Data::Text("first".into())).unwrap();
        tree.close().unwrap();
        tree.checkpoint().unwrap();
        let table = tree.node(tree.current()).unwrap();
        let key = table.key();
        let wrapper = cx.object().unwrap();
        table.set_wrapper(wrapper);
        let div = Data::Element(Element { tag: "div".into(), attributes: Buf::new() });
        let parent = tree.insert_before_table(&table, BeforeTable, div).unwrap();
        let text = tree.insert_before_table(&table, AppendTo(&parent), Data::Text("outside".into())).unwrap();
        cx.heap().collect();
        tree.checkpoint().unwrap();
        assert!(current_is(&tree, "table").unwrap());
        assert_eq!(parent.parent(), Some(1));
        assert_eq!(text.parent(), Some(2));
        assert_eq!(tree.parser_position(parent.key()).unwrap(), 2);
        assert_eq!(tree.parser_position(text.key()).unwrap(), 3);
        assert_eq!(tree.parser_position(key).unwrap(), 4);
        assert!(tree.node(4).unwrap().wrapper().same_bits(wrapper));
        for tag in ["td", "form", "button", "p", "select", "option"] {
            start(&mut flow, &mut tree, tag);
        }
        tree.append(Data::Text("X".into())).unwrap();
        tree.insert_before_table(&table, BeforeTable, Data::Text("again".into())).unwrap();
        for tag in ["select", "p", "button", "form"] {
            flow.end(&mut tree, tag).unwrap();
        }
        start(&mut flow, &mut tree, "td");
        tree.append(Data::Text("after".into())).unwrap();
        flow.end(&mut tree, "table").unwrap();
        tree.close().unwrap();
        tree.close().unwrap();
        assert_eq!(serialize(&tree).unwrap(), concat!("<body><div>outside</div>again<table>",
            "<script>first</script><tbody><tr><td><form><button><p><select><option>X</option>",
            "</select></p></button></form></td><td>after</td></tr></tbody></table></body>"));
    }

    #[test]
    fn cell_boundaries_restore_nested_flow_scopes() {
        let cx = Context::new(8 << 20, true).unwrap();
        check(&cx, "<p>Before<table><td>Outer<table><td>Inner</table>tail<td>Next</table>after",
            concat!("<p>Before</p><table><tbody><tr><td>Outer<table><tbody><tr><td>Inner</td></tr>",
                "</tbody></table>tail</td><td>Next</td></tr></tbody></table>after"));
        check(&cx, "<table><td><strong>unclosed<td><p>One<p>Two</table>",
            "<table><tbody><tr><td><strong>unclosed</strong></td><td><p>One</p><p>Two</p></td></tr></tbody></table>");
        check(&cx, "<button><table><td><button>X</button><td>Y</table>Z</button>",
            "<button><table><tbody><tr><td><button>X</button></td><td>Y</td></tr></tbody></table>Z</button>");
        let quirks = parse(&cx, b"<p>Before<table><td>Inside</table>after<div>").unwrap();
        assert_eq!(serialize(&quirks).unwrap(), concat!("<html><head></head><body><p>Before<table>",
            "<tbody><tr><td>Inside</td></tr></tbody></table>after</p><div></div></body></html>"));
    }

    #[test]
    fn table_form_pointer_and_implied_option_ends_survive_collection() {
        let cx = Context::new(8 << 20, true).unwrap();
        check(&cx, "<table><form id=f><tr><td><input name=x></table></form>",
            "<table><form id=\"f\"></form><tbody><tr><td><input name=\"x\"></td></tr></tbody></table>");
        check(&cx, "<table><col><form><tr><td><input></table></form>",
            "<table><colgroup><col></colgroup><form></form><tbody><tr><td><input></td></tr></tbody></table>");
        check(&cx, "<form><table><td><form><select><optgroup><option>a<option>b<optgroup><option>c</select></table></form>",
            concat!("<form><table><tbody><tr><td><select><optgroup><option>a</option><option>b</option>",
                "</optgroup><optgroup><option>c</option></optgroup></select></td></tr></tbody></table></form>"));
        check(&cx, "<table><tr><td><form><input name=x></form></table>",
            "<table><tbody><tr><td><form><input name=\"x\"></form></td></tr></tbody></table>");
    }

    #[test]
    fn scripts_observe_only_the_open_prefix_and_ignored_end_tags_coalesce_text() {
        let cx = Context::new(8 << 20, true).unwrap();
        let mut calls = 0;
        let html = b"<table><col><script>table</script><td>A</th>B<script>cell</script><td>C</table>";
        let tree = parse_with_scripts(&cx, html, |tree, script| -> Result<()> {
            cx.heap().collect();
            calls += 1;
            assert!(current_is(tree, if calls == 1 { "table" } else { "td" })?);
            assert_eq!(script, if calls == 1 { "table" } else { "cell" });
            let mut index = tree.current();
            while index != 0 {
                let node = tree.node(index)?;
                assert_eq!(node.end(), tree.count());
                index = node.parent().unwrap();
            }
            if calls == 2 {
                let mut children = tree.nodes().children(tree.current())?;
                assert_eq!(children.len(), 2);
                assert!(matches!(&*children.next().unwrap()?.1.data(), Data::Text(t) if t == "AB"));
            }
            Ok(())
        }).unwrap();
        assert_eq!(calls, 2);
        assert_eq!(serialize(&tree).unwrap(), concat!("<html><head></head><body><table><colgroup><col></colgroup>",
            "<script>table</script><tbody><tr><td>AB<script>cell</script></td><td>C</td></tr></tbody></table></body></html>"));
        let result = parse_with_scripts(&cx, b"<table><td><script>document.title='ran'</script><td>B</table>",
            |tree, script| -> Result<()> {
                assert_eq!(script, "document.title='ran'");
                assert!(current_is(tree, "td")?);
                Err(Unsupported("cancelled"))
            });
        assert!(matches!(result, Err(Unsupported("cancelled"))));
    }

    #[test]
    fn unsupported_reparenting_and_misplaced_tables_stop_explicitly() {
        let cx = Context::new(8 << 20, false).unwrap();
        for source in ["<table>stray<div>outside</div>", "<table><p>outside", "<table><tr>x",
            "<table><tr><input>", "<table><meta>", "<table><table>", "<table><colgroup><div>",
            "<td>stray</td><tr>row</tr>", "</table>", "<tr>", "<select><table>", "<table><td><select><td>"] {
            assert!(matches!(parse(&cx, source.as_bytes()), Err(Unsupported(_))), "{source}");
        }
    }

    #[test]
    fn implied_nodes_and_ancestor_search_respect_limits() {
        let cx = Context::new(32 << 20, false).unwrap();
        let mut source = format!("<table>{}", "<td>".repeat(MAX_NODES - 7));
        let tree = parse(&cx, source.as_bytes()).unwrap();
        assert_eq!(tree.count(), MAX_NODES);
        assert_eq!(tree.node(MAX_NODES - 1).unwrap().parent(), Some(6));
        source.push_str("<td>");
        assert!(matches!(parse(&cx, source.as_bytes()), Err(Limit)));
        let deep = format!("<table><td>{}{}", "<span>".repeat(2048), "</th>".repeat(512));
        assert!(matches!(parse(&cx, deep.as_bytes()), Err(Limit)));
    }
}
