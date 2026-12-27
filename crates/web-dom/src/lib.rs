//! A document owns a traced index of nodes in current preorder.
//! Node zero is the document. Each subtree occupies a contiguous range.
//!
//! ```
//! let cx = js_engine::Context::new(8 << 20, false).map_err(|_| web_dom::Error::Limit)?;
//! let mut tree = web_dom::Tree::new(&cx)?;
//! tree.append(web_dom::Data::Comment("note".into()))?;
//! tree.close()?;
//! assert_eq!(tree.node(1)?.parent(), Some(0));
//! let index = tree.index().borrow().ok_or(web_dom::Error::Limit)?;
//! assert_eq!(index.count(), tree.count());
//! let child = index.handle(1)?.borrow().ok_or(web_dom::Error::Limit)?;
//! assert!(child.wrapper().same_bits(js_engine::Value::undefined()));
//! # Ok::<(), web_dom::Error>(())
//! ```

mod changes;
mod insertion;
mod order;

#[doc(inline)]
pub use changes::{Change, Changes, MAX_CHANGES, MAX_CHANGE_BYTES};
#[doc(inline)]
pub use insertion::InsertionPoint;
#[doc(inline)]
pub use order::MoveError;
#[doc(inline)]
pub use js_engine::Buf;
use js_engine::{Context, Gc, Lease, Limit, List, Shared, Value, cell};
use std::fmt;
use std::num::NonZeroU32;
use std::ops::Deref;

/// A document operation exceeded its budget or needs an unimplemented feature.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Limit,
    Unsupported(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit => f.write_str("page resource limit"),
            Self::Unsupported(feature) => write!(f, "unsupported {feature}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<Limit> for Error {
    fn from(_: Limit) -> Self { Self::Limit }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Lifetime node creation budget including the document, implied elements and text.
pub const MAX_NODES: usize = 8192;
const _: () = assert!(MAX_NODES <= u16::MAX as usize);

/// Maximum growth in live attribute storage per document beyond its source.
pub const ATTRIBUTE_BUDGET: usize = 1 << 20;

/// Maximum growth in live UTF-8 text and comment bytes per document.
pub const CHARACTER_DATA_BUDGET: usize = 1 << 20;

/// The HTML tokenizer admits names up to 128 UTF-8 bytes.
pub const MAX_ATTRIBUTE_NAME: usize = 128;

/// DOM §1.4 accepts arbitrary UTF-16 code units except ASCII whitespace,
/// NUL, '/', '=' and '>'. Storage limits and UTF-8 conversion are separate.
pub fn valid_attribute_local_name(mut units: impl Iterator<Item = u16>) -> bool {
    let valid = |unit| match u8::try_from(unit) {
        Ok(byte) => !byte.is_ascii_whitespace() && !matches!(byte, 0 | b'/' | b'=' | b'>'),
        Err(_) => true,
    };
    units.next().is_some_and(valid) && units.all(valid)
}

/// HTML element names and attributes are stored in normalized form, in source order.
#[derive(Debug)]
pub struct Element {
    pub tag: String,
    pub attributes: Buf<(String, String)>,
}

impl Element {
    /// Value of a normalized attribute name, including the empty string when present.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes.as_slice().iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    fn check_mutation(&self, name: &str, value: Option<&str>) -> Result<()> {
        if name.starts_with("on") { return Err(Error::Unsupported("event handler")); }
        let resource = matches!(name, "src" | "srcset" | "srcdoc" | "href" | "xlink:href" | "action"
            | "formaction" | "ping" | "poster" | "background" | "manifest" | "nonce" | "attributionsrc");
        let metadata = matches!(self.tag.as_str(), "link" | "style" | "script" | "meta")
            && !matches!(name, "id" | "class" | "lang" | "dir" | "hidden")
            && !name.starts_with("data-") && !name.starts_with("aria-");
        if resource || metadata { return Err(Error::Unsupported("active or resource attribute")); }
        if name == "style" && let Some(css) = value {
            if css.contains(['\\', '@']) { return Err(Error::Unsupported("CSS escape or at-rule")); }
            for (i, _) in css.match_indices('(') {
                let function = css[..i].rsplit([':', ' ', '\t', '\n', '\r', '\x0c', ',']).next().unwrap_or("");
                if !["rgb", "rgba", "hsl", "hsla", "hwb"].iter().any(|f| function.eq_ignore_ascii_case(f)) {
                    return Err(Error::Unsupported("inline style function"));
                }
            }
        }
        Ok(())
    }
}

/// A document node's payload, separate from its traced links.
#[derive(Debug)]
pub enum Data {
    Document,
    Doctype,
    Element(Element),
    Text(String),
    Comment(String),
}

cell! {
    pub struct Node {
        ordinal: u16,
        number: usize,
        parent: Option<Gc<Node>>,
        children: List<Gc<Node>>,
        data: Shared<Data>,
        end: usize,
        wrapper: Value,
    }
}

impl fmt::Debug for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Node").field("key", &self.key())
            .field("number", &self.number.get()).field("end", &self.end()).finish()
    }
}

