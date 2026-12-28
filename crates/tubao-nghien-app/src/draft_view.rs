//! Drawing the draft, in its cell and in the formula bar, and finding the byte under the pointer.
//! Only what is in sight is shaped: a cell can hold 32,767 characters.

use std::ops::Range;

use gpui_kit::{App, Bounds, ContentMask, Font, Pixels, Point, ShapedLine, TextAlign, Window, black, fill, point, px, rgb, rgba, size};
use gridcraft_core::{CellRef, RangeRef};
use tubao_nghien_core::Draft;
use tubao_nghien_core::geometry::Rect;

use crate::text;
use crate::window::NghienWindow;

const BORDER: u32 = 0x1a73e8;
const CHOSEN: u32 = 0x1a73e840;
const BAR_SIZE: f32 = 13.0;
/// The narrowest character, as a share of the font size: no more than this many could be seen.
const NARROWEST: f32 = 0.2;

/// How far a long text is scrolled inside its box.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Shift {
    chars: usize,
    lines: usize,
}

/// The drawn part of one line: `start..end` in bytes of the whole text.
struct Row {
    start: usize,
    end: usize,
    shaped: ShapedLine,
}

struct Type {
    font: Font,
    size: f32,
    line_height: f32,
}

impl Type {
    fn new(font: Font, size: f32) -> Type {
        Type { font, size, line_height: (size * 1.25).round() }
    }

    /// Tabs and returns have no glyph; a space takes as many bytes.
    fn shape(&self, text: &str, window: &Window) -> ShapedLine {
        text::line(text.replace(['\n', '\t', '\r'], " ").into(), self.font.clone(), px(self.size), black(), window)
    }
}

/// The byte where the `n`th character of `line` starts, or its end.
fn after_chars(line: &str, n: usize) -> usize {
    line.char_indices().nth(n).map_or(line.len(), |(i, _)| i)
}

/// Scrolls sideways so that the caret, `head` bytes into `line`, is within `width`.
fn follow(shift: &mut usize, line: &str, head: usize, width: f32, kind: &Type, window: &Window) {
    let cap = (width / (kind.size * NARROWEST)) as usize + 8;
    let column = line.get(..head).map_or(0, |s| s.chars().count());
    let fits = |from: usize| f32::from(kind.shape(line.get(from..head).unwrap_or_default(), window).width()) - width;
    if column <= cap && fits(0) <= 0.0 {
        *shift = 0;
        return;
    }
    *shift = (*shift).clamp(column.saturating_sub(cap), column);
    for _ in 0..8 {
        let from = after_chars(line, *shift);
        let seen = line.get(from..head).unwrap_or_default();
        let shaped = kind.shape(seen, window);
        let over = f32::from(shaped.width()) - width;
        if over <= 0.0 {
            break;
        }
        // Jump a quarter of the box further than needed, so that not every key scrolls.
        let cut = shaped.closest_index_for_x(px(over + width / 4.0));
        let skipped = seen.get(..cut).map_or(1, |s| s.chars().count()).max(1);
        *shift = (*shift + skipped).min(column);
    }
}

/// The lines in sight of `text`, scrolled to show the caret.
fn arrange(text: &str, caret: usize, (width, height): (f32, f32), kind: &Type, shift: &mut Shift, window: &Window) -> Vec<Row> {
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let line = |i: usize| {
        let start = starts.get(i).copied().unwrap_or(text.len());
        let end = starts.get(i + 1).map_or(text.len(), |&next| next - 1);
        (start, text.get(start..end).unwrap_or_default())
    };
    let at = starts.partition_point(|&s| s <= caret).saturating_sub(1);
    let fit = ((height / kind.line_height) as usize).max(1);
    shift.lines = shift.lines.min(at).min(starts.len().saturating_sub(fit)).max((at + 1).saturating_sub(fit));
    let (start, current) = line(at);
    follow(&mut shift.chars, current, caret.saturating_sub(start), width, kind, window);
    let cap = (width / (kind.size * NARROWEST)) as usize + 8;
    (shift.lines..starts.len().min(shift.lines + fit))
        .map(|i| {
            let (start, whole) = line(i);
            let from = after_chars(whole, shift.chars);
            let rest = whole.get(from..).unwrap_or_default();
            let seen = rest.get(..after_chars(rest, cap)).unwrap_or_default();
            Row { start: start + from, end: start + from + seen.len(), shaped: kind.shape(seen, window) }
        })
        .collect()
}

/// A draft laid out in window coordinates.
pub(crate) struct TextBox {
    pub area: Bounds<Pixels>,
    pub clip: Bounds<Pixels>,
    /// Top left of the first line.
    at: Point<Pixels>,
    line_height: Pixels,
    rows: Vec<Row>,
}

impl TextBox {
    pub fn contains(&self, p: Point<Pixels>) -> bool {
        self.area.contains(&p) && self.clip.contains(&p)
    }

