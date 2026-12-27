#[path = "result.rs"]
mod result;

use super::{Error, Page};
use crate::scripts::{failure, poll};
use js_engine::{Buf, Lease};
use std::num::NonZeroU32;
use web_css::{SelectorError, SelectorQuery};
use web_dom::{Data, Node};
use web_protocol::{NodeKind, MAX_DOM, MAX_LISTENERS, MAX_NODES, MAX_SELECTOR};

const _: () = {
    assert!(web_dom::MAX_NODES == web_protocol::MAX_NODES);
    assert!(web_dom::MAX_CHANGES == web_protocol::MAX_CHANGES);
    assert!(web_dom::MAX_CHANGE_BYTES == web_protocol::MAX_CHANGE_BYTES);
};

struct Entry {
    number: usize,
    parent: usize,
    node: Lease<Node>,
}

fn copy_text(text: &str) -> Result<String, Error> {
    let mut copy = String::new();
    copy.try_reserve_exact(text.len()).map_err(|_| Error::Limit)?;
    copy.push_str(text);
    Ok(copy)
}

impl Page<'_> {
    fn descendants(&self, scope: usize) -> Result<impl Iterator<Item = Result<Entry, Error>>, Error> {
        let tree = &self.loaded.tree;
        if tree.count() > MAX_NODES { return Err(Error::Limit); }
        if scope >= tree.count() { return Err(Error::Failed("invalid node number")); }
        let root = tree.node(scope)?;
        if !matches!(&*root.data(), Data::Document | Data::Element(_)) {
            return Err(Error::Failed("invalid query scope"));
        }
        let end = root.end();
        if end <= scope || end > tree.count() { return Err(Error::Limit); }
        let mut parent = scope;
        Ok((scope + 1..end).map(move |number| {
            poll(self.cx)?;
            while tree.node(parent)?.end() <= number {
                poll(self.cx)?;
                parent = tree.node(parent)?.parent().filter(|&p| p >= scope && p < parent).ok_or(Error::Limit)?;
            }
            let node = tree.node(number)?;
            if node.parent() != Some(parent) || node.end() <= number || node.end() > tree.node(parent)?.end() {
                return Err(Error::Limit);
            }
            let entry = Entry { number, parent, node };
            if entry.node.end() > number + 1 {
                if !matches!(&*entry.node.data(), Data::Element(_)) { return Err(Error::Limit); }
                parent = number;
            }
            Ok(entry)
        }))
    }

    /// Return (node count, listener count) without running script or serializing the tree.
    /// Include the document itself, implied elements, whitespace and every live
    /// listener registered on these nodes.
    ///
    /// # Errors
    /// Returns [Error::Interrupted] on cancellation, [Error::Limit] for invalid
    /// counts or unavailable nodes and [Error::Failed] for invalid wrappers.
    pub fn counters(&self) -> Result<(u32, u32), Error> {
        poll(self.cx)?;
        let tree = &self.loaded.tree;
        let nodes = tree.count();
        if !(1..=MAX_NODES).contains(&nodes) { return Err(Error::Limit); }
        let mut listeners = 0_u32;
        for number in 0..nodes {
            let node = tree.node(number)?;
            let count = web_api_dom::listener_count(self.cx, &node)
                .map_err(|_| failure(self.cx, "counting event listeners"))?;
            listeners = listeners.checked_add(u32::try_from(count).map_err(|_| Error::Limit)?)
                .filter(|&total| total <= MAX_LISTENERS).ok_or(Error::Limit)?;
        }
        Ok((nodes as u32, listeners))
    }

    /// Start or reset observation and return the snapshot preceding the next edits.
    ///
    /// Use [`Self::drain_changes`] after each script turn. Calling [`Self::snapshot`]
    /// alone leaves the observation stream unchanged.
    ///
    /// # Errors
    /// On a [snapshot error](Self::snapshot) any previous stream is preserved.
    pub fn observe_changes(&self) -> Result<Buf<web_protocol::Node>, Error> {
        let snapshot = self.snapshot()?;
        self.loaded.tree.nodes().observe_changes()?;
        Ok(snapshot)
    }

    /// Stop recording DOM changes and discard all pending edits.
    pub fn disable_changes(&self) { self.loaded.tree.nodes().disable_changes(); }

    /// Drain this page's changes in order without running script.
    ///
    /// On [`web_dom::Changes::Overflow`] discard the old snapshot and call
    /// [`Self::observe_changes`] to obtain a fresh one and resume recording.
    pub fn drain_changes(&self) -> web_dom::Changes { self.loaded.tree.nodes().drain_changes() }

    /// Drain the same stream as [`Self::drain_changes`] into an owned protocol result.
    ///
    /// Use [`web_protocol::encode_changes`] for the sealed attachment. If
    /// delivery fails, start a fresh observation before applying more changes.
    pub fn drain_protocol_changes(&self) -> web_protocol::Changes {
        use web_dom::{Change, Changes};
        use web_protocol::{Change as Record, Changes as Reply};

        match self.drain_changes() {
            Changes::Disabled => Reply::Disabled,
            Changes::Overflow => Reply::Overflow,
            Changes::Batch(batch) => Reply::Batch(batch.as_slice().iter().map(|edit| match edit {
                Change::Attribute { node, name, value } => Record::Attribute {
                    node: *node, name: name.clone(), value: value.clone(),
                },
                Change::CharacterData { node, data } => Record::CharacterData { node: *node, data: data.clone() },
                Change::Move { node, parent, before } => Record::Move {
                    node: *node, parent: *parent, before: *before,
                },
            }).collect()),
        }
    }

    /// Copy the current DOM without running script. The document is node zero
    /// and its own parent. Node numbers and parents are preorder indices in this
    /// snapshot. Keys identify the same node across snapshots of this document.
    /// The returned strings remain valid after the page is dropped.
    ///
    /// # Errors
    /// Returns [Error::Interrupted] on cancellation or [Error::Limit] on a
    /// broken tree or if the complete wire snapshot exceeds [MAX_DOM] bytes.
    pub fn snapshot(&self) -> Result<Buf<web_protocol::Node>, Error> {
        poll(self.cx)?;
        let mut remaining = MAX_DOM;
        let mut charge = |size: Result<usize, web_protocol::Error>| -> Result<(), Error> {
            remaining = remaining.checked_sub(size.map_err(|_| Error::Limit)?).ok_or(Error::Limit)?;
            Ok(())
        };
        charge(web_protocol::Node::snapshot_overhead(self.loaded.tree.count()))?;
        let mut nodes = Buf::new();
        let key = self.loaded.tree.node(0)?.key();
        nodes.push(web_protocol::Node { key, parent: 0, kind: NodeKind::Document });
        for entry in self.descendants(0)? {
            let Entry { parent, node, .. } = entry?;
            let kind = match &*node.data() {
                Data::Document => return Err(Error::Limit),
                Data::Doctype => NodeKind::Doctype,
                Data::Comment(text) => {
                    charge(NodeKind::text_payload_len(text))?;
                    NodeKind::Comment(copy_text(text)?)
                }
                Data::Text(text) => {
                    charge(NodeKind::text_payload_len(text))?;
                    NodeKind::Text(copy_text(text)?)
                }
                Data::Element(element) => {
                    let attributes = element.attributes.as_slice();
                    charge(NodeKind::element_payload_len(&element.tag, attributes))?;
                    NodeKind::Element {
                        tag: copy_text(&element.tag)?,
                        attributes: attributes.iter().map(|(name, value)| {
                            Ok((copy_text(name)?, copy_text(value)?))
                        }).collect::<Result<_, Error>>()?,
                    }
                }
            };
            nodes.push(web_protocol::Node { key: node.key(), parent: parent as u32, kind });
        }
        poll(self.cx)?;
        Ok(nodes)
    }

    /// Return the first matching descendant in document order.
    ///
    /// The scope itself is excluded. Use zero for the document or an element's snapshot index.
    ///
    /// # Errors
    /// Returns [Error::Failed] for an invalid scope or selector, [Error::Unsupported] for
    /// unsupported selector syntax, [Error::Limit] for resource limits and
    /// [Error::Interrupted] on cancellation.
    pub fn query_selector(&self, scope: u32, selector: &[u16]) -> Result<Option<NonZeroU32>, Error> {
        poll(self.cx)?;
        let scope = scope as usize;
        let descendants = self.descendants(scope)?;
        if std::mem::size_of_val(selector) > MAX_SELECTOR { return Err(Error::Limit); }
        let source = String::from_utf16(selector).map_err(|_| Error::Unsupported("unpaired surrogate in selector"))?;
        let parsed = SelectorQuery::parse(self.loaded.tree.nodes(), scope, &source);
        poll(self.cx)?;
        let mut query = parsed.map_err(|error| match error {
            SelectorError::Invalid => Error::Failed("invalid selector"),
            SelectorError::Failed(error) => Error::from(error),
        })?;
        for entry in descendants {
            let number = entry?.number;
            if query.matches(number)? {
                poll(self.cx)?;
                return Ok(NonZeroU32::new(number as u32));
            }
        }
        poll(self.cx)?;
        Ok(None)
    }

    /// Serialize the live subtree at a snapshot index, including the selected
    /// node itself. Zero returns the entire document.
    ///
    /// # Errors
    /// Returns [Error::Failed] for an invalid index, [Error::Interrupted] on
    /// cancellation or [Error::Limit] if the serialization exceeds 8 MiB.
    pub fn outer_html(&self, node: u32) -> Result<String, Error> {
        poll(self.cx)?;
        if node as usize >= self.loaded.tree.count() { return Err(Error::Failed("invalid node number")); }
        web_html::outer_html(&self.loaded.tree, node as usize, || poll(self.cx))
    }
}

