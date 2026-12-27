//! Shared preorder publication and DOM pre-insertion for connected nodes.

use super::{Buf, Data, Index, MAX_NODES, Node};
use js_engine::{Context, Gc, Limit, List};
use std::fmt;

/// Why a move or parser insertion could not proceed.
#[derive(Debug)]
pub enum MoveError {
    /// This parent, child or ancestry would violate the document hierarchy.
    Hierarchy,
    /// The reference is not a child of the destination or the parser
    /// insertion point does not belong to the open table.
    NotFound,
    /// The parent or child does not belong to this live index.
    Foreign,
    /// The document is still being parsed.
    Incomplete,
    /// A node is unavailable or a resource budget was exhausted.
    Limit,
    /// Execution stopped before publication. Poll the same context again
    /// to propagate its pending stop reason.
    Stopped,
}

impl fmt::Display for MoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hierarchy => f.write_str("invalid document hierarchy"),
            Self::NotFound => f.write_str("reference is not a child of the parent"),
            Self::Foreign => f.write_str("node outside this document"),
            Self::Incomplete => f.write_str("document still being parsed"),
            Self::Limit => f.write_str("document move limit"),
            Self::Stopped => f.write_str("document edit interrupted"),
        }
    }
}

impl std::error::Error for MoveError {}

impl From<Limit> for MoveError {
    fn from(_: Limit) -> Self { Self::Limit }
}

pub(super) fn poll(cx: &Context) -> Result<(), MoveError> {
    cx.poll().map_err(|_| MoveError::Stopped)
}

// Preorder and subtree sizes are validated before publishing any new links.
pub(super) struct Order {
    nodes: List<Gc<Node>>,
    ends: Buf<usize>,
    count: usize,
    revision: u64,
}

impl Order {
    pub(super) fn new(cx: &Context, index: &Index, count: usize) -> Result<Self, MoveError> {
        if count > MAX_NODES { return Err(MoveError::Limit); }
        let revision = index.revision.get().checked_add(1).ok_or(MoveError::Limit)?;
        Ok(Self { nodes: cx.heap().list_of(), ends: Buf::new(), count, revision })
    }

    pub(super) fn push(&mut self, cx: &Context, handle: Gc<Node>, size: usize) -> Result<(), MoveError> {
        let start = self.ends.as_slice().len();
        assert!(size > 0 && start < self.count && size <= self.count - start,
            "each staged subtree must fit within the planned preorder");
        self.nodes.push(cx.heap(), handle)?;
        self.ends.push(start + size);
        Ok(())
    }

    pub(super) fn publish(self, cx: &Context, index: &Index) -> Result<(), MoveError> {
        assert_eq!(self.ends.as_slice().len(), self.count, "staging must visit every planned node once");
        poll(cx)?;
        // No allocation, callback or fallible operation after this point.
        for (number, &last) in self.ends.as_slice().iter().enumerate() {
            let node = self.nodes.get(number).and_then(Gc::borrow)
                .expect("the staged preorder traces every validated node");
            node.number.set(number);
            node.end.set(last);
        }
        index.nodes.set(self.nodes);
        index.revision.set(self.revision);
        Ok(())
    }
}

struct Plan {
    source: usize,
    destination: usize,
    start: usize,
    end: usize,
    at: usize,
}

impl Index {
    // Only use for positions already checked against this same list. The
    // handle occupies a traced slot, while borrowing it remains fallible.
    pub(super) fn staged_handle(&self, number: usize) -> Gc<Node> {
        self.handle(number).expect("a validated preorder slot remains present until publication")
    }

    /// Check DOM pre-insertion rules without moving nodes or invalidating iterators.
    /// Hosts may check their own restrictions next. [`Index::move_before`]
    /// always validates again against the then-current document.
    ///
    /// # Errors
    /// Returns the same membership, document, hierarchy and stop errors as a move.
    pub fn validate_move(&self, cx: &Context, parent: &Node, child: &Node, before: Option<&Node>)
        -> Result<(), MoveError> {
        self.plan(cx, parent, child, before).map(|_| ())
    }

