//! Painting one frame of the grid. All positions here are grid coordinates: pixels from the
//! canvas's top left corner.

use std::sync::Arc;

use gpui_kit::{App, Pixels, Point, TextAlign, Window, fill, point, px, rgb, rgba};
use gridcraft_core::region::Region;
use gridcraft_core::{RangeRef, col_to_letters};
use gridcraft_engine::Selection;
use gridcraft_model::Workbook;
use tubao_nghien_core::cells::PaneCells;
use tubao_nghien_core::geometry::{Line, Pane, Rect, Viewport};

use crate::canvas::{Canvas, near};
use crate::cell_paint::{self, Place};
use crate::grid::{BAR, Bar};
use crate::strings;
use crate::text::{self, Fonts};

const GRIDLINE: u32 = 0xd8d8dc;
const HEADER: u32 = 0xf3f3f5;
const HEADER_LINE: u32 = 0xc4c4ca;
const HEADER_PART: u32 = 0xd6e4f8;
const HEADER_WHOLE: u32 = 0x3b78d8;
const HEADER_TEXT: u32 = 0x45454d;
const FREEZE_LINE: u32 = 0x8a8a92;
const SELECTION: u32 = 0x1a73e8;
const SELECTION_TINT: u32 = 0x1a73e824;
const AGENT: u32 = 0x8b3fd9;
const AGENT_TAG: (f32, f32) = (16.0, 12.0);
const BAR_TRACK: u32 = 0xf0f0f2;
const BAR_THUMB: u32 = 0xb4b4bc;

/// What one frame shows.
pub(crate) struct Frame {
    pub view: Viewport,
    /// In the order of `view.panes()`.
    pub panes: Vec<PaneCells>,
    pub bars: (Bar, Bar),
    pub gridlines: bool,
    /// Where a column edge being dragged now is.
    pub guide: Option<f32>,
    pub selection: Selection,
    /// The agent's, when it is on the sheet shown.
    pub agent: Option<Selection>,
    pub wb: Arc<Workbook>,
    pub region: &'static Region,
}

fn gridlines(canvas: &mut Canvas<'_>, pane: &Pane) {
    for col in &pane.cols {
        let x = canvas.hair(col.end);
        canvas.fill(Rect { left: x, top: pane.rect.top, right: x + 1.0, bottom: pane.rect.bottom }, rgb(GRIDLINE));
    }
    for row in &pane.rows {
        let y = canvas.hair(row.end);
        canvas.fill(Rect { left: pane.rect.left, top: y, right: pane.rect.right, bottom: y + 1.0 }, rgb(GRIDLINE));
    }
}

fn paint_pane(canvas: &mut Canvas<'_>, frame: &Frame, index: usize, fonts: &mut Fonts, cx: &mut App) {
    let (Some(pane), Some(read)) = (frame.view.panes().get(index), frame.panes.get(index)) else { return };
    if frame.gridlines {
        canvas.clipped(pane.rect, |canvas| gridlines(canvas, pane));
    }
    let place = Place { view: &frame.view, pane, wb: &frame.wb, region: frame.region };
    cell_paint::cells(canvas, &place, &read.cells, fonts, cx);
    canvas.clipped(pane.rect, |canvas| {
        agent_selection(canvas, frame, index, fonts, cx);
        selection(canvas, frame, pane);
    });
}

/// Whether any of `r` is in `pane`.
fn shows(pane: &Pane, r: Rect) -> bool {
    r.right.min(pane.rect.right) > r.left.max(pane.rect.left) && r.bottom.min(pane.rect.bottom) > r.top.max(pane.rect.top)
}

/// Two pixels, centred on the gridlines around `r`.
fn outline(canvas: &mut Canvas<'_>, r: Rect, color: u32) {
    if r.right < r.left || r.bottom < r.top {
        return;
    }
    let (left, top, right, bottom) = (canvas.hair(r.left), canvas.hair(r.top), canvas.hair(r.right), canvas.hair(r.bottom));
    let color = rgb(color);
    canvas.fill(Rect { left: left - 0.5, top: top - 0.5, right: right + 1.5, bottom: top + 1.5 }, color);
    canvas.fill(Rect { left: left - 0.5, top: bottom - 0.5, right: right + 1.5, bottom: bottom + 1.5 }, color);
    canvas.fill(Rect { left: left - 0.5, top: top - 0.5, right: left + 1.5, bottom: bottom + 1.5 }, color);
    canvas.fill(Rect { left: right - 0.5, top: top - 0.5, right: right + 1.5, bottom: bottom + 1.5 }, color);
}