#[test]
fn live_copy_matches_the_wire_boundary_including_every_record_kind() {
    use super::{Loaded, Scripts};
    use web_protocol::encode_snapshot;

    let cx = js_engine::Context::new(16 << 20, false).unwrap();
    let snapshot = |padding: usize| -> Result<_, Error> {
        let mut tree = web_dom::Tree::new(&cx)?;
        tree.append(Data::Doctype)?;
        tree.append(Data::Comment("note".into()))?;
        let mut attributes = Buf::new();
        attributes.push(("id".into(), "α".into()));
        attributes.push(("data-empty".into(), String::new()));
        tree.append(Data::Element(web_dom::Element { tag: "html".into(), attributes }))?;
        tree.append(Data::Text("z".repeat(padding)))?;
        tree.close()?;
        tree.close()?;
        let scripts = Scripts::new(&cx, &tree)?;
        let loaded = Loaded { tree, styles: web_css::Styles::default() };
        Page { cx: &cx, loaded, scripts, scroll: Default::default() }.snapshot()
    };
    let fixed = encode_snapshot(snapshot(0).unwrap().as_slice()).unwrap().len();
    let exact = snapshot(MAX_DOM - fixed).unwrap();
    assert_eq!(encode_snapshot(exact.as_slice()).unwrap().len(), MAX_DOM);
    assert_eq!(snapshot(MAX_DOM - fixed + 1).unwrap_err(), Error::Limit);
}