impl Node {
    /// Stable creation key in this document, starting at one for the document.
    ///
    /// The first argument to [`Node::new`] is a zero-based creation ordinal.
    /// Creation order is independent of the current preorder used for traversal.
    pub fn key(&self) -> NonZeroU32 {
        NonZeroU32::new(u32::from(self.ordinal.get()) + 1).expect("one plus a u16 is a nonzero u32")
    }

    /// Snapshot without managed references. Read it again after running script.
    pub fn data(&self) -> impl Deref<Target = Data> + use<> { self.data.get().get() }

    /// Replace text or comment data and return the remaining document budget.
    ///
    /// Start with [`CHARACTER_DATA_BUDGET`]. Existing snapshots retain the old data.
    /// This parser operation bypasses inspection. For a live document use
    /// [`Index::replace_character_data`].
    ///
    /// # Errors
    /// Rejects non-character nodes, unpaired surrogates, excess growth and changes
    /// requiring stylesheet invalidation. Failure leaves the node unchanged.
    pub fn replace_character_data(&self, units: &[u16], remaining: usize) -> Result<usize> {
        let data = self.data();
        let (old, kind): (&str, fn(String) -> Data) = match &*data {
            Data::Text(text) => (text, Data::Text),
            Data::Comment(text) => (text, Data::Comment),
            _ => return Err(Error::Unsupported("non-character node")),
        };
        let available = remaining.checked_add(old.len()).ok_or(Error::Limit)?;
        if units.len() > available { return Err(Error::Limit); }
        let mut text = String::from_utf16(units)
            .map_err(|_| Error::Unsupported("unpaired surrogate in character data"))?;
        if text == old { return Ok(remaining); }
        if let Some(parent) = self.parent.get().and_then(Gc::borrow)
            && matches!(&*parent.data(), Data::Element(element) if element.tag == "style") {
            return Err(Error::Unsupported("style sheet mutation"));
        }
        let remaining = available.checked_sub(text.len()).ok_or(Error::Limit)?;
        text.shrink_to_fit();
        self.data.set(Shared::new(kind(text)));
        Ok(remaining)
    }

    /// Replace or remove a normalized HTML attribute and return the remaining budget.
    /// The caller starts with [`ATTRIBUTE_BUDGET`].
    /// The old snapshot stays valid until the last reader releases it.
    /// This parser operation bypasses inspection. For a live document use
    /// [`Index::update_attribute`].
    ///
    /// # Errors
    /// A rejected update leaves the node and budget unchanged. Resource and
    /// active-content changes need host support. HTML limits also apply here.
    pub fn update_attribute(&self, name: &str, value: Option<&str>, remaining: usize) -> Result<usize> {
        self.edit_attribute(name, value, remaining, || {})
    }

