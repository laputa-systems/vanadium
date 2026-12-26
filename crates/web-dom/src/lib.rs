//! A document owns a traced index of nodes in parser insertion order.
//! Node zero is the document. Closing an element freezes its subtree range.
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

#[doc(inline)]
pub use js_engine::Buf;
use js_engine::{Context, Gc, Lease, Limit, List, Shared, Value, cell};
use std::fmt;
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

/// Total node budget including the document, implied elements and text.
pub const MAX_NODES: usize = 8192;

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
        f.debug_struct("Node").field("number", &self.number.get()).field("end", &self.end()).finish()
    }
}

impl Node {
    /// Immutable payload without managed references.
    pub fn data(&self) -> impl Deref<Target = Data> + use<> { self.data.get().get() }

    /// The parent node number, absent on the document.
    pub fn parent(&self) -> Option<usize> {
        self.parent.get()?.borrow().map(|node| node.number.get())
    }

    /// First node beyond the subtree, after parsing finishes.
    pub fn end(&self) -> usize { self.end.get() }

    /// The default world's script object, or undefined until first requested.
    pub fn wrapper(&self) -> Value { self.wrapper.get() }

    /// Cache the default world's script object as a traced edge.
    pub fn set_wrapper(&self, wrapper: Value) { self.wrapper.set(wrapper); }
}

cell! { pub struct Index { nodes: List<Gc<Node>> } }

impl fmt::Debug for Index {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Index").field("count", &self.count()).finish()
    }
}

impl Index {
    /// Number of nodes including the document.
    pub fn count(&self) -> usize { self.nodes.get().len() }

    /// Look up a node without exposing the mutable backing list.
    ///
    /// # Errors
    /// Returns a limit for a missing entry.
    pub fn handle(&self, number: usize) -> Result<Gc<Node>> {
        self.nodes.get().get(number).ok_or(Error::Limit)
    }
}

/// The index stays leased even across collections triggered by a resource callback.
#[derive(Debug)]
pub struct Tree<'a> {
    cx: &'a Context,
    handle: Gc<Index>,
    index: Lease<Index>,
    current: usize,
}

impl<'a> Tree<'a> {
    /// Create the document node in the agent's heap.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] if the index or root cannot be allocated.
    pub fn new(cx: &'a Context) -> Result<Self> {
        let heap = cx.heap();
        let handle = heap.try_alloc(Index::new(heap.list_of()))?;
        let index = handle.borrow().ok_or(Error::Limit)?;
        let root = Node::new(0, None, heap.list_of(), Shared::new(Data::Document), 1, Value::undefined());
        index.nodes.get().push(heap, heap.try_alloc(root)?)?;
        Ok(Self { cx, handle, index, current: 0 })
    }

    /// Share the read-only node index with script bindings.
    /// The caller must trace this handle if it outlives the tree.
    pub fn index(&self) -> Gc<Index> { self.handle }

    /// Number of nodes, including the document.
    pub fn count(&self) -> usize { self.index.count() }

    /// Lease a node by its insertion number.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for an out-of-bounds or unavailable node.
    pub fn node(&self, number: usize) -> Result<Lease<Node>> {
        self.index.handle(number)?.borrow().ok_or(Error::Limit)
    }

    /// Parent of the next insertion.
    pub fn current(&self) -> usize { self.current }

    /// Append a child, entering it if it is an element.
    ///
    /// # Errors
    /// Discard the tree on allocation failure, a second document node or
    /// exceeding the node budget. Open ancestors use their existing parent
    /// links, so nesting is bounded by the same budget.
    pub fn append(&mut self, data: Data) -> Result<()> {
        let number = self.count();
        if number >= MAX_NODES || matches!(data, Data::Document) { return Err(Error::Limit); }
        let enter = matches!(data, Data::Element(_));
        let heap = self.cx.heap();
        let nodes = self.index.nodes.get();
        let parent = self.index.handle(self.current)?;
        let node = heap.try_alloc(Node::new(
            number, Some(parent), heap.list_of(), Shared::new(data), number + 1, Value::undefined(),
        ))?;
        nodes.push(heap, node)?;
        self.node(self.current)?.children.get().push(heap, node)?;
        if enter { self.current = number; }
        Ok(())
    }

    /// Finish the current element, or the document when no elements remain open.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for an unavailable node or invalid parent.
    pub fn close(&mut self) -> Result<()> {
        let node = self.node(self.current)?;
        self.current = match node.parent() {
            Some(parent) if parent < self.current => parent,
            None if self.current == 0 => 0,
            _ => return Err(Error::Limit),
        };
        node.end.set(self.count());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn closing_cannot_stall_on_a_missing_or_cyclic_parent() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        assert_eq!(tree.append(Data::Document), Err(Error::Limit));
        tree.append(Data::Element(Element { tag: "div".into(), attributes: Buf::new() })).unwrap();
        let child = tree.index.handle(1).unwrap();
        let node = child.borrow().unwrap();
        node.parent.set(Some(child));
        assert_eq!(tree.close(), Err(Error::Limit));
        node.parent.set(None);
        assert_eq!(tree.close(), Err(Error::Limit));
    }
}
