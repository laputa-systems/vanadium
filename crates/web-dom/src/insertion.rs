//! Staged parser insertion while the open path may have stale subtree ends.

use super::order::{Order, poll};
use super::{Buf, Data, MAX_NODES, MoveError, Node, Shared, Tree};
use js_engine::{Context, Lease, Value};

/// A parser insertion relative to a retained, open table.
#[derive(Clone, Copy, Debug)]
pub enum InsertionPoint<'a> {
    /// Create a sibling immediately before the table.
    BeforeTable,
    /// Add a last child to this element in the immediately preceding sibling's subtree.
    AppendTo(&'a Node),
}

impl Tree<'_> {
    /// Insert one closed node without entering it or leaving the current
    /// parser element. The retained table must be on this tree's open path.
    /// Obtain fresh preorder numbers and child iterators after success.
    ///
    /// # Errors
    /// Returns [MoveError] for invalid membership, a closed table, invalid
    /// parent or data, exhausted budgets or interruption. No tree changes
    /// or creation keys are committed on failure.
    pub fn insert_before_table(&mut self, table: &Node, point: InsertionPoint<'_>, data: Data)
        -> Result<Lease<Node>, MoveError> {
        self.insert_checked(table, point, data, poll)
    }

    fn insert_checked(&mut self, table: &Node, point: InsertionPoint<'_>, data: Data,
        mut check: impl FnMut(&Context) -> Result<(), MoveError>) -> Result<Lease<Node>, MoveError> {
        let cx = self.cx;
        check(cx)?;
        let index = &*self.index;
        let anchor = index.position(table).map_err(|_| MoveError::Foreign)?;
        if index.complete.get() || !matches!(&*table.data(), Data::Element(e) if e.tag == "table") {
            return Err(MoveError::NotFound);
        }
        if matches!(data, Data::Document | Data::Doctype) { return Err(MoveError::Hierarchy); }
        let count = self.count();
        let ordinal = index.created.get();
        if usize::from(ordinal) >= MAX_NODES || count > usize::from(ordinal) { return Err(MoveError::Limit); }
        let remaining = self.insertion_work.checked_sub(count + 1).ok_or(MoveError::Limit)?;

        // A checkpoint would mutate live ranges. Stage its effect instead.
        let mut open = Buf::new();
        let mut current = self.current;
        let mut found = false;
        loop {
            check(cx)?;
            open.push(current);
            found |= current == anchor;
            if current == 0 { break; }
            let node = self.node(current).map_err(|_| MoveError::Limit)?;
            current = node.checked_parent(current).map_err(|_| MoveError::Limit)?;
        }
        if !found { return Err(MoveError::NotFound); }
        let owner = table.checked_parent(anchor).map_err(|_| MoveError::Limit)?;
        if owner == 0 { return Err(MoveError::Hierarchy); }
        let (destination, at) = match point {
            InsertionPoint::BeforeTable => (owner, anchor),
            InsertionPoint::AppendTo(parent) => {
                let number = index.position(parent).map_err(|_| MoveError::Foreign)?;
                if !matches!(&*parent.data(), Data::Element(_)) { return Err(MoveError::Hierarchy); }
                if number <= owner || number >= anchor { return Err(MoveError::NotFound); }
                let mut root = number;
                loop {
                    check(cx)?;
                    let node = self.node(root).map_err(|_| MoveError::Limit)?;
                    let ancestor = node.checked_parent(root).map_err(|_| MoveError::Limit)?;
                    if ancestor == owner {
                        if node.end() != anchor { return Err(MoveError::NotFound); }
                        break;
                    }
                    if ancestor < owner { return Err(MoveError::NotFound); }
                    root = ancestor;
                }
                if parent.end() <= number || parent.end() > anchor { return Err(MoveError::Limit); }
                (number, parent.end())
            }
        };

        let heap = cx.heap();
        let parent = index.staged_handle(destination);
        let owner = parent.borrow().ok_or(MoveError::Limit)?;
        let handle = heap.try_alloc(Node::new(ordinal, at, Some(parent), heap.list_of(),
            Shared::new(data), at + 1, Value::undefined()))?;
        let inserted = handle.borrow().ok_or(MoveError::Limit)?;
        let children = heap.list_of();
        let mut order = Order::new(cx, index, count + 1)?;
        let mut path = open.as_slice().iter().rev().copied().peekable();
        for old in 0..count {
            check(cx)?;
            if old == at {
                order.push(cx, handle, 1)?;
                children.push(heap, handle)?;
            }
            let entry = index.staged_handle(old);
            let node = entry.borrow().ok_or(MoveError::Limit)?;
            let end = if path.next_if_eq(&old).is_some() { count } else { node.end() };
            if node.number.get() != old || end <= old || end > count { return Err(MoveError::Limit); }
            if old != 0 && node.checked_parent(old).map_err(|_| MoveError::Limit)? == destination {
                children.push(heap, entry)?;
            }
            let grows = old <= destination && destination < end;
            order.push(cx, entry, end - old + usize::from(grows))?;
        }
        let mut positions = Buf::new();
        for key in 0..usize::from(ordinal) {
            check(cx)?;
            let old = self.positions.as_slice().get(key).copied().unwrap_or(key);
            positions.push(old + usize::from(old >= at));
        }
        positions.push(at);
        check(cx)?;
        order.publish(cx, index)?;
        owner.children.set(children);
        index.created.set(ordinal + 1);
        self.current += 1;
        self.positions = positions;
        self.insertion_work = remaining;
        Ok(inserted)
    }
}