    fn edit_attribute(&self, name: &str, value: Option<&str>, remaining: usize, changed: impl FnOnce())
        -> Result<usize> {
        let data = self.data();
        let Data::Element(element) = &*data else { return Err(Error::Unsupported("non-element attribute")); };
        if name.len() > MAX_ATTRIBUTE_NAME { return Err(Error::Limit); }
        if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
            return Err(Error::Unsupported("non-normalized HTML attribute"));
        }
        if value.is_some() && !valid_attribute_local_name(name.encode_utf16()) {
            return Err(Error::Unsupported("invalid attribute local name"));
        }
        let old = element.attr(name);
        if old.is_none() && value.is_none() { return Ok(remaining); }
        element.check_mutation(name, value)?;
        if old == value { return Ok(remaining); }
        let entries = element.attributes.as_slice();
        if value.is_some_and(|value| value.len() > ATTRIBUTE_BUDGET) || (old.is_none() && entries.len() >= 64) {
            return Err(Error::Limit);
        }
        let charge = |text: &str| size_of::<(String, String)>() + name.len() + text.len();
        let remaining = remaining.checked_add(old.map_or(0, charge))
            .and_then(|available| available.checked_sub(value.map_or(0, charge))).ok_or(Error::Limit)?;
        let mut attributes = Buf::new();
        for (key, text) in entries {
            if key != name {
                attributes.push((key.clone(), text.clone()));
            } else if let Some(value) = value {
                attributes.push((key.clone(), value.to_owned()));
            }
        }
        if old.is_none() && let Some(value) = value {
            attributes.push((name.to_owned(), value.to_owned()));
        }
        self.data.set(Shared::new(Data::Element(Element { tag: element.tag.clone(), attributes })));
        changed();
        Ok(remaining)
    }

    /// The parent node number, absent on the document.
    pub fn parent(&self) -> Option<usize> {
        self.parent.get()?.borrow().map(|node| node.number.get())
    }

    fn checked_parent(&self, number: usize) -> Result<usize> {
        match self.parent() {
            Some(parent) if parent < number => Ok(parent),
            None if number == 0 => Ok(0),
            _ => Err(Error::Limit),
        }
    }

    /// First node beyond the subtree at the last checkpoint or close.
    pub fn end(&self) -> usize { self.end.get() }

    /// The default world's script object, or undefined until first requested.
    pub fn wrapper(&self) -> Value { self.wrapper.get() }

    /// Cache the default world's script object as a traced edge.
    pub fn set_wrapper(&self, wrapper: Value) { self.wrapper.set(wrapper); }
}

cell! {
    pub struct Index {
        nodes: List<Gc<Node>>,
        created: u16,
        complete: bool,
        revision: u64,
        pressed: Option<Gc<Node>>,
        stream: Option<changes::Stream>,
    }
}

impl fmt::Debug for Index {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Index").field("count", &self.count()).finish()
    }
}

impl Index {
    // Keys are never returned to the budget, even if a node leaves the index.
    fn allocate_ordinal(&self) -> Result<u16> {
        let created = self.created.get();
        if usize::from(created) >= MAX_NODES { return Err(Error::Limit); }
        self.created.set(created + 1);
        Ok(created)
    }

    /// Number of nodes including the document.
    pub fn count(&self) -> usize { self.nodes.get().len() }

    /// Retain the pressed node until release or removal from this document.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for an unavailable target.
    pub fn begin_press(&self, number: usize) -> Result<()> {
        let target = self.handle(number)?;
        self.pressed.set(Some(target));
        Ok(())
    }

    /// Consume the press and return the target's current position if still eligible.
    ///
    /// Moving the target or any ancestor cancels the press, even if the
    /// final tree order is unchanged. Moving a sibling preserves it.
    pub fn take_press(&self) -> Option<usize> {
        let target = self.pressed.get()?;
        self.pressed.set(None);
        Some(target.borrow().expect("the index traces the pressed target").number.get())
    }

    /// Look up a node without exposing the mutable backing list.
    ///
    /// # Errors
    /// Returns a limit for a missing entry.
    pub fn handle(&self, number: usize) -> Result<Gc<Node>> {
        self.nodes.get().get(number).ok_or(Error::Limit)
    }

    /// Resolve a retained node to its current preorder position.
    ///
    /// Use the result only until the next tree change. Creation keys can
    /// repeat across documents, so the slot must contain the same live node.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for foreign nodes or stale index entries.
    pub fn position(&self, node: &Node) -> Result<usize> {
        let number = node.number.get();
        if !std::ptr::eq(&*self.node(number)?, node) { return Err(Error::Limit); }
        Ok(number)
    }

    /// Lease a node by its current preorder position.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for an out-of-bounds or unavailable node.
    pub fn node(&self, number: usize) -> Result<Lease<Node>> {
        self.handle(number)?.borrow().ok_or(Error::Limit)
    }