    /// Move a connected subtree before a child of the destination, or append it.
    ///
    /// Pass the owning context and retained nodes from this document. The
    /// caller handles HTML-specific effects, such as stylesheet invalidation.
    /// A move preserves creation keys, wrappers and the node budget. Obtain
    /// fresh preorder numbers and child iterators after a successful move.
    /// Reinserting the [pressed node](Index::begin_press) or any ancestor
    /// cancels a pending click even when its index stays the same.
    ///
    /// # Errors
    /// Returns [`MoveError`] for an unfinished document, invalid membership
    /// or hierarchy, a resource limit or an execution stop. The original
    /// tree is unchanged on every error.
    pub fn move_before(&self, cx: &Context, parent: &Node, child: &Node, before: Option<&Node>)
        -> Result<(), MoveError> {
        let plan = self.plan(cx, parent, child, before)?;
        let removes_target = self.pressed.get().is_some_and(|handle| {
            let target = handle.borrow().expect("the index traces the pressed target");
            (child.number.get()..child.end()).contains(&target.number.get())
        });
        if let Some(plan) = plan { self.apply_move(cx, parent, child, plan)?; }
        // DOM insertion removes the child even when its position does not change.
        if removes_target { self.pressed.set(None); }
        self.record_move(parent, child);
        Ok(())
    }

    fn plan(&self, cx: &Context, parent: &Node, child: &Node, before: Option<&Node>)
        -> Result<Option<Plan>, MoveError> {
        poll(cx)?;
        if !self.complete.get() { return Err(MoveError::Incomplete); }
        let count = self.count();
        if count > MAX_NODES { return Err(MoveError::Limit); }
        let destination = self.position(parent).map_err(|_| MoveError::Foreign)?;
        let start = self.position(child).map_err(|_| MoveError::Foreign)?;
        let end = child.end();
        if start >= end || end > count { return Err(MoveError::Limit); }
        if !matches!(&*parent.data(), Data::Document | Data::Element(_)) || (start..end).contains(&destination) {
            return Err(MoveError::Hierarchy);
        }
        let at = match before {
            Some(node) => {
                let reference = self.position(node).map_err(|_| MoveError::NotFound)?;
                if node.parent() != Some(destination) { return Err(MoveError::NotFound); }
                reference
            }
            None => parent.end(),
        };
        self.check_hierarchy(cx, destination, child, at)?;
        let source = child.parent().ok_or(MoveError::Limit)?;
        if source == destination && (at == start || at == end) { return Ok(None); }
        if source >= start || at > count || (start < at && at < end) { return Err(MoveError::Limit); }
        Ok(Some(Plan { source, destination, start, end, at }))
    }

    fn apply_move(&self, cx: &Context, parent: &Node, child: &Node, plan: Plan) -> Result<(), MoveError> {
        let Plan { source, destination, start, end, at } = plan;
        let count = self.count();
        let old_parent = self.staged_handle(source).borrow().ok_or(MoveError::Limit)?;
        let parent_handle = self.staged_handle(destination);

        // Removing a subtree leaves the other nodes in their original relative
        // order. Insert the interval at the corresponding gap in that sequence.
        let span = end - start;
        let offset = if at >= end { at - span } else { at };
        let rest = (0..start).chain(end..count);
        let order = rest.clone().take(offset).chain(start..end).chain(rest.skip(offset));
        let heap = cx.heap();
        let mut staged = Order::new(cx, self, count)?;
        let outgoing = heap.list_of();
        let incoming = if source == destination { outgoing } else { heap.list_of() };
        for old in order {
            poll(cx)?;
            let handle = self.staged_handle(old);
            let node = handle.borrow().ok_or(MoveError::Limit)?;
            let last = node.end();
            if node.number.get() != old || last <= old || last > count { return Err(MoveError::Limit); }
            let owner = if old == start { destination } else { node.checked_parent(old).map_err(|_| MoveError::Limit)? };
            if old != 0 {
                if owner == destination { incoming.push(heap, handle)?; }
                else if owner == source { outgoing.push(heap, handle)?; }
            }
            // Only ancestors of the old and new parent change subtree size.
            let mut size = last - old;
            if old < start && start < last { size = size.checked_sub(span).ok_or(MoveError::Limit)?; }
            if old <= destination && destination < last { size += span; }
            staged.push(cx, handle, size)?;
        }
        staged.publish(cx, self)?;
        child.parent.set(Some(parent_handle));
        old_parent.children.set(outgoing);
        parent.children.set(incoming);
        Ok(())
    }

