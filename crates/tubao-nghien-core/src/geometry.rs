//! Where rows and columns are on screen.
//!
//! Positions are screen pixels from the grid's top left corner, headers included. A scroll of
//! `(x, y)` is how far, in those pixels, the unfrozen area has moved past the frozen lines:
//! `(0, 0)` shows the first unfrozen line right after the freeze.

use std::sync::{Arc, Weak};

use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use gridcraft_model::{LineIndex, Sheet};

use crate::merges::MergeIndex;

/// Height of the column headers at 100%.
const COL_HEADER_H: f64 = 21.0;
/// How close to a column's right edge the pointer grabs it.
const EDGE_SLOP: f64 = 4.0;

/// Width or height of `line`; zero when hidden.
pub fn line_size(index: &LineIndex, line: u32) -> f64 {
    index.start(line.saturating_add(1)) - index.start(line)
}

/// The last shown line at or before `line`.
pub fn prev_visible(index: &LineIndex, line: u32) -> Option<u32> {
    if line_size(index, line) > 0.0 {
        return Some(line);
    }
    // Hidden lines all start where the last shown line before them ends.
    let start = index.start(line);
    if start <= 0.0 {
        return None;
    }
    let found = index.at(start - 1e-6);
    (found < line && line_size(index, found) > 0.0).then_some(found)
}

/// `line` when shown, else the closest shown line after it, else before it.
pub fn visible_near(index: &LineIndex, line: u32) -> u32 {
    index.next_visible(line).or_else(|| prev_visible(index, line)).unwrap_or(line)
}

/// What depends on the sheet alone. Building it walks every stored row, so keep it while
/// [`SheetLines::is_current`].
pub struct SheetLines {
    /// Weak, but still enough to force `Arc::make_mut` to move an edited sheet.
    sheet: Weak<Sheet>,
    pub rows: LineIndex,
    pub cols: LineIndex,
    pub used: Option<RangeRef>,
    pub merges: MergeIndex,
}

impl SheetLines {
    pub fn of(sheet: &Arc<Sheet>) -> SheetLines {
        SheetLines {
            sheet: Arc::downgrade(sheet),
            rows: LineIndex::new(&sheet.rows, sheet.default_row_height, MAX_ROWS),
            cols: LineIndex::new(&sheet.cols, sheet.default_col_width, MAX_COLS),
            used: sheet.used_range(),
            merges: MergeIndex::new(&sheet.merges),
        }
    }

    pub fn is_current(&self, sheet: &Arc<Sheet>) -> bool {
        std::ptr::eq(self.sheet.as_ptr(), Arc::as_ptr(sheet))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn width(&self) -> f32 {
        self.right - self.left
    }
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
}

/// A shown row or column and where it starts and ends on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub index: u32,
    pub start: f32,
    pub end: f32,
}

/// One of up to four areas split by the freeze. `rect` is what to clip to: the first and last
/// lines may stick out of it.
#[derive(Clone, Debug)]
pub struct Pane {
    pub rect: Rect,
    pub rows: Vec<Line>,
    pub cols: Vec<Line>,
    pub frozen_rows: bool,
    pub frozen_cols: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Cell(CellRef),
    RowHeader(u32),
    ColHeader(u32),
    Corner,
}

/// One direction of the grid: all the row (or column) arithmetic.
#[derive(Clone, Copy)]
struct Axis<'a> {
    index: &'a LineIndex,
    max: u32,
    frozen: u32,
    header: f64,
    length: f64,
    zoom: f64,
    scroll: f64,
}

