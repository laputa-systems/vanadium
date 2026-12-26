use super::{Layout, LayoutBox, bounded};
use web_dom::Error::Limit;
use web_dom::{Buf, Result};

pub(super) struct Mark {
    pub node: usize,
    pub source: Source,
    pub offset: usize,
}

pub(super) enum Source {
    Element { end: usize },
    Text { parent: usize },
}

pub(super) struct Fragments {
    elements: Buf<LayoutBox>,
    text: Buf<LayoutBox>,
}

impl Fragments {
    pub fn new() -> Self {
        Self { elements: Buf::new(), text: Buf::new() }
    }

    pub fn place(&self, x: f64, y: f64, output: &mut Layout) -> Result<()> {
        for &rect in self.text.as_slice() {
            output.text_hits.push(LayoutBox { x: bounded(x + rect.x)?, y: bounded(y + rect.y)?, ..rect });
        }
        place_elements(self.elements.as_slice(), x, y, output)
    }
}

pub(super) struct Advance {
    offset: usize,
    top: f64,
    x: f64,
    right: f64,
}

pub(super) fn rounded(x: f64) -> f64 { (x * 64.).ceil() / 64. }

impl Advance {
    pub fn new(offset: usize, top: f64, x: f64, right: f64) -> Self {
        Self { offset, top, x: rounded(x), right: rounded(right) }
    }
}

fn union(a: LayoutBox, b: LayoutBox) -> LayoutBox {
    if a.width == 0. || a.height == 0. { return b; }
    if b.width == 0. || b.height == 0. { return a; }
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    LayoutBox {
        node: a.node, x, y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

pub(super) fn collect(
    marks: &[Mark], advances: &[Advance], height: f64, budget: &mut usize,
) -> Result<Fragments> {
    let mut fragments = Fragments::new();
    // Both sequences are monotone. Skip entire subtrees and lines so that
    // deeply nested spans do not visit every descendant glyph per ancestor.
    for (index, mark) in marks.iter().enumerate() {
        let (node, after) = match mark.source {
            Source::Element { end } => (mark.node as u64, marks.partition_point(|m| m.node < end)),
            Source::Text { parent } => (parent as u64, index + 1),
        };
        let start = advances.partition_point(|a| a.offset < mark.offset);
        let mut rest = &advances[start..];
        if let Some(next) = marks.get(after) {
            rest = &rest[..rest.partition_point(|a| a.offset < next.offset)];
        }
        if rest.is_empty() && matches!(mark.source, Source::Element { .. }) {
            let (x, y) = if let Some(next) = advances.get(start) {
                (next.x, next.top)
            } else if let Some(last) = advances.last() {
                (last.right, last.top)
            } else {
                (0., 0.)
            };
            *budget = budget.checked_sub(1).ok_or(Limit)?;
            fragments.elements.push(LayoutBox { node, x, y, width: 0., height });
        }
        while let Some(first) = rest.first() {
            let count = rest.partition_point(|a| a.top == first.top);
            let (line, following) = rest.split_at(count);
            let width = line.last().ok_or(Limit)?.right - first.x;
            let rect = LayoutBox { node, x: first.x, y: first.top, width, height };
            match mark.source {
                Source::Element { .. } => {
                    *budget = budget.checked_sub(1).ok_or(Limit)?;
                    fragments.elements.push(rect);
                }
                Source::Text { .. } => fragments.text.push(rect),
            }
            rest = following;
        }
    }
    Ok(fragments)
}

fn place_elements(mut fragments: &[LayoutBox], x: f64, y: f64, output: &mut Layout) -> Result<()> {
    while let Some(first) = fragments.first() {
        let count = fragments.partition_point(|f| f.node == first.node);
        let (rects, following) = fragments.split_at(count);
        let mut bounds = None;
        for &rect in rects {
            let rect = LayoutBox { x: bounded(x + rect.x)?, y: bounded(y + rect.y)?, ..rect };
            output.fragments.push(rect);
            bounds = Some(bounds.map_or(rect, |prior| union(prior, rect)));
        }
        output.push_inline(bounds.ok_or(Limit)?);
        fragments = following;
    }
    Ok(())
}