    fn row_of(&self, byte: usize) -> Option<(usize, &Row)> {
        self.rows.iter().enumerate().rev().find(|(_, r)| r.start <= byte).or_else(|| self.rows.first().map(|r| (0, r)))
    }

    fn x_of(&self, row: &Row, byte: usize) -> Pixels {
        self.at.x + row.shaped.x_for_index(byte.clamp(row.start, row.end) - row.start)
    }

    pub fn caret(&self, byte: usize) -> Bounds<Pixels> {
        let (i, x) = self.row_of(byte).map_or((0, self.at.x), |(i, r)| (i, self.x_of(r, byte)));
        Bounds::new(point(x, self.at.y + self.line_height * i as f32), size(px(1.0), self.line_height))
    }

    pub fn byte_at(&self, p: Point<Pixels>) -> usize {
        let down = (f32::from(p.y - self.at.y) / f32::from(self.line_height)).max(0.0) as usize;
        let Some(row) = self.rows.get(down).or_else(|| self.rows.last()) else { return 0 };
        row.start + row.shaped.closest_index_for_x((p.x - self.at.x).max(px(0.0)))
    }

    fn marks(&self, range: &Range<usize>, window: &mut Window, color: gpui_kit::Rgba, underline: bool) {
        for (i, row) in self.rows.iter().enumerate() {
            let (from, to) = (range.start.max(row.start), range.end.min(row.end));
            if from >= to {
                continue;
            }
            let top = self.at.y + self.line_height * i as f32;
            let (top, height) = if underline { (top + self.line_height - px(1.0), px(1.0)) } else { (top, self.line_height) };
            let left = self.x_of(row, from);
            window.paint_quad(fill(Bounds::new(point(left, top), size(self.x_of(row, to) - left, height)), color));
        }
    }

    /// The text with its selection and composition; the caret only where it is being typed.
    pub fn paint(&self, draft: &Draft, active: bool, window: &mut Window, cx: &mut App) {
        let mask = ContentMask { bounds: self.clip.intersect(&self.area) };
        window.with_content_mask(Some(mask), |window| {
            self.marks(&draft.selection(), window, rgba(CHOSEN), false);
            for (i, row) in self.rows.iter().enumerate() {
                let at = point(self.at.x, self.at.y + self.line_height * i as f32);
                row.shaped.paint(at, self.line_height, TextAlign::Left, None, window, cx).ok();
            }
            if let Some(marked) = draft.marked() {
                self.marks(&marked, window, rgb(0x000000), true);
            }
            if active {
                window.paint_quad(fill(self.caret(draft.caret()), black()));
            }
        });
    }

    /// The white box and blue frame of a cell being typed into.
    fn frame(&self, window: &mut Window) {
        let a = self.area;
        let edge = px(2.0);
        window.with_content_mask(Some(ContentMask { bounds: self.clip }), |window| {
            window.paint_quad(fill(a, rgb(0xffffff)));
            let sides = [
                Bounds::new(a.origin, size(a.size.width, edge)),
                Bounds::new(point(a.left(), a.bottom() - edge), size(a.size.width, edge)),
                Bounds::new(a.origin, size(edge, a.size.height)),
                Bounds::new(point(a.right() - edge, a.top()), size(edge, a.size.height)),
            ];
            for side in sides {
                window.paint_quad(fill(side, rgb(BORDER)));
            }
        });
    }
}

/// Where the draft's cell is on the grid, and how far its box may grow.
struct Place {
    cell: Rect,
    /// Left and top of what may be painted on, right and bottom of the grid.
    bounds: Rect,
    zoom: f32,
}

impl NghienWindow {
    /// The formula bar, in window coordinates.
    pub fn bar_bounds(&self) -> Bounds<Pixels> {
        self.bar
    }

    /// The draft's cell or merged area, when some of it is in sight.
    fn place_of(&mut self, at: CellRef) -> Option<Place> {
        let view = self.viewport();
        let area = view.lines().merges.at(at).unwrap_or(RangeRef::cell(at));
        let frozen = (at.row < view.freeze.0, at.col < view.freeze.1);
        let pane = view.panes().iter().find(|p| (p.frozen_rows, p.frozen_cols) == frozen)?;
        let cell = view.rect_of(area, pane);
        let shown = cell.right > pane.rect.left && cell.left < pane.rect.right && cell.bottom > pane.rect.top && cell.top < pane.rect.bottom;
        let bounds = Rect { left: pane.rect.left - 1.0, top: pane.rect.top - 1.0, right: view.width as f32, bottom: view.height as f32 };
        shown.then_some(Place { cell, bounds, zoom: view.zoom as f32 })
    }

