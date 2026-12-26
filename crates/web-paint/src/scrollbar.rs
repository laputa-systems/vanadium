//! Classic desktop scrollbar geometry at scale one. All positions within
//! a bar are distances along the track and across its 15px thickness.

use super::Offset;
use web_layout::{Extent, SCROLLBAR_WIDTH};

const TRACK: u8 = 252;
const INK: u8 = 139;
const RAIL: usize = SCROLLBAR_WIDTH as usize;
const BUTTON: usize = 18;
const INSET: usize = 3;
const DIAMETER: usize = RAIL - 2 * INSET;
const MIN_THUMB: usize = 17;

pub(super) struct Bars {
    vertical: Bar,
    horizontal: Bar,
}

impl Bars {
    pub(super) fn new(extent: Extent, offset: Offset, width: usize) -> Self {
        // At scale one the normalization of the horizontal device axis
        // occasionally shrinks a pixel by one floating point step.
        let narrow = width as f32 * (width as f32).recip() < 1.;
        Self {
            vertical: Bar::new(Axis::Vertical, extent.client_height, extent.content_height, offset.y, narrow),
            horizontal: Bar::new(Axis::Horizontal, extent.client_width, extent.content_width, offset.x, narrow),
        }
    }

    /// A narrow viewport clips the outside-anchored rail at the origin.
    /// The corner where both bars meet is plain track.
    pub(super) fn shade(&self, width: usize, height: usize, x: usize, y: usize) -> u8 {
        if y < self.vertical.length {
            self.vertical.shade(y, x + RAIL - width)
        } else if x < self.horizontal.length {
            self.horizontal.shade(x, y + RAIL - height)
        } else {
            TRACK
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Axis { Vertical, Horizontal }

struct Bar {
    axis: Axis,
    length: usize,
    button: usize,
    start: usize,
    thumb: usize,
    narrow: bool,
}

impl Bar {
    fn new(axis: Axis, client: u32, content: u32, offset: u32, narrow: bool) -> Self {
        let length = client as usize;
        let button = BUTTON.min(length / 2);
        let available = length - 2 * button;
        let range = content - client;
        if range == 0 {
            return Self { axis, length, button, narrow, start: 0, thumb: 0 };
        }
        let proportional = (available as f64 * f64::from(client) / f64::from(content)).round();
        let thumb = (proportional as usize).max(MIN_THUMB).min(available);
        let travel = (available - thumb) as u64 * u64::from(offset) / u64::from(range);
        Self { axis, length, button, narrow, start: button + travel as usize, thumb }
    }

    fn shade(&self, along: usize, across: usize) -> u8 {
        let reverse = self.length - 1 - along;
        if along < self.button { return self.arrow(along, across, false); }
        if reverse < self.button { return self.arrow(reverse, across, true); }
        if !(self.start..self.start + self.thumb).contains(&along)
            || !(INSET..INSET + DIAMETER).contains(&across) {
            return TRACK;
        }
        let along = along - self.start;
        let across = across - INSET;
        capsule(self.axis, self.thumb, along, across, self.narrow)
    }

    fn arrow(&self, row: usize, across: usize, end: bool) -> u8 {
        let horizontal = self.axis == Axis::Horizontal;
        // The arrow grows by two pixels per scanline. With fewer than
        // nine button pixels the icon itself shrinks to fit the button.
        let width = match self.button {
            0 => 0,
            1 if !horizontal => 3,
            2 if !horizontal && row == 0 => 6,
            3 => match (horizontal, row) {
                (false, 0) => 1,
                (false, 1) | (true, 0) => 5,
                _ => 0,
            },
            4 => 2 * (row + 1 + usize::from(horizontal)),
            5 => (2 * (row + usize::from(horizontal))).saturating_sub(1),
            6 if horizontal => 2 * (row + 1 + usize::from(end)),
            6 => 2 * row + 1,
            7..=15 => {
                let diameter = self.button.min(9) - usize::from(self.button >= 10 && self.button % 2 == 0);
                let first = (self.button - diameter.div_ceil(2)) / 2 - usize::from(horizontal);
                if row < first { 0 } else { 2 * (row - first) + 2 - diameter % 2 }
            }
            16..=BUTTON => {
                let first = self.button / 2 - 3 + usize::from(self.button == 17 || end) - usize::from(horizontal);
                if row < first { 0 } else { 2 * (row - first) + 1 }
            }
            _ => 0,
        };
        let maximum = match self.button {
            4 => 6,
            5 => 5,
            6 if horizontal && end => 8,
            6 if horizontal => 6,
            6 | 7 => 7,
            _ => DIAMETER,
        };
        if width > maximum { return TRACK; }
        let left = (RAIL - width) / 2;
        if (left..left + width).contains(&across) { INK } else { TRACK }
    }
}

// Precomposited antialiasing ramps measured on the opaque light rail.
// The two ends differ slightly at scale one, including the half-pixel
// cap centre. Stretch the solid interior only, never the rounded ends.
const CAP: [[u8; 9]; 9] = [
    [252,248,188,155,142,155,189,248,252],
    [227,156,139,139,139,139,139,157,230],
    [195,139,139,139,139,139,139,139,195],
    [156,139,139,139,139,139,139,139,164],
    [142,139,139,139,139,139,139,139,145],
    [156,139,139,139,139,139,139,139,164],
    [195,139,139,139,139,139,139,139,196],
    [249,161,139,139,139,139,139,160,249],
    [252,248,189,155,142,155,189,248,252],
];

fn capsule(axis: Axis, length: usize, along: usize, across: usize, narrow: bool) -> u8 {
    if length < DIAMETER { return compressed(axis, length, along, across); }
    let end = length - 1 - along;
    let coordinate = if along < 4 { along }
        else if end < 4 { 8 - end }
        else if length == DIAMETER || (axis == Axis::Vertical && along == 4) { 4 }
        else { return INK; };
    let (x, y) = match axis {
        Axis::Vertical => (across, coordinate),
        Axis::Horizontal => (coordinate, across),
    };
    if narrow {
        match (x, y) {
            (2, 0) => return 189,
            (0, 1) => return 230,
            (1, 1) => return 157,
            (0, 4) => return INK,
            (6, 8) => return 191,
            _ => {}
        }
    }
    CAP[y][x]
}

// A compressed thumb is a capsule of radius length/2 across the rail.
// Only its two rounded ends need subpixel coverage. At most eight
// scanlines use this path, independent of document or viewport length.
fn compressed(axis: Axis, length: usize, along: usize, across: usize) -> u8 {
    let edge = across.min(DIAMETER - 1 - across);
    if length == 1 {
        // An odd pixel left between the two buttons forms a hairline.
        if edge != 0 { return INK; }
        return match axis {
            Axis::Vertical => 153,
            Axis::Horizontal if across == 0 => 167,
            Axis::Horizontal => 145,
        };
    }
    if edge * 2 >= length { return INK; }
    const GRID: usize = 8;
    let radius = length * GRID;
    let mut inside = 0;
    for y in 0..GRID {
        let dy = (2 * (along * GRID + y) + 1).abs_diff(radius);
        for x in 0..GRID {
            let dx = radius.saturating_sub(2 * (edge * GRID + x) + 1);
            inside += usize::from(dx * dx + dy * dy <= radius * radius);
        }
    }
    let samples = GRID * GRID;
    TRACK - ((usize::from(TRACK - INK) * inside + samples / 2) / samples) as u8
}
