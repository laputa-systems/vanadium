use super::{Layout, LayoutBox};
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

struct Leaf {
    rect: LayoutBox,
    hit_parent: Option<u64>,
}

pub(super) struct Fragments {
    elements: Buf<LayoutBox>,
    leaves: Buf<Leaf>,
    carets: Buf<LayoutBox>,
    inline_ends: Buf<(u64, u64)>,
}

impl Fragments {
    pub fn new() -> Self {
        Self { elements: Buf::new(), leaves: Buf::new(), carets: Buf::new(), inline_ends: Buf::new() }
    }

    pub fn place(&self, x: f64, y: f64, output: &mut Layout) -> Result<()> {
        for &range in self.inline_ends.as_slice() {
            output.inline_ends.push(range);
        }
        for &rect in self.carets.as_slice() {
            output.carets.push(rect.translated(x, y)?);
        }
        for &Leaf { rect, hit_parent } in self.leaves.as_slice() {
            let rect = rect.translated(x, y)?;
            output.quads.push(rect);
            if let Some(node) = hit_parent {
                output.text_hits.push(LayoutBox { node, ..rect });
            }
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
    a.enclosing(b)
}

// The inspector attaches empty leaves to the preceding text at a soft
// wrap. A forced break starts a new line, even at the end of the block.
fn inspector_caret(rect: LayoutBox, text: &str, advances: &[Advance], start: usize) -> LayoutBox {
    let Some(previous) = advances[..start].last() else { return rect; };
    if text.as_bytes().get(previous.offset) != Some(&b'\n') {
        LayoutBox { x: previous.right, y: previous.top, ..rect }
    } else if start == advances.len() {
        LayoutBox { x: 0., y: previous.top + rect.height, height: 0., ..rect }
    } else {
        rect
    }
}

pub(super) fn collect(
    marks: &[Mark], text: &str, advances: &[Advance], height: f64, budget: &mut usize,
) -> Result<Fragments> {
    let mut fragments = Fragments::new();
    // Both sequences are monotone. Skip entire subtrees and lines so that
    // deeply nested spans do not visit every descendant glyph per ancestor.
    for (index, mark) in marks.iter().enumerate() {
        let node = mark.node as u64;
        let after = match mark.source {
            Source::Element { end } => {
                fragments.inline_ends.push((node, end as u64));
                marks.partition_point(|m| m.node < end)
            }
            Source::Text { .. } => index + 1,
        };
        // Hidden nodes and comments occupy DOM slots but have no marks.
        let childless = matches!(mark.source, Source::Element { end } if end == mark.node + 1);
        let start = advances.partition_point(|a| a.offset < mark.offset);
        let mut rest = &advances[start..];
        if let Some(next) = marks.get(after) {
            rest = &rest[..rest.partition_point(|a| a.offset < next.offset)];
        }
        if rest.is_empty() {
            let (x, y) = if let Some(next) = advances.get(start) {
                (next.x, next.top)
            } else if let Some(last) = advances.last() {
                (last.right, last.top)
            } else {
                (0., 0.)
            };
            let rect = LayoutBox { node, x, y, width: 0., height };
            let caret = inspector_caret(rect, text, advances, start);
            let contributes = match mark.source {
                Source::Element { .. } => {
                    *budget = budget.checked_sub(1).ok_or(Limit)?;
                    fragments.elements.push(rect);
                    fragments.carets.push(caret);
                    childless
                }
                Source::Text { .. } => {
                    // A ligature may consume this node's characters in the
                    // preceding run. Its caret survives without a glyph.
                    let end = marks.get(after).map_or(text.len(), |m| m.offset);
                    !text.get(mark.offset..end).ok_or(Limit)?.trim_ascii().is_empty()
                }
            };
            if contributes { fragments.leaves.push(Leaf { rect: caret, hit_parent: None }); }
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
                    if childless { fragments.leaves.push(Leaf { rect, hit_parent: None }); }
                }
                Source::Text { parent } => {
                    fragments.leaves.push(Leaf { rect, hit_parent: Some(parent as u64) });
                }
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
            let rect = rect.translated(x, y)?;
            output.fragments.push(rect);
            bounds = Some(bounds.map_or(rect, |prior| union(prior, rect)));
        }
        output.push_inline(bounds.ok_or(Limit)?);
        fragments = following;
    }
    Ok(())
}