    /// Iterate over direct children present at the time of the call, in tree order.
    /// The index traces the list even while the parser has the parent open.
    /// The iterator retains its original length. Obtain a new iterator to
    /// include children appended since the call. Reordering or inserting
    /// before a sibling invalidates existing iterators.
    ///
    /// # Errors
    /// Missing nodes and inconsistent child links return [`Error::Limit`].
    /// A stale iterator returns [`Error::Limit`] for every remaining item.
    pub fn children(&self, parent: usize)
        -> Result<impl DoubleEndedIterator<Item = Result<(usize, Lease<Node>)>> + ExactSizeIterator + '_> {
        let owner = self.node(parent)?;
        let revision = self.revision.get();
        let len = owner.children.get().len();
        if len > self.count() { return Err(Error::Limit); }
        Ok((0..len).map(move |i| {
            if self.revision.get() != revision { return Err(Error::Limit); }
            let child = owner.children.get().get(i).and_then(Gc::borrow).ok_or(Error::Limit)?;
            let number = self.position(&child)?;
            if number <= parent || child.parent() != Some(parent) {
                return Err(Error::Limit);
            }
            Ok((number, child))
        }))
    }

    /// Read the first HTML title's child text and collapse ASCII whitespace.
    /// Does not look up script properties or invoke callbacks.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for an invalid tree or more than 1 MiB of title text.
    pub fn title(&self) -> Result<String> {
        for i in 1..self.count() {
            if !matches!(&*self.node(i)?.data(), Data::Element(e) if e.tag == "title") { continue; }
            let mut title = String::new();
            let mut space = false;
            let mut remaining = 1usize << 20;
            for child in self.children(i)? {
                let data = child?.1.data();
                let Data::Text(text) = &*data else { continue; };
                remaining = remaining.checked_sub(text.len()).ok_or(Error::Limit)?;
                for ch in text.chars() {
                    if ch.is_ascii_whitespace() { space = !title.is_empty(); continue; }
                    if space { title.push(' '); space = false; }
                    title.push(ch);
                }
            }
            return Ok(title);
        }
        Ok(String::new())
    }
}

/// The index stays leased even across collections triggered by a resource callback.
#[derive(Debug)]
pub struct Tree<'a> {
    cx: &'a Context,
    handle: Gc<Index>,
    index: Lease<Index>,
    current: usize,
    // Creation ordinal to preorder at the last insertion. Appends since
    // then have matching ordinals and positions. No managed handles here.
    positions: Buf<usize>,
    insertion_work: usize,
}

impl<'a> Tree<'a> {
    /// Create the document node in the agent's heap.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] if the index or root cannot be allocated.
    pub fn new(cx: &'a Context) -> Result<Self> {
        let heap = cx.heap();
        let handle = heap.try_alloc(Index::new(heap.list_of(), 0, false, 0, None, None))?;
        let index = handle.borrow().ok_or(Error::Limit)?;
        let root = Node::new(
            index.allocate_ordinal()?, 0, None, heap.list_of(), Shared::new(Data::Document), 1, Value::undefined(),
        );
        index.nodes.get().push(heap, heap.try_alloc(root)?)?;
        Ok(Self { cx, handle, index, current: 0, positions: Buf::new(), insertion_work: 1 << 20 })
    }

    /// Share the live node index with script bindings.
    /// The caller must trace this handle if it outlives the tree.
    pub fn index(&self) -> Gc<Index> { self.handle }

    /// Borrow the index pinned by this tree without acquiring another lease.
    pub fn nodes(&self) -> &Index { &self.index }

    /// Number of nodes, including the document.
    pub fn count(&self) -> usize { self.index.count() }

    /// Lease a node by its current preorder position.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for an out-of-bounds or unavailable node.
    pub fn node(&self, number: usize) -> Result<Lease<Node>> {
        self.index.node(number)
    }

    /// Read the live document's title without evaluating JavaScript.
    ///
    /// # Errors
    /// See [`Index::title`].
    pub fn title(&self) -> Result<String> { self.index.title() }

    /// Parent of the next insertion.
    pub fn current(&self) -> usize { self.current }

    /// Document-local key of the next node the parser will create.
    ///
    /// # Errors
    /// Returns a limit if the lifetime node budget is exhausted.
    pub fn next_key(&self) -> Result<NonZeroU32> {
        let ordinal = self.index.created.get();
        if usize::from(ordinal) >= MAX_NODES { return Err(Error::Limit); }
        Ok(NonZeroU32::new(u32::from(ordinal) + 1).expect("one plus a u16 is nonzero"))
    }

