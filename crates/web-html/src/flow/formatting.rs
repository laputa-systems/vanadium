//! HTML active formatting elements. Insertion tokens survive stack pops
//! and script edits. Each entry or marker costs an original parser node.

use super::{Flow, kind, open_tag};
use js_engine::Context;
use std::cell::Cell;
use std::num::NonZeroU32;
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Data, Element, Result, Tree};

enum Item {
    Marker(NonZeroU32),
    Formatting { token: Element, open: Cell<Option<NonZeroU32>> },
}

struct Entry {
    previous: Cell<Option<usize>>,
    item: Item,
}

struct Match {
    index: usize,
    newer: Option<usize>,
    open: Option<NonZeroU32>,
}

// Unlink entries without shifting indices or storing managed handles.
// Reconstructed elements update their entry in place.
pub(super) struct Formatting {
    entries: Buf<Entry>,
    last: Option<usize>,
    visits: Cell<usize>,
    bytes: Cell<usize>,
}

impl Formatting {
    pub(super) fn new() -> Self {
        Self { entries: Buf::new(), last: None, visits: Cell::new(1 << 20), bytes: Cell::new(8 << 20) }
    }

    fn entry(&self, index: usize) -> Result<&Entry> {
        self.visits.set(self.visits.get().checked_sub(1).ok_or(Limit)?);
        self.entries.as_slice().get(index).ok_or(Limit)
    }

    fn push(&mut self, item: Item) {
        let previous = Cell::new(self.last.replace(self.entries.as_slice().len()));
        self.entries.push(Entry { previous, item });
    }

    pub(super) fn mark(&mut self, key: NonZeroU32) { self.push(Item::Marker(key)); }

    fn unlink(&mut self, index: usize, newer: Option<usize>) -> Result<()> {
        let previous = self.entry(index)?.previous.get();
        if let Some(newer) = newer {
            self.entry(newer)?.previous.set(previous);
        } else {
            self.last = previous;
        }
        Ok(())
    }

    // Open ancestors, including those on a foster branch, have increasing
    // creation keys even when their preorder positions change.
    pub(super) fn popped(&mut self, key: NonZeroU32) -> Result<()> {
        let mut next = self.last;
        while let Some(index) = next {
            let entry = self.entry(index)?;
            next = entry.previous.get();
            match &entry.item {
                Item::Marker(start) if *start < key => break,
                Item::Marker(_) => self.last = next,
                Item::Formatting { open, .. } => {
                    if open.get().is_some_and(|start| start < key) { break; }
                    open.set(None);
                }
            }
        }
        Ok(())
    }

    fn charge(&self, amount: usize) -> Result<()> {
        self.bytes.set(self.bytes.get().checked_sub(amount).ok_or(Limit)?);
        Ok(())
    }

    fn copy(&self, token: &Element) -> Result<Element> {
        let mut attributes = Buf::new();
        for (key, value) in token.attributes.as_slice() {
            self.charge(size_of::<(String, String)>() + key.len() + value.len())?;
            attributes.push((key.clone(), value.clone()));
        }
        Ok(Element { tag: token.tag.clone(), attributes })
    }

    fn equivalent(&self, left: &Element, right: &Element) -> Result<bool> {
        let a = left.attributes.as_slice();
        let b = right.attributes.as_slice();
        if left.tag != right.tag || a.len() != b.len() { return Ok(false); }
        for (name, value) in a {
            self.charge(b.len() * name.len() + value.len())?;
            if right.attr(name) != Some(value) { return Ok(false); }
        }
        Ok(true)
    }

    // Noah's Ark clause. Forget the earliest of three equivalent tokens,
    // without removing it from the stack of open elements.
    pub(super) fn remember(&mut self, token: &Element, key: NonZeroU32) -> Result<()> {
        let mut next = self.last;
        let mut newer = None;
        let mut matches = 0;
        while let Some(index) = next {
            let entry = self.entry(index)?;
            let Item::Formatting { token: old, .. } = &entry.item else { break };
            if self.equivalent(token, old)? {
                matches += 1;
                if matches == 3 {
                    self.unlink(index, newer)?;
                    break;
                }
            }
            newer = next;
            next = entry.previous.get();
        }
        let token = self.copy(token)?;
        self.push(Item::Formatting { token, open: Cell::new(Some(key)) });
        Ok(())
    }

    fn contains(&self, key: NonZeroU32) -> Result<bool> {
        let mut next = self.last;
        while let Some(index) = next {
            let entry = self.entry(index)?;
            let Item::Formatting { open, .. } = &entry.item else { break };
            if open.get() == Some(key) { return Ok(true); }
            next = entry.previous.get();
        }
        Ok(false)
    }

    fn find(&self, tag: &str) -> Result<Option<Match>> {
        let mut next = self.last;
        let mut newer = None;
        while let Some(index) = next {
            let entry = self.entry(index)?;
            let Item::Formatting { token, open } = &entry.item else { break };
            if token.tag == tag {
                return Ok(Some(Match { index, newer, open: open.get() }));
            }
            newer = next;
            next = entry.previous.get();
        }
        Ok(None)
    }
}