impl Axis<'_> {
    fn frozen_size(&self) -> f64 {
        self.index.start(self.frozen) * self.zoom
    }

    /// Where the frozen lines end, never past the window.
    fn split(&self) -> f64 {
        self.header + self.frozen_size().min((self.length - self.header).max(0.0))
    }

    /// Room left for the unfrozen lines.
    fn view(&self) -> f64 {
        (self.length - self.header - self.frozen_size()).max(0.0)
    }

    fn position(&self, line: u32, frozen: bool) -> f64 {
        let scroll = if frozen { 0.0 } else { self.scroll };
        self.header + self.index.start(line) * self.zoom - scroll
    }

    fn line(&self, index: u32, frozen: bool) -> Line {
        let start = self.position(index, frozen) as f32;
        let end = self.position(index.saturating_add(1), frozen) as f32;
        Line { index, start, end }
    }

    fn frozen_lines(&self) -> Vec<Line> {
        let Some(last) = self.frozen.checked_sub(1) else { return Vec::new() };
        let split = self.split();
        self.index.visible(0, last).take_while(|&l| self.position(l, true) < split).map(|l| self.line(l, true)).collect()
    }

    fn scrolled_lines(&self) -> Vec<Line> {
        let origin = self.index.start(self.frozen) + self.scroll / self.zoom;
        let first = self.index.at(origin).max(self.frozen);
        let split = self.split();
        self.index
            .visible(first, self.max - 1)
            .take_while(|&l| self.position(l, false) < self.length)
            .filter(|&l| self.position(l.saturating_add(1), false) > split + 0.01)
            .map(|l| self.line(l, false))
            .collect()
    }

    /// The shown line under screen position `pos`.
    fn line_at(&self, pos: f64) -> u32 {
        let scroll = if pos < self.split() { 0.0 } else { self.scroll };
        let found = self.index.at((pos - self.header + scroll) / self.zoom).min(self.max - 1);
        visible_near(self.index, found)
    }

    fn hard_end(&self) -> f64 {
        ((self.index.start(self.max) - self.index.start(self.frozen)) * self.zoom - self.view()).max(0.0)
    }

    /// The scroll that shows `line` while moving as little as possible from `self.scroll`.
    fn reveal(&self, line: u32) -> f64 {
        if line < self.frozen {
            return self.scroll;
        }
        let top = (self.index.start(line) - self.index.start(self.frozen)) * self.zoom;
        let size = line_size(self.index, line) * self.zoom;
        let view = self.view();
        let target = if top < self.scroll || size >= view {
            top
        } else if top + size > self.scroll + view {
            top + size - view
        } else {
            self.scroll
        };
        target.clamp(0.0, self.hard_end().max(0.0))
    }

    fn scroll_to(&self, line: u32) -> f64 {
        ((self.index.start(line) - self.index.start(self.frozen)) * self.zoom).clamp(0.0, self.hard_end())
    }

    fn max_scroll(&self, used_end: Option<u32>, far: Option<u32>) -> f64 {
        let used = used_end.map_or(0.0, |l| (self.index.start(l.saturating_add(1)) - self.index.start(self.frozen)) * self.zoom);
        let far = far.map_or(0.0, |l| self.reveal(l));
        used.max(far).max(self.scroll).min(self.hard_end()).max(0.0)
    }
}

pub struct Viewport {
    pub zoom: f64,
    pub width: f64,
    pub height: f64,
    /// Zero when headings are off.
    pub header_w: f64,
    pub header_h: f64,
    /// Frozen rows and columns.
    pub freeze: (u32, u32),
    pub scroll: (f64, f64),
    headings: bool,
    lines: Arc<SheetLines>,
    panes: Vec<Pane>,
}

fn zoom_of(sheet: &Sheet) -> f64 {
    (f64::from(sheet.zoom) / 100.0).clamp(0.1, 4.0)
}

impl Viewport {
    pub fn new(sheet: &Sheet, lines: Arc<SheetLines>, width: f64, height: f64, scroll: (f64, f64)) -> Viewport {
        let zoom = zoom_of(sheet);
        let (rows, cols) = sheet.freeze.unwrap_or((0, 0));
        let mut view = Viewport {
            zoom,
            width: width.max(0.0),
            height: height.max(0.0),
            header_w: 0.0,
            header_h: if sheet.show_headings { (COL_HEADER_H * zoom.max(0.75)).round() } else { 0.0 },
            freeze: (rows.min(MAX_ROWS - 1), cols.min(MAX_COLS - 1)),
            scroll: (0.0, 0.0),
            headings: sheet.show_headings,
            lines,
            panes: Vec::new(),
        };
        view.scroll.1 = scroll.1.max(0.0).min(view.row_axis().hard_end());
        view.header_w = view.header_width(view.scroll.1);
        view.scroll.0 = scroll.0.max(0.0).min(view.col_axis().hard_end());
        view.panes = view.build_panes();
        view
    }

    pub fn lines(&self) -> &Arc<SheetLines> {
        &self.lines
    }

    pub fn panes(&self) -> &[Pane] {
        &self.panes
    }