    /// Resolve a key saved by this parser in this document. Keys alone do
    /// not establish membership. Use [`Index::position`] for retained nodes.
    ///
    /// # Errors
    /// Returns a limit if parsing has finished or the slot is invalid.
    pub fn parser_position(&self, key: NonZeroU32) -> Result<usize> {
        if self.index.complete.get() { return Err(Error::Limit); }
        let ordinal = (key.get() - 1) as usize;
        let number = self.positions.as_slice().get(ordinal).copied().unwrap_or(ordinal);
        if self.node(number)?.key() != key { return Err(Error::Limit); }
        Ok(number)
    }

    /// Append a child, entering it if it is an element.
    ///
    /// # Errors
    /// Discard the tree on allocation failure, a second document node or
    /// exceeding the node budget. Open ancestors use their existing parent
    /// links, so nesting is bounded by the same budget.
    pub fn append(&mut self, data: Data) -> Result<()> {
        let number = self.count();
        if matches!(data, Data::Document) { return Err(Error::Limit); }
        let enter = matches!(data, Data::Element(_));
        let heap = self.cx.heap();
        let nodes = self.index.nodes.get();
        let parent = self.index.handle(self.current)?;
        let node = heap.try_alloc(Node::new(
            self.index.allocate_ordinal()?, number, Some(parent), heap.list_of(), Shared::new(data),
            number + 1, Value::undefined(),
        ))?;
        nodes.push(heap, node)?;
        self.node(self.current)?.children.get().push(heap, node)?;
        if self.index.complete.get() && let Some(stream) = self.index.stream.get() {
            stream.get().set(None);
        }
        self.index.complete.set(false);
        if enter { self.current = number; }
        Ok(())
    }

    /// Publish the current subtree ranges before running script. Walk at most
    /// one node per open ancestor, leaving the insertion point unchanged.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for a missing node or an invalid parent.
    pub fn checkpoint(&self) -> Result<()> {
        let end = self.count();
        let mut number = self.current;
        loop {
            let node = self.node(number)?;
            let parent = node.checked_parent(number)?;
            node.end.set(end);
            if number == 0 { return Ok(()); }
            number = parent;
        }
    }

    /// Finish the current element, or the document when no elements remain open.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for an unavailable node or invalid parent.
    pub fn close(&mut self) -> Result<()> {
        let document = self.current == 0;
        let node = self.node(self.current)?;
        self.current = node.checked_parent(self.current)?;
        node.end.set(self.count());
        if document { self.index.complete.set(true); }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creation_budget_is_independent_of_preorder_and_local_to_the_document() {
        let cx = Context::new(8 << 20, true).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        assert_eq!(tree.node(0).unwrap().key(), NonZeroU32::MIN);
        // Reserve keys without attaching nodes to the tree.
        for ordinal in 1..MAX_NODES - 1 {
            assert_eq!(usize::from(tree.nodes().allocate_ordinal().unwrap()), ordinal);
        }
        cx.heap().collect();
        tree.append(Data::Comment("last".into())).unwrap();
        assert_eq!(tree.node(1).unwrap().key().get(), MAX_NODES as u32);
        assert_eq!(tree.append(Data::Comment("overflow".into())), Err(Error::Limit));
        assert_eq!(tree.nodes().allocate_ordinal(), Err(Error::Limit));
        assert_eq!(tree.node(0).unwrap().key(), NonZeroU32::MIN);
        assert_eq!(tree.node(1).unwrap().key().get(), MAX_NODES as u32);
        assert_eq!(tree.count(), 2);
        let mut next = Tree::new(&cx).unwrap();
        next.append(Data::Comment("first".into())).unwrap();
        assert_eq!(next.node(1).unwrap().key().get(), 2);
    }

    #[test]
    fn positions_check_membership_and_follow_reordered_nodes() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        let mut other = Tree::new(&cx).unwrap();
        tree.append(Data::Comment("first".into())).unwrap();
        tree.append(Data::Comment("second".into())).unwrap();
        other.append(Data::Comment("foreign".into())).unwrap();
        let first = tree.node(1).unwrap();
        let second = tree.node(2).unwrap();
        let foreign = other.node(1).unwrap();
        let index = tree.nodes();
        assert_eq!(first.key(), foreign.key());
        assert_eq!(index.position(&foreign), Err(Error::Limit));
        assert_eq!(index.position(&first), Ok(1));
        let a = index.handle(1).unwrap();
        let b = index.handle(2).unwrap();
        let nodes = index.nodes.get();
        assert!(nodes.set(1, b) && nodes.set(2, a));
        assert_eq!(index.position(&first), Err(Error::Limit));
        assert_eq!(index.position(&second), Err(Error::Limit));
        first.number.set(2);
        first.end.set(3);
        second.number.set(1);
        second.end.set(2);
        let children = tree.node(0).unwrap().children.get();
        assert!(children.set(0, b) && children.set(1, a));
        cx.heap().collect();
        assert_eq!(index.position(&first), Ok(2));
        assert_eq!(index.position(&second), Ok(1));
        assert_eq!(index.children(0).unwrap().next().unwrap().unwrap().1.key(), second.key());
        nodes.truncate(2);
        assert_eq!(index.position(&first), Err(Error::Limit));
    }