/// The agent's areas in pane `index`, each named once: in the first pane that shows it.
fn agent_selection(canvas: &mut Canvas<'_>, frame: &Frame, index: usize, fonts: &mut Fonts, cx: &mut App) {
    let view = &frame.view;
    let (Some(pane), Some(agent)) = (view.panes().get(index), &frame.agent) else { return };
    for range in &agent.ranges {
        let area = |pane: &Pane| near(pane, view.rect_of(*range, pane));
        let r = area(pane);
        outline(canvas, r, AGENT);
        if view.panes().iter().position(|p| shows(p, area(p))) == Some(index) {
            agent_tag(canvas, pane, r, fonts, cx);
        }
    }
}

/// Above the area's first corner, or inside it where the pane has no room above.
fn agent_tag(canvas: &mut Canvas<'_>, pane: &Pane, r: Rect, fonts: &mut Fonts, cx: &mut App) {
    let (width, height) = AGENT_TAG;
    let left = r.left.max(pane.rect.left);
    let above = r.top - height;
    let top = if above >= pane.rect.top { above } else { r.top.max(pane.rect.top) };
    canvas.fill(Rect { left, top, right: left + width, bottom: top + height }, rgb(AGENT));
    let font = fonts.font("", true, false);
    let line = text::line(strings::AGENT_TAG.into(), font, px(9.0), rgb(0xffffff).into(), canvas.window);
    let at = canvas.at(left + (width - f32::from(line.width())) / 2.0, top);
    line.paint(at, px(height), TextAlign::Left, None, canvas.window, cx).ok();
}

/// `area` tinted except where `hole` is.
fn tint_around(canvas: &mut Canvas<'_>, area: Rect, hole: Rect) {
    // Scrolled out of sight.
    if area.right <= area.left || area.bottom <= area.top {
        return;
    }
    let tint = rgba(SELECTION_TINT);
    let top = hole.top.clamp(area.top, area.bottom);
    let bottom = hole.bottom.clamp(top, area.bottom);
    let left = hole.left.clamp(area.left, area.right);
    let right = hole.right.clamp(left, area.right);
    canvas.fill(Rect { bottom: top, ..area }, tint);
    canvas.fill(Rect { top: bottom, ..area }, tint);
    canvas.fill(Rect { left: area.left, top, right: left, bottom }, tint);
    canvas.fill(Rect { left: right, top, right: area.right, bottom }, tint);
}

fn selection(canvas: &mut Canvas<'_>, frame: &Frame, pane: &Pane) {
    let view = &frame.view;
    let active = frame.selection.active;
    let hole = view.lines().merges.at(active).unwrap_or(RangeRef::cell(active));
    let hole = near(pane, view.rect_of(hole, pane));
    for range in &frame.selection.ranges {
        tint_around(canvas, near(pane, view.rect_of(*range, pane)), hole);
    }
    let Some(last) = frame.selection.ranges.last() else { return };
    outline(canvas, near(pane, view.rect_of(*last, pane)), SELECTION);
}

#[derive(Clone, Copy, PartialEq)]
enum Marked {
    No,
    Part,
    Whole,
}

/// How much of column (or row) `index` is selected.
fn marked(selection: &Selection, col: bool, index: u32) -> Marked {
    let mut out = Marked::No;
    for r in &selection.ranges {
        let (from, to, whole) = if col { (r.start.col, r.end.col, r.is_full_cols()) } else { (r.start.row, r.end.row, r.is_full_rows()) };
        if (from..=to).contains(&index) {
            if whole {
                return Marked::Whole;
            }
            out = Marked::Part;
        }
    }
    out
}

fn header_cell(canvas: &mut Canvas<'_>, r: Rect, label: String, state: Marked, zoom: f32, fonts: &mut Fonts, cx: &mut App) {
    let (ground, ink) = match state {
        Marked::No => (HEADER, HEADER_TEXT),
        Marked::Part => (HEADER_PART, 0x123a75),
        Marked::Whole => (HEADER_WHOLE, 0xffffff),
    };
    canvas.fill(r, rgb(ground));
    let x = canvas.hair(r.right);
    let y = canvas.hair(r.bottom);
    canvas.fill(Rect { left: x, top: r.top, right: x + 1.0, bottom: r.bottom }, rgb(HEADER_LINE));
    canvas.fill(Rect { left: r.left, top: y, right: r.right, bottom: y + 1.0 }, rgb(HEADER_LINE));
    let size = 11.5 * zoom.max(0.75);
    let font = fonts.font("", state != Marked::No, false);
    let line = text::line(label.into(), font, px(size), rgb(ink).into(), canvas.window);
    let height = (size * 1.25).round();
    let at = point(px((r.left + r.right) / 2.0) - line.width() / 2.0, px((r.top + r.bottom - height) / 2.0));
    let origin = canvas.origin + at;
    canvas.clipped(r, |canvas| {
        line.paint(origin, px(height), TextAlign::Left, None, canvas.window, cx).ok();
    });
}