    /// The cell editor: the cell, grown right and down to fit the text, never past the grid.
    pub(crate) fn cell_box(&mut self, window: &Window) -> Option<TextBox> {
        let cell = self.draft.as_ref()?.cell();
        let Place { cell: r, bounds, zoom } = self.place_of(cell)?;
        let sheet = self.book.sheet();
        let style = self.book.workbook().styles.get(sheet.style_id(cell));
        let size_px = (style.font.size * 96.0 / 72.0 * zoom).max(1.0);
        let kind = Type::new(self.fonts.font(&style.font.name, style.font.bold, style.font.italic), size_px);
        let pad = (3.0 * zoom).max(2.0);
        let room = (bounds.right - r.left - 2.0 * pad, bounds.bottom - r.top - 2.0);
        if room.0 <= 0.0 || room.1 <= 0.0 {
            return None;
        }
        let draft = self.draft.as_ref()?;
        let rows = arrange(draft.text(), draft.caret(), room, &kind, &mut self.shifts.0, window);
        let widest = rows.iter().map(|row| f32::from(row.shaped.width())).fold(0.0, f32::max);
        let tall = rows.len() as f32 * kind.line_height;
        // A scrolled text has filled all the room there is.
        let wanted = if self.shifts.0.chars > 0 { f32::MAX } else { widest + 2.0 * pad + 2.0 };
        let width = wanted.max(r.width()).min(bounds.right - r.left);
        let height = (tall + 2.0).max(r.height()).min(bounds.bottom - r.top);
        let origin = self.grid.origin;
        let corner = |x: f32, y: f32| origin + point(px(x), px(y));
        Some(TextBox {
            area: Bounds::from_corners(corner(r.left - 1.0, r.top - 1.0), corner(r.left + width, r.top + height)),
            clip: Bounds::from_corners(corner(bounds.left, bounds.top), corner(bounds.right, bounds.bottom)),
            // Bottom aligned, where the cell's own text usually is.
            at: corner(r.left + pad, (r.top + height - tall - 1.0).max(r.top + 1.0)),
            line_height: px(kind.line_height),
            rows,
        })
    }

    /// The draft on one line in the formula bar.
    pub(crate) fn bar_box(&mut self, window: &Window) -> Option<TextBox> {
        let area = self.bar;
        let draft = self.draft.as_ref()?;
        let kind = Type::new(self.fonts.font("", false, false), BAR_SIZE);
        let room = (f32::from(area.size.width) - 8.0, kind.line_height);
        if room.0 <= 0.0 {
            return None;
        }
        // Line breaks show as spaces, which keeps every byte where it was.
        let text = draft.text().replace('\n', " ");
        let rows = arrange(&text, draft.caret(), room, &kind, &mut self.shifts.1, window);
        let at = point(area.left() + px(4.0), area.top() + (area.size.height - px(kind.line_height)) / 2.0);
        Some(TextBox { area, clip: area, at, line_height: px(kind.line_height), rows })
    }

    /// The box the caret is shown in: the cell's, unless it is out of sight.
    pub(crate) fn caret_bounds(&mut self, byte: usize, window: &Window) -> Option<Bounds<Pixels>> {
        let in_cell = if self.in_bar { None } else { self.cell_box(window) };
        let seen = in_cell.map(|b| (b.caret(byte), b.clip)).filter(|(caret, clip)| clip.contains(&caret.origin));
        match seen {
            Some((caret, _)) => Some(caret),
            None => self.bar_box(window).map(|b| b.caret(byte)),
        }
    }

    pub(crate) fn active_cell_bounds(&mut self) -> Option<Bounds<Pixels>> {
        let place = self.place_of(self.book.selection().active)?;
        let r = place.cell;
        Some(Bounds::new(self.grid.origin + point(px(r.left), px(r.top)), size(px(r.width()), px(r.height()))))
    }

    pub(crate) fn paint_cell_editor(&mut self, window: &mut Window, cx: &mut App) {
        let Some(shown) = self.cell_box(window) else { return };
        shown.frame(window);
        if let Some(draft) = &self.draft {
            shown.paint(draft, !self.in_bar, window, cx);
        }
    }

    pub(crate) fn paint_bar_editor(&mut self, window: &mut Window, cx: &mut App) {
        let Some(shown) = self.bar_box(window) else { return };
        if let Some(draft) = &self.draft {
            shown.paint(draft, self.in_bar, window, cx);
        }
    }

    /// A click or drag in the text being typed. From then on arrows move the caret.
    pub(crate) fn point_in_text(&mut self, in_bar: bool, p: Point<Pixels>, extend: bool, window: &Window) {
        // Read before anything changes: this is the text as the person sees it.
        let shown = if in_bar { self.bar_box(window) } else { self.cell_box(window) };
        let Some(byte) = shown.map(|b| b.byte_at(p)) else { return };
        self.in_bar = in_bar;
        if let Some(draft) = self.draft.as_mut() {
            draft.edit_in_place();
            draft.place(byte, extend);
        }
    }
}
