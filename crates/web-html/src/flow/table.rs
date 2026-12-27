//! HTML tree construction, "in table" through "in cell". Use the tree's
//! open ancestors as the insertion modes. Each table hides the surrounding
//! flow scopes until its own end tag, including tables inside cells.

mod foster;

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
}

// One entry per table element, bounded by the document node budget.
pub(super) struct Tables {
    scopes: Buf<Scope>,
    current: Option<usize>,
    foster: Option<NonZeroU32>,
    copy_work: usize,
}

impl Tables {
    pub(super) fn new() -> Self {
        Self { scopes: Buf::new(), current: None, foster: None, copy_work: 8 << 20 }
    }

    fn active(&self) -> Result<Option<&Scope>> {
        self.current.map(|index| self.scopes.as_slice().get(index).ok_or(Limit)).transpose()
    }

    pub(super) fn contains_above(&self, key: NonZeroU32) -> Result<bool> {
        Ok(self.active()?.is_some_and(|scope| scope.key > key))
    }
}

impl Flow {
    pub(crate) fn in_table(&self) -> bool { self.tables.current.is_some() }

    pub(crate) fn restricted_table_parent(&self, tree: &Tree<'_>) -> Result<bool> {
        Ok(self.in_table() && matches!(at(tree, tree.current())?,
            Some(Part::Table | Part::Columns | Part::Section | Part::Row)))
    }

    pub(crate) fn prepare_table_token(&mut self, tree: &mut Tree<'_>, token: &Token) -> Result<()> {
        if !self.restricted_table_parent(tree)? { return Ok(()); }
        // In column group mode keep comments, whitespace and columns in
        // place. Reprocess other tags after the implied colgroup end.
        match token {
            Token::Start(element) if matches!(element.tag.as_str(), "title" | "link" | "meta") => {
                return Err(Unsupported("misplaced table metadata"));
            }
            Token::Start(element) if element.tag != "col" => {}
            Token::End(tag) if !matches!(tag.as_str(), "col" | "colgroup") => {}
            _ => return Ok(()),
        }
        if at(tree, tree.current())? == Some(Part::Columns) { self.close(tree, tree.current())?; }
        Ok(())
    }