    fn check_hierarchy(&self, cx: &Context, destination: usize, child: &Node, at: usize) -> Result<(), MoveError> {
        let data = child.data();
        if matches!(&*data, Data::Document) { return Err(MoveError::Hierarchy); }
        if destination != 0 {
            if matches!(&*data, Data::Doctype) { return Err(MoveError::Hierarchy); }
            return Ok(());
        }
        match &*data {
            Data::Text(_) => return Err(MoveError::Hierarchy),
            Data::Comment(_) => return Ok(()),
            _ => {}
        }
        // DOM pre-insertion validates the document before removing the node.
        for entry in self.children(0).map_err(|_| MoveError::Limit)? {
            poll(cx)?;
            let (number, sibling) = entry.map_err(|_| MoveError::Limit)?;
            let invalid = match (&*data, &*sibling.data()) {
                (Data::Element(_), Data::Element(_)) | (Data::Doctype, Data::Doctype) => true,
                (Data::Element(_), Data::Doctype) => number >= at,
                (Data::Doctype, Data::Element(_)) => number < at,
                _ => false,
            };
            if invalid { return Err(MoveError::Hierarchy); }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Element, Tree};
    use js_engine::Stop;

    fn element(tag: &str) -> Data {
        Data::Element(Element { tag: tag.into(), attributes: Buf::new() })
    }

    fn fixture(cx: &Context) -> Tree<'_> {
        let mut tree = Tree::new(cx).unwrap();
        tree.append(element("main")).unwrap();
        tree.append(element("a")).unwrap();
        tree.append(element("i")).unwrap();
        tree.append(Data::Text("text".into())).unwrap();
        tree.close().unwrap();
        tree.close().unwrap();
        tree.append(element("b")).unwrap();
        tree.append(Data::Comment("test".into())).unwrap();
        tree.close().unwrap();
        tree.append(element("c")).unwrap();
        tree.close().unwrap();
        tree.close().unwrap();
        tree.close().unwrap();
        tree
    }

    fn verify(index: &Index, keys: &[u32]) {
        assert_eq!(index.count(), keys.len());
        for (number, &key) in keys.iter().enumerate() {
            let node = index.node(number).unwrap();
            assert_eq!(node.key().get(), key);
            assert_eq!(index.position(&node).unwrap(), number);
            let mut next = number + 1;
            for entry in index.children(number).unwrap() {
                let (position, child) = entry.unwrap();
                assert_eq!(position, next);
                assert_eq!(child.parent(), Some(number));
                next = child.end();
            }
            assert_eq!(node.end(), next);
        }
        assert_eq!(index.node(0).unwrap().end(), keys.len());
    }

    const ORIGINAL: &[u32] = &[1, 2, 3, 4, 5, 6, 7, 8];

    #[test]
    fn move_error_can_cross_a_host_thread_boundary() {
        fn assert_error<T: std::error::Error + Send + Sync + 'static>() {}
        assert_error::<MoveError>();
    }

    #[test]
    fn validation_checks_hierarchy_and_reference_without_publishing_a_move() {
        let cx = Context::new(8 << 20, true).unwrap();
        let tree = fixture(&cx);
        let index = tree.nodes();
        let main = tree.node(1).unwrap();
        let a = tree.node(2).unwrap();
        let i = tree.node(3).unwrap();
        let c = tree.node(7).unwrap();
        let mut children = index.children(1).unwrap();
        index.validate_move(&cx, &main, &c, Some(&a)).unwrap();
        assert_eq!(children.next().unwrap().unwrap().0, 2);
        verify(index, ORIGINAL);
        assert!(matches!(index.validate_move(&cx, &i, &a, None), Err(MoveError::Hierarchy)));
        assert!(matches!(index.move_before(&cx, &i, &a, None), Err(MoveError::Hierarchy)));
        assert!(matches!(index.validate_move(&cx, &main, &c, Some(&i)), Err(MoveError::NotFound)));
        assert!(matches!(index.move_before(&cx, &main, &c, Some(&i)), Err(MoveError::NotFound)));
        index.move_before(&cx, &c, &a, None).unwrap();
        // A previously valid reference is no longer a child of main.
        assert!(matches!(index.move_before(&cx, &main, &c, Some(&a)), Err(MoveError::NotFound)));
        verify(index, &[1, 2, 6, 7, 8, 3, 4, 5]);
    }