    #[test]
    fn shared_index_and_default_wrapper_survive_collection() {
        let cx = Context::new(8 << 20, true).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        tree.append(Data::Comment("child".into())).unwrap();
        tree.close().unwrap();
        let index = tree.index().borrow().unwrap();
        assert_eq!(index.count(), 2);
        assert!(matches!(index.handle(2), Err(Error::Limit)));
        assert!(tree.node(1).unwrap().wrapper().same_bits(Value::undefined()));
        let wrapper = cx.object_with_prototype(Value::null()).unwrap();
        tree.node(1).unwrap().set_wrapper(wrapper);
        drop(tree);
        cx.heap().collect();
        let node = index.handle(1).unwrap().borrow().unwrap();
        assert_eq!(node.parent(), Some(0));
        assert!(node.wrapper().same_bits(wrapper));
        assert!(node.wrapper().downcast::<js_engine::Object>().is_some());
    }

    #[test]
    fn attribute_names_are_validated_before_storage() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        tree.append(Data::Element(Element { tag: "div".into(), attributes: Buf::new() })).unwrap();
        let node = tree.node(1).unwrap();
        assert!(valid_attribute_local_name([0xd800, 0x120, 0x0b].into_iter()));
        for name in ["", "a\0", "\t", "\r", "\n", "\x0c", " ", "x/y", "=", ">"] {
            assert!(!valid_attribute_local_name(name.encode_utf16()));
            assert!(matches!(node.update_attribute(name, Some("x"), ATTRIBUTE_BUDGET), Err(Error::Unsupported(_))));
            assert_eq!(node.update_attribute(name, None, ATTRIBUTE_BUDGET), Ok(ATTRIBUTE_BUDGET));
        }
        let Data::Element(element) = &*node.data() else { unreachable!() };
        assert!(element.attributes.as_slice().is_empty());
    }

    #[test]
    fn character_snapshots_and_byte_charges_survive_replacement() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        tree.append(Data::Comment("a".into())).unwrap();
        let node = tree.node(1).unwrap();
        let original = node.data();
        let remaining = node.replace_character_data(&[0xd83d, 0xde00], 3).unwrap();
        assert_eq!(remaining, 0);
        assert_eq!(node.replace_character_data(&[0x800, 0x800], remaining), Err(Error::Limit));
        assert_eq!(node.replace_character_data(&[0xdc00], remaining),
            Err(Error::Unsupported("unpaired surrogate in character data")));
        assert!(matches!(&*node.data(), Data::Comment(text) if text == "😀"));
        assert_eq!(node.replace_character_data(&[], remaining), Ok(4));
        assert!(matches!(&*original, Data::Comment(text) if text == "a"));
    }

    #[test]
    fn attribute_growth_is_bounded_and_replacement_releases_storage() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        tree.append(Data::Element(Element { tag: "div".into(), attributes: Buf::new() })).unwrap();
        let node = tree.node(1).unwrap();
        let budget = node.update_attribute("id", Some("old"), ATTRIBUTE_BUDGET).unwrap();
        let snapshot = node.data();
        let full = "z".repeat(ATTRIBUTE_BUDGET);
        assert_eq!(node.update_attribute("id", Some(&full), budget), Err(Error::Limit));
        let Data::Element(unchanged) = &*node.data() else { panic!() };
        assert_eq!(unchanged.attr("id"), Some("old"));
        let remaining = node.update_attribute("class", Some(&full[..budget - 5 - size_of::<(String, String)>()]), budget).unwrap();
        assert_eq!(remaining, 0);
        assert_eq!(node.update_attribute("id", Some("longer"), remaining), Err(Error::Limit));
        let remaining = node.update_attribute("class", None, remaining).unwrap();
        assert_eq!(remaining, budget);
        let remaining = node.update_attribute("id", Some("new"), remaining).unwrap();
        assert_eq!(remaining, budget);
        let Data::Element(original) = &*snapshot else { panic!() };
        assert_eq!(original.attr("id"), Some("old"));
        assert_eq!(node.update_attribute("id", None, remaining), Ok(ATTRIBUTE_BUDGET));
    }

    #[test]
    fn title_reads_only_direct_text_of_the_first_title() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        let element = |tag: &str| Data::Element(Element { tag: tag.into(), attributes: Buf::new() });
        assert_eq!(tree.title().unwrap(), "");
        tree.append(element("title")).unwrap();
        tree.append(Data::Text(" \tOne".into())).unwrap();
        tree.append(Data::Comment("hidden".into())).unwrap();
        tree.append(element("span")).unwrap();
        tree.append(Data::Text("hidden".into())).unwrap();
        tree.close().unwrap();
        tree.append(Data::Text("word \n".into())).unwrap();
        assert_eq!(tree.title().unwrap(), "Oneword");
        tree.append(Data::Text("\x0c next\u{a0} \t".into())).unwrap();
        tree.close().unwrap();
        tree.append(element("title")).unwrap();
        tree.append(Data::Text("other".into())).unwrap();
        cx.heap().collect();
        assert_eq!(tree.title().unwrap(), "Oneword next\u{a0}");
    }

    #[test]
    fn title_rejects_oversized_text_and_inconsistent_links() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        tree.append(Data::Element(Element { tag: "title".into(), attributes: Buf::new() })).unwrap();
        tree.append(Data::Text("a".repeat(1 << 20))).unwrap();
        tree.append(Data::Text("b".into())).unwrap();
        assert_eq!(tree.title(), Err(Error::Limit));
        let index = tree.index().borrow().unwrap();
        assert!(index.children(tree.count()).is_err());
        tree.node(2).unwrap().parent.set(Some(index.handle(0).unwrap()));
        assert!(matches!(index.children(1).unwrap().next(), Some(Err(Error::Limit))));
    }

    #[test]
    fn checkpoints_publish_only_open_ranges_without_closing_the_tree() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        for tag in ["body", "div"] {
            tree.append(Data::Element(Element { tag: tag.into(), attributes: Buf::new() })).unwrap();
        }
        tree.append(Data::Text("one".into())).unwrap();
        tree.checkpoint().unwrap();
        assert_eq!(tree.current(), 2);
        for i in 0..=2 { assert_eq!(tree.node(i).unwrap().end(), 4); }
        tree.close().unwrap();
        tree.append(Data::Text("two".into())).unwrap();
        tree.checkpoint().unwrap();
        assert_eq!(tree.current(), 1);
        assert_eq!(tree.node(0).unwrap().end(), 5);
        assert_eq!(tree.node(1).unwrap().end(), 5);
        assert_eq!(tree.node(2).unwrap().end(), 4);
        assert_eq!(tree.node(4).unwrap().parent(), Some(1));
    }

    #[test]
    fn closing_cannot_stall_on_a_missing_or_cyclic_parent() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        assert_eq!(tree.append(Data::Document), Err(Error::Limit));
        tree.append(Data::Element(Element { tag: "div".into(), attributes: Buf::new() })).unwrap();
        let child = tree.index.handle(1).unwrap();
        let node = child.borrow().unwrap();
        node.parent.set(Some(child));
        assert_eq!(tree.checkpoint(), Err(Error::Limit));
        assert_eq!(tree.close(), Err(Error::Limit));
        node.parent.set(None);
        assert_eq!(tree.checkpoint(), Err(Error::Limit));
        assert_eq!(tree.close(), Err(Error::Limit));
    }
}