    fn close_part(&mut self, tree: &mut Tree<'_>, target: usize) -> Result<()> {
        self.close(tree, target)?;
        if let Some(scope) = self.tables.active()? && scope.key == tree.node(target)?.key() {
            self.paragraph = scope.paragraph;
            self.button = scope.button;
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
                button: self.button.take(),
            });
            return Ok(Start::Insert);
        }
        if !self.in_table() { return Err(Unsupported("misplaced table element")); }
        self.clear_foster(tree)?;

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
        if matches!(incoming, Cell | Caption) { self.formatting.mark(tree.next_key()?); }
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
                self.clear_foster(tree)?;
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

        fn start(cx: &Context, flow: &mut Flow, tree: &mut Tree<'_>, tag: &str) {
            assert!(matches!(flow.start(cx, tree, tag, true).unwrap(), Start::Insert));
            crate::implied(tree, tag).unwrap();
        }

        let cx = Context::new(8 << 20, true).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        let mut flow = Flow::new();
        crate::implied(&mut tree, "body").unwrap();
        start(&cx, &mut flow, &mut tree, "table");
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
            start(&cx, &mut flow, &mut tree, tag);
        }
        tree.append(Data::Text("X".into())).unwrap();
        tree.insert_before_table(&table, BeforeTable, Data::Text("again".into())).unwrap();
        for tag in ["select", "p", "button", "form"] {
            flow.end(&mut tree, tag).unwrap();
        }
        start(&cx, &mut flow, &mut tree, "td");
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
    fn table_character_runs_keep_only_all_space_runs_in_place() {
        let cx = Context::new(8 << 20, true).unwrap();
        check(&cx, "prefix<table> &#9;A &#32;<tr>B<td>C</td>D<td>E</td></tr> F </table>",
            "prefix \tA  BD F <table><tbody><tr><td>C</td><td>E</td></tr></tbody></table>");
        check(&cx, "<table> \n<!--x-->&#32;é <tbody> <tr>\t<td>Z</td> stray </tr></tbody>!</table>",
            " é  stray !<table> \n<!--x--><tbody> <tr>\t<td>Z</td></tr></tbody></table>");
        check(&cx, "<table><tr>x", "x<table><tbody><tr></tr></tbody></table>");
        check(&cx, "<table><colgroup>  misplaced<col><tr><td>A</table>",
            concat!("misplaced<table><colgroup>  </colgroup><colgroup><col></colgroup>",
                "<tbody><tr><td>A</td></tr></tbody></table>"));
        check(&cx, "<table><td>outer<table>inner<td>X</table>end</td>next</table>",
            concat!("next<table><tbody><tr><td>outerinner<table><tbody><tr><td>X</td></tr></tbody>",
                "</table>end</td></tr></tbody></table>"));
    }

    #[test]
    fn foster_branches_continue_until_closed_or_cleared_for_cells() {
        let cx = Context::new(8 << 20, true).unwrap();
        check(&cx, "<table>stray<div>outside</div>", "stray<div>outside</div><table></table>");
        check(&cx, "<table><div>", "<div></div><table></table>");
        check(&cx, "<table><p>outside", "<p>outside</p><table></table>");
        check(&cx, "<table><colgroup><div>", "<div></div><table><colgroup></colgroup></table>");
        check(&cx, "<table><tr><input>", "<input><table><tbody><tr></tr></tbody></table>");
        check(&cx, "<table><input type=HIDDEN>text", "text<table><input type=\"HIDDEN\"></table>");
        check(&cx, "<table><div>x<p>y<div>z<tr><td>cell</table>",
            "<div>x<p>y</p><div>z</div></div><table><tbody><tr><td>cell</td></tr></tbody></table>");
        check(&cx, "<table><div class=x>before<span>middle</span>after</div><tr><td>cell</table>",
            concat!("<div class=\"x\">before<span>middle</span>after</div>",
                "<table><tbody><tr><td>cell</td></tr></tbody></table>"));
        check(&cx, "<table><div> <!--c--><br> </div>end<tr><td>A</table>",
            "<div> <!--c--><br> </div>end<table><tbody><tr><td>A</td></tr></tbody></table>");
    }

    #[test]
    fn checkpoints_preserve_table_and_mutated_text_across_collection() {
        let cx = Context::new(8 << 20, true).unwrap();
        let html = concat!("<div><table><script>start</script>first<script>edit</script>",
            "<tr><td>A</td></tr>next<script>read</script><tr><td>B</table></div>");
        let mut retained = None;
        let mut edited = None;
        let mut checkpoints = 0;
        let tree = parse_with_scripts(&cx, html.as_bytes(), |tree, script| -> Result<()> {
            cx.heap().collect();
            checkpoints += 1;
            let mut children = tree.nodes().children(4)?;
            let (_, table) = children.next_back().unwrap()?;
            assert_eq!(table.end(), tree.count());
            if script == "start" {
                assert_eq!(children.len(), 0);
                table.set_wrapper(cx.object().unwrap());
                retained = Some(table);
                return Ok(());
            }
            assert!(table.wrapper().same_bits(retained.as_ref().unwrap().wrapper()));
            assert_eq!(children.len(), 1);
            let (_, text) = children.next().unwrap()?;
            if script == "edit" {
                assert!(matches!(&*text.data(), Data::Text(t) if t == "first"));
                text.set_wrapper(cx.object().unwrap());
                text.replace_character_data(&[0xd83d, 0xde00], web_dom::CHARACTER_DATA_BUDGET)?;
                edited = Some(text);
            } else {
                assert_eq!(script, "read");
                assert!(text.wrapper().same_bits(edited.as_ref().unwrap().wrapper()));
                assert!(matches!(&*text.data(), Data::Text(t) if t == "😀next"));
            }
            Ok(())
        }).unwrap();
        assert_eq!(checkpoints, 3);
        assert_eq!(tree.nodes().position(&retained.unwrap()).unwrap(), 6);
        assert_eq!(tree.nodes().position(&edited.unwrap()).unwrap(), 5);
        assert!(serialize(&tree).unwrap().contains("<tr><td>B</td></tr>"));
    }

    #[test]
    fn scripts_in_cells_and_foster_branches_see_their_own_prefix() {
        let cx = Context::new(8 << 20, true).unwrap();
        let source = concat!("<!doctype html><table><td><link rel=stylesheet href=a.css><script>1</script>",
            "</td></tr><div><span>x</span></div><td>cell</table>");
        let tree = parse_with_scripts(&cx, source.as_bytes(), |tree, _| -> Result<()> {
            cx.heap().collect();
            assert!(current_is(tree, "td")?);
            assert_eq!(tree.nodes().children(4)?.len(), 1);
            Ok(())
        }).unwrap();
        assert_eq!(serialize(&tree).unwrap(), concat!("<!DOCTYPE html><html><head></head><body>",
            "<div><span>x</span></div><table><tbody><tr><td><link rel=\"stylesheet\" href=\"a.css\">",
            "<script>1</script></td></tr><tr><td>cell</td></tr></tbody></table></body></html>"));
        let tree = parse_with_scripts(&cx, b"<table><div>A<script>1</script>B</div><td>C", |tree, _| -> Result<()> {
            cx.heap().collect();
            assert_eq!(tree.nodes().children(4)?.len(), 2);
            assert_eq!(tree.node(4)?.end(), tree.current());
            Ok(())
        }).unwrap();
        assert!(serialize(&tree).unwrap().contains("<div>A<script>1</script>B</div><table>"));
    }

    #[test]
    fn foster_work_is_bounded_and_pending_cancellation_stays_observable() {
        let cx = Context::new(32 << 20, false).unwrap();
        let deep = format!("<table>{}x<tr><td>y", "<span>".repeat(256));
        let tree = parse(&cx, deep.as_bytes()).unwrap();
        assert_eq!(serialize(&tree).unwrap().matches("</span>").count(), 256);
        let too_deep = format!("<table>{}", "<span>".repeat(1600));
        assert!(matches!(parse(&cx, too_deep.as_bytes()), Err(Limit)));
        let copies = format!("<table>{}", format!("{}<tr>", "x".repeat(4096)).repeat(80));
        assert!(matches!(parse(&cx, copies.as_bytes()), Err(Limit)));
        for suffix in ["next", "<div>next", " <td>cell", "</table>"] {
            let html = format!("<table>first<script>stop</script>{suffix}");
            let mut index = None;
            let result = parse_with_scripts(&cx, html.as_bytes(), |tree, _| -> Result<()> {
                index = tree.index().borrow();
                cx.termination_flag().request();
                Ok(())
            });
            assert!(matches!(result, Err(Limit)));
            assert_eq!(cx.take_stop(), Some(js_engine::Stop::Terminated));
            let index = index.unwrap();
            assert!(matches!(&*index.node(4).unwrap().data(), Data::Text(text) if text == "first"));
            assert_eq!(index.count(), 8);
        }
    }

    #[test]
    fn formatting_markers_isolate_cells_and_captions_and_restore_outer_tokens() {
        let cx = Context::new(8 << 20, true).unwrap();
        check(&cx, "<b>x<table><td><i>a<td>b</table>c",
            "<b>x<table><tbody><tr><td><i>a</i></td><td>b</td></tr></tbody></table>c</b>");
        check(&cx, "<table><caption><i>C<td><b>A<table><td><em>B</table>C<td>D</table>E",
            concat!("<table><caption><i>C</i></caption><tbody><tr><td><b>A<table><tbody><tr>",
                "<td><em>B</em></td></tr></tbody></table>C</b></td><td>D</td></tr></tbody></table>E"));
        check(&cx, "<table><b>outside<tr>", "<b>outside</b><table><tbody><tr></tr></tbody></table>");
        check(&cx, "<table><b>x<tr><td>y</table>z",
            "<b>x</b><table><tbody><tr><td>y</td></tr></tbody></table><b>z</b>");
        check(&cx, "<table><a>1<td>2</td>3</table>",
            "<a>1</a><a>3</a><table><tbody><tr><td>2</td></tr></tbody></table>");
    }

    #[test]
    fn unsupported_reparenting_and_misplaced_tables_stop_explicitly() {
        let cx = Context::new(8 << 20, false).unwrap();
        for source in ["<table><select>", "<table><b><div>bad</b>", "<table><meta>", "<table><table>",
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