#[cfg(test)]
mod tests {
    use super::InsertionPoint::{AppendTo, BeforeTable};
    use super::*;
    use crate::Element;
    use js_engine::Stop;

    fn element(tag: &str) -> Data {
        Data::Element(Element { tag: tag.into(), attributes: Buf::new() })
    }

    fn fixture(cx: &Context) -> Tree<'_> {
        let mut tree = Tree::new(cx).unwrap();
        tree.append(element("body")).unwrap();
        tree.append(element("div")).unwrap();
        tree.close().unwrap();
        tree.append(element("table")).unwrap();
        tree.checkpoint().unwrap();
        tree
    }

    fn verify(tree: &Tree<'_>) {
        for number in 0..tree.count() {
            let node = tree.node(number).unwrap();
            assert_eq!(tree.parser_position(node.key()).unwrap(), number);
            let mut next = number + 1;
            for entry in tree.nodes().children(number).unwrap() {
                let (i, child) = entry.unwrap();
                assert_eq!(i, next);
                assert_eq!(child.parent(), Some(number));
                next = child.end();
            }
            assert_eq!(node.end(), next);
        }
    }

    #[test]
    fn closed_insertions_preserve_identity_while_open_ranges_are_stale() {
        let cx = Context::new(8 << 20, true).unwrap();
        let mut tree = fixture(&cx);
        let index = tree.index().borrow().unwrap();
        let table = tree.node(3).unwrap();
        let key = table.key();
        let wrapper = cx.object().unwrap();
        table.set_wrapper(wrapper);
        let mut old = index.children(1).unwrap();
        tree.append(element("tbody")).unwrap();
        let tbody = tree.node(4).unwrap();
        tree.append(Data::Comment("later".into())).unwrap();
        assert_eq!(table.end(), 4);
        let section = tree.insert_before_table(&table, BeforeTable, element("section")).unwrap();
        assert!(old.next().unwrap().is_err());
        let span = tree.insert_before_table(&table, AppendTo(&section), element("span")).unwrap();
        let last = tree.insert_before_table(&table, AppendTo(&section), element("br")).unwrap();
        let text = tree.insert_before_table(&table, AppendTo(&span), Data::Text("nested".into())).unwrap();
        cx.heap().collect();
        verify(&tree);
        assert_eq!(index.position(&section).unwrap(), 3);
        assert_eq!(text.parent(), Some(4));
        assert_eq!(index.position(&last).unwrap(), 6);
        assert_eq!(section.end(), 7);
        assert_eq!(index.position(&table).unwrap(), 7);
        assert_eq!(tree.current(), index.position(&tbody).unwrap());
        assert_eq!(table.key(), key);
        assert!(tree.node(7).unwrap().wrapper().same_bits(wrapper));
        assert_eq!(table.end(), tree.count());
    }

    #[test]
    fn invalid_anchors_and_destinations_leave_order_and_budget_untouched() {
        let cx = Context::new(8 << 20, true).unwrap();
        let mut tree = fixture(&cx);
        let other = fixture(&cx);
        let table = tree.node(3).unwrap();
        let foreign = other.node(3).unwrap();
        let body = tree.node(1).unwrap();
        let first = tree.node(2).unwrap();
        assert_eq!(table.key(), foreign.key());
        tree.insert_before_table(&table, BeforeTable, Data::Text("gap".into())).unwrap();
        let next = tree.next_key().unwrap();
        let revision = tree.nodes().revision.get();
        let insert = |tree: &mut Tree<'_>, anchor: &Node, point| {
            tree.insert_before_table(anchor, point, element("p")).map(|_| ())
        };
        assert!(matches!(insert(&mut tree, &foreign, BeforeTable), Err(MoveError::Foreign)));
        assert!(matches!(insert(&mut tree, &table, AppendTo(&foreign)), Err(MoveError::Foreign)));
        assert!(matches!(insert(&mut tree, &body, BeforeTable), Err(MoveError::NotFound)));
        for parent in [&first, &body, &table] {
            assert!(matches!(insert(&mut tree, &table, AppendTo(parent)), Err(MoveError::NotFound)));
        }
        for data in [Data::Document, Data::Doctype] {
            assert!(matches!(tree.insert_before_table(&table, BeforeTable, data), Err(MoveError::Hierarchy)));
        }
        tree.close().unwrap();
        assert!(matches!(insert(&mut tree, &table, BeforeTable), Err(MoveError::NotFound)));
        assert_eq!(tree.current(), 1);
        assert_eq!(tree.next_key().unwrap(), next);
        assert_eq!(tree.nodes().revision.get(), revision);
        verify(&tree);
    }

    #[test]
    fn cancellation_and_allocation_failure_do_not_publish_even_a_checkpoint() {
        const CAP: usize = 2 << 20;
        let cx = Context::new(CAP, false).unwrap();
        let mut tree = fixture(&cx);
        let table = tree.node(3).unwrap();
        for _ in 0..256 { tree.append(Data::Comment(String::new())).unwrap(); }
        let count = tree.count();
        let next = tree.next_key().unwrap();
        let index = tree.index().borrow().unwrap();
        let mut children = index.children(1).unwrap();
        let mut visits = 0;
        let result = tree.insert_checked(&table, BeforeTable, element("span"), |cx| {
            visits += 1;
            if visits == count { cx.termination_flag().request(); }
            poll(cx)
        });
        assert!(matches!(result, Err(MoveError::Stopped)));
        assert_eq!(cx.take_stop(), Some(Stop::Terminated));
        assert_eq!(tree.next_key().unwrap(), next);
        assert_eq!(tree.current(), 3);
        assert_eq!(table.end(), 4);
        cx.heap().collect();
        let hold = cx.heap().bytes(CAP - cx.heap().used() - 512).unwrap().borrow().unwrap();
        assert!(matches!(tree.insert_before_table(&table, BeforeTable, element("span")), Err(MoveError::Limit)));
        assert_eq!(cx.take_stop(), Some(Stop::Memory));
        assert_eq!(tree.count(), count);
        assert_eq!(tree.next_key().unwrap(), next);
        assert_eq!(tree.current(), 3);
        assert_eq!(table.end(), 4);
        assert_eq!(index.node(0).unwrap().end(), 4);
        assert_eq!(children.next_back().unwrap().unwrap().0, 3);
        tree.checkpoint().unwrap();
        verify(&tree);
        drop(hold);
    }

    #[test]
    fn deep_open_paths_and_budgets_are_checked_without_recursion() {
        let cx = Context::new(32 << 20, false).unwrap();
        let mut tree = fixture(&cx);
        let table = tree.node(3).unwrap();
        for _ in 4..MAX_NODES - 1 { tree.append(element("i")).unwrap(); }
        tree.insertion_work = MAX_NODES - 1;
        assert!(matches!(tree.insert_before_table(&table, BeforeTable, element("p")), Err(MoveError::Limit)));
        assert_eq!(tree.current(), MAX_NODES - 2);
        tree.insertion_work = 1 << 20;
        tree.insert_before_table(&table, BeforeTable, element("p")).unwrap();
        assert_eq!(tree.current(), MAX_NODES - 1);
        assert_eq!(tree.count(), MAX_NODES);
        assert!(matches!(tree.insert_before_table(&table, BeforeTable, element("p")), Err(MoveError::Limit)));
        verify(&tree);
    }
}