    #[test]
    fn retained_nodes_follow_moves_and_child_lists_in_both_directions() {
        let cx = Context::new(8 << 20, true).unwrap();
        let tree = fixture(&cx);
        let index = tree.nodes();
        let main = tree.node(1).unwrap();
        let a = tree.node(2).unwrap();
        let b = tree.node(5).unwrap();
        let comment = tree.node(6).unwrap();
        let c = tree.node(7).unwrap();
        let wrapper = cx.object().unwrap();
        a.set_wrapper(wrapper);
        let mut stale = index.children(1).unwrap();

        index.move_before(&cx, &b, &a, Some(&comment)).unwrap();
        cx.heap().collect();
        assert!(stale.next().unwrap().is_err());
        verify(index, &[1, 2, 6, 3, 4, 5, 7, 8]);
        assert_eq!(a.parent(), Some(2));
        assert!(index.node(3).unwrap().wrapper().same_bits(wrapper));
        index.move_before(&cx, &main, &b, None).unwrap();
        verify(index, &[1, 2, 8, 6, 3, 4, 5, 7]);
        index.move_before(&cx, &main, &a, Some(&c)).unwrap();
        verify(index, &[1, 2, 3, 4, 5, 8, 6, 7]);
        index.move_before(&cx, &a, &c, None).unwrap();
        assert_eq!(c.parent(), Some(2));
        assert_eq!(a.end(), 6);
        index.move_before(&cx, &main, &c, None).unwrap();
        verify(index, ORIGINAL);
        let mut current = index.children(1).unwrap();
        index.move_before(&cx, &main, &a, Some(&a)).unwrap();
        index.move_before(&cx, &main, &a, Some(&b)).unwrap();
        index.move_before(&cx, &main, &c, None).unwrap();
        assert_eq!(current.next().unwrap().unwrap().0, 2);
        verify(index, ORIGINAL);
    }

    #[test]
    fn invalid_membership_cycles_and_parser_checkpoints_never_commit() {
        let cx = Context::new(8 << 20, false).unwrap();
        let tree = fixture(&cx);
        let index = tree.nodes();
        let main = tree.node(1).unwrap();
        let a = tree.node(2).unwrap();
        let i = tree.node(3).unwrap();
        let text = tree.node(4).unwrap();
        let mut other = Tree::new(&cx).unwrap();
        other.append(element("main")).unwrap();
        other.append(Data::Comment("foreign".into())).unwrap();
        other.close().unwrap();
        other.checkpoint().unwrap();
        let foreign = other.node(2).unwrap();
        let parent = other.node(1).unwrap();
        assert!(matches!(other.nodes().move_before(&cx, &parent, &foreign, None), Err(MoveError::Incomplete)));
        assert!(matches!(index.move_before(&cx, &main, &foreign, None), Err(MoveError::Foreign)));
        assert!(matches!(index.move_before(&cx, &parent, &a, None), Err(MoveError::Foreign)));
        for reference in [&foreign, &i] {
            assert!(matches!(index.move_before(&cx, &main, &a, Some(reference)), Err(MoveError::NotFound)));
        }
        for target in [&a, &i, &text] {
            assert!(matches!(index.move_before(&cx, target, &a, None), Err(MoveError::Hierarchy)));
        }
        verify(index, ORIGINAL);
    }