    fn row_axis(&self) -> Axis<'_> {
        Axis {
            index: &self.lines.rows,
            max: MAX_ROWS,
            frozen: self.freeze.0,
            header: self.header_h,
            length: self.height,
            zoom: self.zoom,
            scroll: self.scroll.1,
        }
    }

    fn col_axis(&self) -> Axis<'_> {
        Axis {
            index: &self.lines.cols,
            max: MAX_COLS,
            frozen: self.freeze.1,
            header: self.header_w,
            length: self.width,
            zoom: self.zoom,
            scroll: self.scroll.0,
        }
    }

    /// Wide enough for the digits of the last row in sight.
    fn header_width(&self, scroll_y: f64) -> f64 {
        if !self.headings {
            return 0.0;
        }
        let rows = Axis { scroll: scroll_y, ..self.row_axis() };
        let bottom = if rows.view() > 0.0 {
            rows.index.start(rows.frozen) + (scroll_y + rows.view()) / self.zoom
        } else {
            (self.height - self.header_h).max(0.0) / self.zoom
        };
        let digits = (rows.index.at(bottom) + 1).ilog10() + 1;
        ((f64::from(digits.max(2)) * 7.0 + 14.0) * self.zoom.max(0.75)).round()
    }

    fn build_panes(&self) -> Vec<Pane> {
        let (rows, cols) = (self.row_axis(), self.col_axis());
        let segments = |axis: Axis<'_>| {
            let split = axis.split();
            let mut out = Vec::with_capacity(2);
            if axis.frozen > 0 {
                out.push((true, axis.header, split));
            }
            out.push((false, split, axis.length));
            out.retain(|&(_, from, to)| to > from);
            out.into_iter()
                .map(|(frozen, from, to)| (frozen, from as f32, to as f32, if frozen { axis.frozen_lines() } else { axis.scrolled_lines() }))
                .collect::<Vec<_>>()
        };
        let across = segments(cols);
        let mut panes = Vec::with_capacity(4);
        for (frozen_rows, top, bottom, row_lines) in segments(rows) {
            for (frozen_cols, left, right, col_lines) in &across {
                let rect = Rect { left: *left, top, right: *right, bottom };
                panes.push(Pane { rect, rows: row_lines.clone(), cols: col_lines.clone(), frozen_rows, frozen_cols: *frozen_cols });
            }
        }
        panes
    }

    /// Screen rectangle of `range` in the coordinates of `pane`, not clipped to it.
    pub fn rect_of(&self, range: RangeRef, pane: &Pane) -> Rect {
        let (rows, cols) = (self.row_axis(), self.col_axis());
        Rect {
            left: cols.position(range.start.col, pane.frozen_cols) as f32,
            top: rows.position(range.start.row, pane.frozen_rows) as f32,
            right: cols.position(range.end.col.saturating_add(1), pane.frozen_cols) as f32,
            bottom: rows.position(range.end.row.saturating_add(1), pane.frozen_rows) as f32,
        }
    }

    /// Width of a column on screen.
    pub fn col_width(&self, col: u32) -> f64 {
        line_size(&self.lines.cols, col) * self.zoom
    }

    pub fn cell_at(&self, x: f64, y: f64) -> Hit {
        match (x < self.header_w, y < self.header_h) {
            (true, true) => Hit::Corner,
            (false, true) => Hit::ColHeader(self.col_axis().line_at(x)),
            (true, false) => Hit::RowHeader(self.row_axis().line_at(y)),
            (false, false) => Hit::Cell(self.nearest_cell(x, y)),
        }
    }

    /// The cell at a point, or the closest one in sight when the point is outside the cells.
    pub fn nearest_cell(&self, x: f64, y: f64) -> CellRef {
        let x = x.min(self.width - 0.5).max(self.header_w);
        let y = y.min(self.height - 0.5).max(self.header_h);
        CellRef::new(self.row_axis().line_at(y), self.col_axis().line_at(x))
    }

    /// The column whose right edge is under the pointer, in the column headers.
    pub fn col_edge_at(&self, x: f64, y: f64) -> Option<u32> {
        if y < 0.0 || y >= self.header_h {
            return None;
        }
        let mut best: Option<(f64, u32)> = None;
        for pane in &self.panes {
            for col in &pane.cols {
                let end = f64::from(col.end);
                let inside = end > f64::from(pane.rect.left) && end <= f64::from(pane.rect.right) + EDGE_SLOP;
                let distance = (x - end).abs();
                if inside && distance <= EDGE_SLOP && best.is_none_or(|(d, _)| distance < d) {
                    best = Some((distance, col.index));
                }
            }
        }
        best.map(|(_, col)| col)
    }

    /// The furthest the wheel or a scrollbar may go: past the used range by one screen, or as far
    /// as this viewport or `far` (the selection's moving end) already is.
    pub fn max_scroll(&self, far: Option<CellRef>) -> (f64, f64) {
        let used = self.lines.used.map(|u| u.end);
        (self.col_axis().max_scroll(used.map(|c| c.col), far.map(|c| c.col)), self.row_axis().max_scroll(used.map(|c| c.row), far.map(|c| c.row)))
    }

    pub fn clamp_scroll(&self, target: (f64, f64), far: Option<CellRef>) -> (f64, f64) {
        let max = self.max_scroll(far);
        (target.0.max(0.0).min(max.0), target.1.max(0.0).min(max.1))
    }

    /// The smallest scroll from here that shows `cell`.
    pub fn reveal(&self, cell: CellRef) -> (f64, f64) {
        let y = self.row_axis().reveal(cell.row);
        // Scrolling down can widen the row headers, which narrows the columns' room.
        let x = Axis { header: self.header_width(y), ..self.col_axis() }.reveal(cell.col);
        (x, y)
    }

    /// The scroll that puts `cell` first in the unfrozen area.
    pub fn scroll_to(&self, cell: CellRef) -> (f64, f64) {
        (self.col_axis().scroll_to(cell.col), self.row_axis().scroll_to(cell.row))
    }
}
