//! HTML "in table text" and the adjusted insertion location. Keep the
//! table stack on Tree. The open foster branch follows its own DOM parents
//! up to the sibling immediately before that table.

use crate::flow::{Flow, Kind, kind, open_tag};
use js_engine::Context;
use std::num::NonZeroU32;
use web_dom::Error::{Limit, Unsupported};
use web_dom::InsertionPoint::{AppendTo, BeforeTable};
use web_dom::{Buf, Data, MoveError, Result, Tree};

impl Flow {
    fn table_number(&self, tree: &Tree<'_>) -> Result<usize> {
        tree.parser_position(self.tables.active()?.ok_or(Limit)?.key)
    }

    pub(crate) fn fostering(&self) -> bool { self.tables.foster.is_some() }

    pub(in crate::flow) fn foster_key(&self) -> Option<NonZeroU32> { self.tables.foster }

    pub(in crate::flow) fn foster_boundary(&self, tree: &Tree<'_>, number: usize) -> Result<bool> {
        Ok(tree.node(self.table_number(tree)?)?.parent() == Some(number))
    }

    pub(crate) fn append_content(&mut self, tree: &mut Tree<'_>, data: Data) -> Result<()> {
        if self.fostering() { self.insert_foster(tree, data) } else { tree.append(data) }
    }

    pub(crate) fn insert_foster(&mut self, tree: &mut Tree<'_>, data: Data) -> Result<()> {
        let table = tree.node(self.table_number(tree)?)?;
        let parent = self.tables.foster.map(|key| tree.node(tree.parser_position(key)?)).transpose()?;
        let point = parent.as_deref().map_or(BeforeTable, AppendTo);
        let enter = matches!(data, Data::Element(_));
        let node = tree.insert_before_table(&table, point, data).map_err(|error| match error {
            // The stop remains pending on the context for the embedder.
            MoveError::Stopped | MoveError::Limit => Limit,
            MoveError::Hierarchy | MoveError::Foreign | MoveError::NotFound | MoveError::Incomplete => {
                Unsupported("table insertion point")
            }
        })?;
        if enter { self.tables.foster = Some(node.key()); }
        Ok(())
    }

    fn foster_parent(tree: &Tree<'_>, number: usize, owner: usize) -> Result<Option<NonZeroU32>> {
        let parent = tree.node(number)?.parent().filter(|&p| owner <= p && p < number).ok_or(Limit)?;
        if parent == owner { Ok(None) } else { Ok(Some(tree.node(parent)?.key())) }
    }

    pub(crate) fn close_content(&mut self, tree: &mut Tree<'_>) -> Result<()> {
        let Some(key) = self.tables.foster else { return tree.close() };
        let owner = tree.node(self.table_number(tree)?)?.parent().ok_or(Limit)?;
        self.tables.foster = Self::foster_parent(tree, tree.parser_position(key)?, owner)?;
        Ok(())
    }

    // Only pop after finding the matching element. A table token clears
    // the entire branch. Formatting tokens remain available for reconstruction.
    fn pop_foster(&mut self, tree: &Tree<'_>, target: Option<&str>) -> Result<bool> {
        let mut key = self.tables.foster;
        let owner = tree.node(self.table_number(tree)?)?.parent().ok_or(Limit)?;
        let target_kind = target.map(kind).transpose()?;
        while let Some(current) = key {
            self.work = self.work.checked_sub(1).ok_or(Limit)?;
            let number = tree.parser_position(current)?;
            let data = tree.node(number)?.data();
            let name = open_tag(&data)?;
            key = Self::foster_parent(tree, number, owner)?;
            let current_kind = kind(name)?;
            if target == Some(name) || (target_kind == Some(Kind::Heading) && current_kind == Kind::Heading) {
                self.formatting.popped(current)?;
                self.tables.foster = key;
                return Ok(true);
            }
            if key.is_none() && target.is_none() { self.formatting.popped(current)?; }
            if current_kind.special() && target_kind == Some(Kind::Inline) { return Ok(false); }
        }
        if target.is_none() { self.tables.foster = None; }
        Ok(false)
    }

    pub(super) fn clear_foster(&mut self, tree: &Tree<'_>) -> Result<()> {
        if self.fostering() { self.pop_foster(tree, None)?; }
        Ok(())
    }

    pub(in crate::flow) fn prepare_foster_start(&mut self, tree: &Tree<'_>, tag: &str) -> Result<()> {
        use Kind::*;
        let incoming = kind(tag)?;
        match incoming {
            Paragraph | Block | Rule | Heading | Pre => {
                self.pop_foster(tree, Some("p"))?;
                if incoming == Heading && let Some(key) = self.tables.foster {
                    let data = tree.node(tree.parser_position(key)?)?.data();
                    let name = open_tag(&data)?;
                    if kind(name)? == Heading { self.pop_foster(tree, Some(name))?; }
                }
            }
            Inline | Leaf | Formatting => {}
            _ => return Err(Unsupported("table foster element scope")),
        }
        Ok(())
    }

    pub(in crate::flow) fn foster_end(&mut self, tree: &Tree<'_>, tag: &str) -> Result<()> {
        if !self.pop_foster(tree, Some(tag))? && tag == "p" {
            return Err(Unsupported("implied foster paragraph"));
        }
        Ok(())
    }

    pub(crate) fn body_text(&mut self, cx: &Context, tree: &mut Tree<'_>, mut text: String) -> Result<()> {
        if !self.restricted_table_parent(tree)? {
            if !text.is_empty() { self.reconstruct(cx, tree, false)?; }
            return self.text(text);
        }
        // The tokenizer returns one contiguous run, including all decoded
        // character references. Move the entire run if any character is
        // non-space. Column groups instead consume their leading spaces.
        if !self.fostering() {
            let spaces = text.len() - text.trim_start_matches(crate::space).len();
            if spaces == text.len() { return self.text(text); }
            if crate::current_is(tree, "colgroup")? {
                let rest = text.split_off(spaces);
                self.text(text)?;
                self.close(tree, tree.current())?;
                text = rest;
            }
        }
        self.flush(tree)?;
        self.reconstruct(cx, tree, true)?;
        let (parent, at) = if let Some(key) = self.tables.foster {
            let parent = tree.parser_position(key)?;
            (parent, tree.node(parent)?.end())
        } else {
            let at = self.table_number(tree)?;
            (tree.node(at)?.parent().ok_or(Limit)?, at)
        };
        let previous = tree.node(at.checked_sub(1).ok_or(Limit)?)?;
        if previous.parent() == Some(parent) && let Data::Text(old) = &*previous.data() {
            // Preserve wrappers, including any edits made by the last
            // script. Only source bytes are added to the live text budget.
            self.tables.copy_work = self.tables.copy_work.checked_sub(old.len() + text.len()).ok_or(Limit)?;
            let mut units = Buf::new();
            for (i, unit) in old.encode_utf16().chain(text.encode_utf16()).enumerate() {
                if i % 4096 == 0 { cx.poll().map_err(|_| Limit)?; }
                units.push(unit);
            }
            cx.poll().map_err(|_| Limit)?;
            previous.replace_character_data(units.as_slice(), text.len())?;
            Ok(())
        } else {
            self.insert_foster(tree, Data::Text(text))
        }
    }
}