impl Flow {
    // HTML adoption agency, up to the furthest block decision. With no
    // list entry, use the ordinary end-tag search (e.g. after eviction).
    pub(super) fn adopt(&mut self, tree: &mut Tree<'_>, tag: &str, start: bool) -> Result<()> {
        let active = self.formatting.find(tag)?;
        if start && active.is_none() { return Ok(()); }
        let foster = self.foster_key();
        let mut number = match foster {
            Some(key) => tree.parser_position(key)?,
            None => tree.current(),
        };
        // The current element may have been evicted even though an older
        // entry of the same name is still active across a block boundary.
        let current = tree.node(number)?;
        if open_tag(&current.data())? == tag && !self.formatting.contains(current.key())? {
            if foster.is_some() { return self.foster_end(tree, tag); }
            return self.close(tree, number);
        }
        if let Some(entry) = &active && entry.open.is_none() {
            return self.formatting.unlink(entry.index, entry.newer);
        }
        let mut block = false;
        while number != 0 {
            self.work = self.work.checked_sub(1).ok_or(Limit)?;
            let node = tree.node(number)?;
            let data = node.data();
            let name = open_tag(&data)?;
            if matches!(name, "body" | "html" | "table" | "td" | "th" | "caption" | "select") { break; }
            if name == tag && active.as_ref().is_none_or(|entry| entry.open == Some(node.key())) {
                if block { return Err(Unsupported("formatting adoption across a block")); }
                if let Some(entry) = active { self.formatting.unlink(entry.index, entry.newer)?; }
                if foster.is_some() { return self.foster_end(tree, tag); }
                return self.close(tree, number);
            }
            if kind(name)?.special() {
                if active.is_none() { return Ok(()); }
                block = true;
            }
            number = node.parent().filter(|&parent| parent < number).ok_or(Limit)?;
            if foster.is_some() && self.foster_boundary(tree, number)? { break; }
        }
        if start { return Err(Unsupported("nested anchor outside table scope")); }
        Ok(())
    }

    pub(super) fn reconstruct(&mut self, cx: &Context, tree: &mut Tree<'_>, foster: bool) -> Result<()> {
        let mut next = self.formatting.last;
        let mut pending = Buf::new();
        while let Some(index) = next {
            let entry = self.formatting.entry(index)?;
            let Item::Formatting { open, .. } = &entry.item else { break };
            if open.get().is_some() { break; }
            pending.push(index);
            next = entry.previous.get();
        }
        for &index in pending.as_slice().iter().rev() {
            cx.poll().map_err(|_| Limit)?;
            let entry = self.formatting.entry(index)?;
            let Item::Formatting { token, .. } = &entry.item else { unreachable!("pending entries exclude markers") };
            let data = Data::Element(self.formatting.copy(token)?);
            let key = tree.next_key()?;
            if foster { self.insert_foster(tree, data)?; } else { tree.append(data)?; }
            let Item::Formatting { open, .. } = &self.formatting.entry(index)?.item else {
                unreachable!("insertion does not change formatting entries")
            };
            open.set(Some(key));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, parse_with_scripts, serialize};
    use js_engine::Stop;

    #[test]
    fn scripts_retain_the_original_and_reconstruction_uses_the_creation_token() {
        let cx = Context::new(8 << 20, true).unwrap();
        let source = concat!("<p><b><i id=x class=start>one<script>edit</script></b>",
            "<script>gap</script>two<script>read</script></i>");
        let mut original = None;
        let mut calls = 0;
        let tree = parse_with_scripts(&cx, source.as_bytes(), |tree, script| -> Result<()> {
            calls += 1;
            cx.heap().collect();
            let current = tree.node(tree.current())?;
            match script {
                "edit" => {
                    assert_eq!(open_tag(&current.data())?, "i");
                    current.update_attribute("class", Some("changed"), web_dom::ATTRIBUTE_BUDGET)?;
                    current.set_wrapper(cx.object().unwrap());
                    original = Some(current);
                }
                "gap" => assert_eq!(open_tag(&current.data())?, "p"),
                "read" => {
                    let first = original.as_ref().unwrap();
                    let retained = tree.node(tree.nodes().position(first)?)?;
                    assert!(first.wrapper().same_bits(retained.wrapper()));
                    assert_ne!(first.key(), current.key());
                    assert!(!first.wrapper().same_bits(current.wrapper()));
                    for (node, class) in [(first, "changed"), (&current, "start")] {
                        let data = node.data();
                        let Data::Element(element) = &*data else { panic!("both nodes should be elements") };
                        assert_eq!(element.tag, "i");
                        assert_eq!(element.attr("id"), Some("x"));
                        assert_eq!(element.attr("class"), Some(class));
                    }
                }
                _ => panic!("unexpected parser callback"),
            }
            Ok(())
        }).unwrap();
        assert_eq!(calls, 3);
        assert_eq!(serialize(&tree).unwrap().matches("<i ").count(), 2);
    }

    #[test]
    fn reconstruction_observes_pending_stops_and_resource_limits() {
        let cx = Context::new(32 << 20, false).unwrap();
        let result = parse_with_scripts(&cx, b"<p><b>one</p><script>stop</script>two", |_, _| -> Result<()> {
            cx.termination_flag().request();
            Ok(())
        });
        assert!(matches!(result, Err(Limit)));
        assert_eq!(cx.take_stop(), Some(Stop::Terminated));
        let large = format!("<p><i title='{}'>{}", "x".repeat(128 << 10), "x<p>".repeat(80));
        assert!(matches!(parse(&cx, large.as_bytes()), Err(Limit)));
        let depth = format!("<p>{}</p>x", "<i>".repeat(2048));
        let tree = parse(&cx, depth.as_bytes()).unwrap();
        assert_eq!(serialize(&tree).unwrap().matches("<i>").count(), 2051);
        let distinct = format!("<p>{}</p>x", (0..1600).map(|i| format!("<b id={i}>")).collect::<String>());
        assert!(matches!(parse(&cx, distinct.as_bytes()), Err(Limit)));
    }
}
