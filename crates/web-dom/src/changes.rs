//! A single bounded inspector stream for one document.

use super::{Buf, Data, Error, Index, Node, Result, Shared};
use std::cell::Cell;
use std::num::NonZeroU32;

/// Maximum number of edits retained between drains.
pub const MAX_CHANGES: usize = 4096;

/// Maximum aggregate UTF-8 bytes of names, values and data between drains.
pub const MAX_CHANGE_BYTES: usize = 1 << 20;

/// One committed edit, addressed by stable [node keys](Node::key).
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    /// Set or remove a normalized attribute. Removal has no value.
    Attribute { node: NonZeroU32, name: String, value: Option<String> },
    /// Replace the contents of a text or comment node, including identical writes.
    CharacterData { node: NonZeroU32, data: String },
    /// Remove the subtree, then insert it under the destination parent.
    /// The next sibling after insertion is `before`, absent for append.
    /// This includes reinsertion at the same position.
    Move { node: NonZeroU32, parent: NonZeroU32, before: Option<NonZeroU32> },
}

/// The result of draining the document's change stream.
#[derive(Debug)]
pub enum Changes {
    /// Observation has not started or has been disabled.
    Disabled,
    /// History was lost. Start again with a fresh snapshot before replaying.
    Overflow,
    /// Apply these edits in order to the previous snapshot.
    Batch(Buf<Change>),
}

// A missing batch in an enabled stream is sticky overflow. Only plain data
// leaves the heap, so a drained batch never retains a document or a wrapper.
pub(super) type Stream = Shared<Cell<Option<(Buf<Change>, usize)>>>;

fn copy(text: &str, remaining: &mut usize) -> Option<String> {
    *remaining = remaining.checked_sub(text.len())?;
    let mut result = String::new();
    result.try_reserve_exact(text.len()).ok()?;
    result.push_str(text);
    Some(result)
}

impl Index {
    /// Start or reset inspection after taking a fresh snapshot of this tree.
    ///
    /// # Errors
    /// Returns [`Error::Unsupported`] for an incomplete document.
    pub fn observe_changes(&self) -> Result<()> {
        if !self.complete.get() { return Err(Error::Unsupported("observing a partial document")); }
        self.stream.set(Some(Shared::new(Cell::new(Some((Buf::new(), MAX_CHANGE_BYTES))))));
        Ok(())
    }

    /// Stop recording changes and discard any pending edits.
    pub fn disable_changes(&self) { self.stream.set(None); }

    /// Take all edits since observation began or the previous successful drain.
    ///
    /// Exceeding [`MAX_CHANGES`] or [`MAX_CHANGE_BYTES`], failing to copy a
    /// string or resuming parsing discards the entire batch. [`Changes::Overflow`]
    /// persists until a new observation or disable.
    pub fn drain_changes(&self) -> Changes {
        let Some(stream) = self.stream.get() else { return Changes::Disabled; };
        let stream = stream.get();
        let Some((records, _)) = stream.take() else { return Changes::Overflow; };
        stream.set(Some((Buf::new(), MAX_CHANGE_BYTES)));
        Changes::Batch(records)
    }

    fn record(&self, edit: impl FnOnce(&mut usize) -> Option<Change>) {
        let Some(stream) = self.stream.get() else { return; };
        let stream = stream.get();
        let Some((mut records, mut remaining)) = stream.take() else { return; };
        if records.as_slice().len() >= MAX_CHANGES { return; }
        let Some(change) = edit(&mut remaining) else { return; };
        records.push(change);
        stream.set(Some((records, remaining)));
    }

    /// Apply a live attribute edit, recording only changes to the attribute.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for a foreign node or an error from
    /// [`Node::update_attribute`]. A rejected edit records nothing.
    pub fn update_attribute(&self, node: &Node, name: &str, value: Option<&str>, remaining: usize) -> Result<usize> {
        self.position(node)?;
        node.edit_attribute(name, value, remaining, || self.record(|budget| {
            let name = copy(name, budget)?;
            let value = match value {
                Some(value) => Some(copy(value, budget)?),
                None => None,
            };
            Some(Change::Attribute { node: node.key(), name, value })
        }))
    }

    /// Apply a live character-data edit, recording every successful write.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for a foreign node or an error from
    /// [`Node::replace_character_data`]. A rejected edit records nothing.
    pub fn replace_character_data(&self, node: &Node, units: &[u16], remaining: usize) -> Result<usize> {
        self.position(node)?;
        let remaining = node.replace_character_data(units, remaining)?;
        self.record(|budget| {
            let data = node.data();
            let (Data::Text(text) | Data::Comment(text)) = &*data else {
                unreachable!("only character nodes accept character-data writes");
            };
            Some(Change::CharacterData { node: node.key(), data: copy(text, budget)? })
        });
        Ok(remaining)
    }

    pub(super) fn record_move(&self, parent: &Node, child: &Node) {
        self.record(|_| {
            let before = if child.end() == parent.end() { None } else { Some(self.node(child.end()).ok()?.key()) };
            Some(Change::Move { node: child.key(), parent: parent.key(), before })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CHARACTER_DATA_BUDGET, Element, Tree};
    use js_engine::Context;

    #[test]
    fn observation_requires_a_complete_document_and_rejects_foreign_writes() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        let mut other = Tree::new(&cx).unwrap();
        for document in [&mut tree, &mut other] {
            document.append(Data::Element(Element { tag: "body".into(), attributes: Buf::new() })).unwrap();
            document.append(Data::Text("old".into())).unwrap();
            document.close().unwrap();
            assert!(matches!(document.nodes().observe_changes(), Err(Error::Unsupported(_))));
            assert!(matches!(document.nodes().drain_changes(), Changes::Disabled));
            document.close().unwrap();
            document.nodes().observe_changes().unwrap();
        }
        let index = tree.nodes();
        let foreign = other.node(2).unwrap();
        assert_eq!(index.replace_character_data(&foreign, &[65], CHARACTER_DATA_BUDGET), Err(Error::Limit));
        assert_eq!(index.update_attribute(&other.node(1).unwrap(), "id", Some("x"), 512), Err(Error::Limit));
        assert!(matches!(&*foreign.data(), Data::Text(text) if text == "old"));
        assert!(matches!(&*other.node(1).unwrap().data(), Data::Element(e) if e.attr("id").is_none()));
        let local = tree.node(2).unwrap();
        assert_eq!(index.replace_character_data(&local, &[65; 4], 0), Err(Error::Limit));
        assert_eq!(index.update_attribute(&tree.node(1).unwrap(), "id", Some("x"), 0), Err(Error::Limit));
        for document in [&tree, &other] {
            assert!(matches!(document.nodes().drain_changes(), Changes::Batch(batch) if batch.as_slice().is_empty()));
        }
        index.replace_character_data(&local, &[65], CHARACTER_DATA_BUDGET).unwrap();
        tree.append(Data::Comment(String::new())).unwrap();
        assert!(matches!(tree.nodes().drain_changes(), Changes::Overflow));
    }
}
