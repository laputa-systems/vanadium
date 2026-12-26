//! A document owns a traced index of nodes in parser insertion order.
//! Node zero is the document. Closing an element freezes its subtree range.
//!
//! ```
//! let cx = js_engine::Context::new(8 << 20, false).map_err(|_| web_dom::Error::Limit)?;
//! let mut tree = web_dom::Tree::new(&cx)?;
//! tree.append(web_dom::Data::Comment("note".into()))?;
//! tree.close()?;
//! assert_eq!(tree.node(1)?.parent(), Some(0));
//! # Ok::<(), web_dom::Error>(())
//! ```

#[doc(inline)]
pub use js_engine::Buf;
use js_engine::{Context, Gc, Lease, Limit, List, Shared, cell};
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
}

cell! { struct Index { nodes: List<Gc<Node>> } }

/// The index stays leased even across collections triggered by a resource callback.
#[derive(Debug)]
pub struct Tree<'a> {
    cx: &'a Context,
    index: Lease<Index>,
    current: usize,
    depth: usize,
}

impl<'a> Tree<'a> {
    /// Create the document node in the agent's heap.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] if the index or root cannot be allocated.
    pub fn new(cx: &'a Context) -> Result<Self> {
        let heap = cx.heap();
        let index = heap.try_alloc(Index::new(heap.list_of()))?.borrow().ok_or(Error::Limit)?;
        let root = Node::new(0, None, heap.list_of(), Shared::new(Data::Document), 1);
        index.nodes.get().push(heap, heap.try_alloc(root)?)?;
        Ok(Self { cx, index, current: 0, depth: 0 })
    }

    /// Number of nodes, including the document.
    pub fn count(&self) -> usize { self.index.nodes.get().len() }

    /// Lease a node by its insertion number.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] for an out-of-bounds or unavailable node.
    pub fn node(&self, number: usize) -> Result<Lease<Node>> {
        self.index.nodes.get().get(number).and_then(Gc::borrow).ok_or(Error::Limit)
    }

    /// Parent of the next insertion.
    pub fn current(&self) -> usize { self.current }

    /// Append a child, entering it if it is an element.
    ///
    /// # Errors
    /// Discard the tree on allocation failure or if depth 64 or 4096 nodes are exceeded.
    pub fn append(&mut self, data: Data) -> Result<()> {
        let number = self.count();
        if number >= 4096 || self.depth >= 64 { return Err(Error::Limit); }
        let enter = matches!(data, Data::Element(_));
        let heap = self.cx.heap();
        let nodes = self.index.nodes.get();
        let parent = nodes.get(self.current).ok_or(Error::Limit)?;
        let node = heap.try_alloc(Node::new(number, Some(parent), heap.list_of(), Shared::new(data), number + 1))?;
        nodes.push(heap, node)?;
        self.node(self.current)?.children.get().push(heap, node)?;
        if enter {
            self.current = number;
            self.depth += 1;
        }
        Ok(())
    }

    /// Finish the current element, or the document when no elements remain open.
    ///
    /// # Errors
    /// Returns [`Error::Limit`] if the indexed node is unavailable.
    pub fn close(&mut self) -> Result<()> {
        let node = self.node(self.current)?;
        node.end.set(self.count());
        if let Some(parent) = node.parent() {
            self.current = parent;
            self.depth -= 1;
        }
        Ok(())
    }
}