/// The lines of one direction across all panes, each once, with where they may be painted.
fn header_lines(view: &Viewport, cols: bool) -> Vec<(Line, f32, f32)> {
    let Some(first) = view.panes().first() else { return Vec::new() };
    let mut out = Vec::new();
    for pane in view.panes() {
        let (same_band, lines, from, to) = if cols {
            (pane.frozen_rows == first.frozen_rows, &pane.cols, pane.rect.left, pane.rect.right)
        } else {
            (pane.frozen_cols == first.frozen_cols, &pane.rows, pane.rect.top, pane.rect.bottom)
        };
        if same_band {
            out.extend(lines.iter().map(|&l| (l, from, to)));
        }
    }
    out
}

fn headers(canvas: &mut Canvas<'_>, frame: &Frame, fonts: &mut Fonts, cx: &mut App) {
    let view = &frame.view;
    let (w, h) = (view.header_w as f32, view.header_h as f32);
    if w <= 0.0 && h <= 0.0 {
        return;
    }
    let (width, height) = (view.width as f32, view.height as f32);
    let zoom = view.zoom as f32;
    canvas.fill(Rect { left: 0.0, top: 0.0, right: width, bottom: h }, rgb(HEADER));
    canvas.fill(Rect { left: 0.0, top: 0.0, right: w, bottom: height }, rgb(HEADER));
    for (line, from, to) in header_lines(view, true) {
        let state = marked(&frame.selection, true, line.index);
        canvas.clipped(Rect { left: from, top: 0.0, right: to, bottom: h }, |canvas| {
            let r = Rect { left: line.start, top: 0.0, right: line.end, bottom: h };
            header_cell(canvas, r, col_to_letters(line.index), state, zoom, fonts, cx);
        });
    }
    for (line, from, to) in header_lines(view, false) {
        let state = marked(&frame.selection, false, line.index);
        canvas.clipped(Rect { left: 0.0, top: from, right: w, bottom: to }, |canvas| {
            let r = Rect { left: 0.0, top: line.start, right: w, bottom: line.end };
            header_cell(canvas, r, (u64::from(line.index) + 1).to_string(), state, zoom, fonts, cx);
        });
    }
    let corner = Rect { left: 0.0, top: 0.0, right: w, bottom: h };
    header_cell(canvas, corner, String::new(), Marked::No, zoom, fonts, cx);
}

fn freeze_lines(canvas: &mut Canvas<'_>, view: &Viewport) {
    let (width, height) = (view.width as f32, view.height as f32);
    if let Some(pane) = view.panes().iter().find(|p| p.frozen_cols) {
        let x = canvas.hair(pane.rect.right);
        canvas.fill(Rect { left: x, top: 0.0, right: x + 1.0, bottom: height }, rgb(FREEZE_LINE));
    }
    if let Some(pane) = view.panes().iter().find(|p| p.frozen_rows) {
        let y = canvas.hair(pane.rect.bottom);
        canvas.fill(Rect { left: 0.0, top: y, right: width, bottom: y + 1.0 }, rgb(FREEZE_LINE));
    }
}

fn scrollbar(canvas: &mut Canvas<'_>, bar: &Bar) {
    canvas.fill(bar.track, rgb(BAR_TRACK));
    let bounds = canvas.bounds(bar.thumb);
    canvas.window.paint_quad(fill(bounds, rgb(BAR_THUMB)).corner_radii(px(4.0)));
}

pub(crate) fn paint(frame: &Frame, origin: Point<Pixels>, fonts: &mut Fonts, window: &mut Window, cx: &mut App) {
    let canvas = &mut Canvas { origin, window };
    let view = &frame.view;
    let (width, height) = (view.width as f32, view.height as f32);
    canvas.fill(Rect { left: 0.0, top: 0.0, right: width, bottom: height }, rgb(0xffffff));
    for index in 0..frame.panes.len() {
        paint_pane(canvas, frame, index, fonts, cx);
    }
    headers(canvas, frame, fonts, cx);
    freeze_lines(canvas, view);
    if let Some(x) = frame.guide {
        canvas.fill(Rect { left: x, top: 0.0, right: x + 1.0, bottom: height }, rgb(SELECTION));
    }
    canvas.fill(Rect { left: width, top: height, right: width + BAR, bottom: height + BAR }, rgb(BAR_TRACK));
    scrollbar(canvas, &frame.bars.0);
    scrollbar(canvas, &frame.bars.1);
}
