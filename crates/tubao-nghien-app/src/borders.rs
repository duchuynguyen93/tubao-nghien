//! Cell borders. They lie on the gridlines, so two cells' shared edge is one line.

use gpui_kit::{Hsla, rgb};
use gridcraft_model::BorderStyle;
use tubao_nghien_core::cells::{Border, Side};
use tubao_nghien_core::geometry::Rect;

use crate::canvas::Canvas;

/// Most pieces one dashed edge is drawn with.
const MAX_DASHES: u32 = 4000;

pub(crate) fn colour([r, g, b]: [u8; 3]) -> Hsla {
    rgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)).into()
}

/// Thickness in pixels and the lengths drawn and skipped in turn; empty for a solid line.
fn shape(style: BorderStyle) -> (f32, &'static [f32]) {
    match style {
        BorderStyle::Medium => (2.0, &[]),
        BorderStyle::Thick => (3.0, &[]),
        BorderStyle::Hair => (0.5, &[1.0, 1.0]),
        BorderStyle::Dotted => (1.0, &[2.0, 2.0]),
        BorderStyle::Dashed => (1.0, &[4.0, 2.0]),
        BorderStyle::MediumDashed => (2.0, &[7.0, 3.0]),
        BorderStyle::DashDot => (1.0, &[7.0, 2.0, 2.0, 2.0]),
        BorderStyle::DashDotDot => (1.0, &[7.0, 2.0, 2.0, 2.0, 2.0, 2.0]),
        BorderStyle::MediumDashDot | BorderStyle::SlantDashDot => (2.0, &[7.0, 3.0, 3.0, 3.0]),
        BorderStyle::MediumDashDotDot => (2.0, &[7.0, 3.0, 3.0, 3.0, 3.0, 3.0]),
        _ => (1.0, &[]),
    }
}

/// A stretch of one gridline: `edge` is where the cell before the line ends, `from..to` the extent
/// along it.
#[derive(Clone, Copy)]
struct Stroke {
    horizontal: bool,
    edge: f32,
    from: f32,
    to: f32,
}

impl Stroke {
    fn rect(&self, start: f32, end: f32, across: f32, thickness: f32) -> Rect {
        if self.horizontal {
            Rect { left: start, right: end, top: across, bottom: across + thickness }
        } else {
            Rect { top: start, bottom: end, left: across, right: across + thickness }
        }
    }
}

/// Dashes, counted from the edge's own start so that scrolling doesn't make them crawl, and only
/// over what `seen` can show.
fn dashes(canvas: &mut Canvas<'_>, stroke: Stroke, pattern: &[f32], (across, thickness): (f32, f32), color: Hsla, seen: (f32, f32)) {
    let period: f32 = pattern.iter().sum();
    let (from, to) = (stroke.from.max(seen.0), stroke.to.min(seen.1));
    if period <= 0.0 || from >= to {
        return;
    }
    let mut at = stroke.from + ((from - stroke.from) / period).floor() * period;
    let mut drawn = 0;
    for (i, &length) in pattern.iter().enumerate().cycle() {
        if at >= to || drawn >= MAX_DASHES {
            break;
        }
        if i % 2 == 0 {
            canvas.fill(stroke.rect(at.max(from), (at + length).min(to), across, thickness), color);
            drawn += 1;
        }
        at += length;
    }
}

/// One side of `area`, painted where `pane` can show it.
pub(crate) fn border(canvas: &mut Canvas<'_>, side: Side, area: Rect, line: Border, pane: Rect) {
    let horizontal = matches!(side, Side::Top | Side::Bottom);
    let edge = canvas.snap(match side {
        Side::Left => area.left,
        Side::Right => area.right,
        Side::Top => area.top,
        Side::Bottom => area.bottom,
    });
    let (from, to) = if horizontal { (area.left, area.right) } else { (area.top, area.bottom) };
    let seen = if horizontal { (pane.left - 2.0, pane.right + 2.0) } else { (pane.top - 2.0, pane.bottom + 2.0) };
    let stroke = Stroke { horizontal, edge, from: canvas.hair(from), to: canvas.snap(to) };
    let color = colour(line.color);
    if line.style == BorderStyle::Double {
        for across in [stroke.edge - 2.0, stroke.edge] {
            canvas.fill(stroke.rect(stroke.from.max(seen.0), stroke.to.min(seen.1), across, 1.0), color);
        }
        return;
    }
    let (thickness, pattern) = shape(line.style);
    let across = stroke.edge - 1.0 - ((thickness - 1.0) / 2.0).floor().max(0.0);
    if pattern.is_empty() {
        canvas.fill(stroke.rect(stroke.from.max(seen.0), stroke.to.min(seen.1), across, thickness), color);
    } else {
        dashes(canvas, stroke, pattern, (across, thickness), color, seen);
    }
}