    #[test]
    fn document_constraints_apply_before_self_reference_adjustment() {
        let cx = Context::new(8 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        tree.append(Data::Doctype).unwrap();
        tree.append(element("html")).unwrap();
        tree.append(Data::Text("x".into())).unwrap();
        tree.append(Data::Comment("y".into())).unwrap();
        tree.close().unwrap();
        tree.close().unwrap();
        let index = tree.nodes();
        let document = tree.node(0).unwrap();
        let doctype = tree.node(1).unwrap();
        let html = tree.node(2).unwrap();
        let text = tree.node(3).unwrap();
        let comment = tree.node(4).unwrap();
        for node in [&doctype, &html, &text] {
            for reference in [None, Some(&*doctype), Some(&*html)] {
                assert!(matches!(index.move_before(&cx, &document, node, reference), Err(MoveError::Hierarchy)));
            }
        }
        assert!(matches!(index.move_before(&cx, &html, &doctype, None), Err(MoveError::Hierarchy)));
        verify(index, &[1, 2, 3, 4, 5]);
        index.move_before(&cx, &document, &comment, Some(&doctype)).unwrap();
        verify(index, &[1, 5, 2, 3, 4]);
    }

    #[test]
    fn maximum_depth_and_creation_budget_allow_reordering_without_recursion() {
        let cx = Context::new(32 << 20, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        tree.append(element("main")).unwrap();
        tree.append(Data::Comment("leaf".into())).unwrap();
        for _ in 3..MAX_NODES { tree.append(element("i")).unwrap(); }
        while tree.current() != 0 { tree.close().unwrap(); }
        tree.close().unwrap();
        let index = tree.nodes();
        let main = tree.node(1).unwrap();
        let leaf = tree.node(2).unwrap();
        let outer = tree.node(3).unwrap();
        let inner = tree.node(MAX_NODES - 1).unwrap();
        index.move_before(&cx, &inner, &leaf, None).unwrap();
        assert_eq!(index.position(&leaf).unwrap(), MAX_NODES - 1);
        assert_eq!(inner.end(), MAX_NODES);
        assert!(matches!(index.move_before(&cx, &inner, &outer, None), Err(MoveError::Hierarchy)));
        index.move_before(&cx, &main, &leaf, Some(&outer)).unwrap();
        assert_eq!(index.position(&leaf).unwrap(), 2);
        assert_eq!(index.position(&inner).unwrap(), MAX_NODES - 1);
        assert!(index.allocate_ordinal().is_err());
    }

    #[test]
    fn interruption_and_staging_exhaustion_leave_the_live_tree_unchanged() {
        const CAP: usize = 2 << 20;
        let cx = Context::new(CAP, false).unwrap();
        let mut tree = Tree::new(&cx).unwrap();
        tree.append(element("main")).unwrap();
        for _ in 0..256 { tree.append(Data::Comment(String::new())).unwrap(); }
        tree.close().unwrap();
        tree.close().unwrap();
        let index = tree.nodes();
        let main = tree.node(1).unwrap();
        let first = tree.node(2).unwrap();
        let mut current = index.children(1).unwrap();
        index.begin_press(2).unwrap();
        cx.termination_flag().request();
        assert!(matches!(index.validate_move(&cx, &main, &first, None), Err(MoveError::Stopped)));
        assert!(matches!(index.move_before(&cx, &main, &first, None), Err(MoveError::Stopped)));
        assert!(cx.poll().is_err());
        assert_eq!(cx.take_stop(), Some(Stop::Terminated));
        cx.heap().collect();
        let hold = cx.heap().bytes(CAP - cx.heap().used() - 512).unwrap().borrow().unwrap();
        assert!(matches!(index.move_before(&cx, &main, &first, None), Err(MoveError::Limit)));
        assert_eq!(cx.take_stop(), Some(Stop::Memory));
        assert_eq!(current.next().unwrap().unwrap().0, 2);
        assert_eq!(index.position(&first).unwrap(), 2);
        assert_eq!(main.end(), 258);
        assert_eq!(first.parent(), Some(1));
        assert_eq!(index.take_press(), Some(2));
        index.begin_press(2).unwrap();
        index.move_before(&cx, &main, &first, Some(&first)).unwrap();
        assert_eq!(cx.take_stop(), None);
        assert_eq!(index.take_press(), None);
        drop(hold);
    }
}
