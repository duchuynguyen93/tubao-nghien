//! Moving and extending the selection. Hidden rows and columns are passed over, a merged area
//! counts as one cell, and nothing leaves the sheet. Every function returns the cell to scroll
//! into view.

use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use gridcraft_engine::Selection;
use gridcraft_engine::selection::jump as data_edge;
use gridcraft_model::{LineIndex, Sheet};

use crate::book::Book;
use crate::geometry::{SheetLines, line_size, prev_visible, visible_near};

/// How a click or a drag on a header changes the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    New,
    /// Shift, or dragging.
    Extend,
    /// Ctrl or Cmd.
    Add,
}

/// The shown line `steps` shown lines away from `from`, or the last one before the edge.
fn walk(index: &LineIndex, from: u32, steps: i64, max: u32) -> u32 {
    let mut at = from;
    for _ in 0..steps.unsigned_abs().min(u64::from(max)) {
        let next = if steps > 0 {
            index.next_visible(at.saturating_add(1)).filter(|&l| l < max)
        } else {
            at.checked_sub(1).and_then(|l| prev_visible(index, l))
        };
        let Some(next) = next else { break };
        at = next;
    }
    at
}

fn shown(lines: &SheetLines, c: CellRef) -> CellRef {
    CellRef::new(visible_near(&lines.rows, c.row), visible_near(&lines.cols, c.col))
}

/// `line` when shown, else the next shown one the way `d` points.
fn onward(index: &LineIndex, line: u32, d: i64) -> u32 {
    let back = if d < 0 { prev_visible(index, line) } else { None };
    back.unwrap_or_else(|| visible_near(index, line))
}

fn is_shown(lines: &SheetLines, c: CellRef) -> bool {
    line_size(&lines.rows, c.row) > 0.0 && line_size(&lines.cols, c.col) > 0.0
}

/// The single cell `from` moved by shown lines, counting from the far side of its merge.
fn stepped(lines: &SheetLines, from: CellRef, dr: i64, dc: i64) -> CellRef {
    let area = lines.merges.at(from).unwrap_or(RangeRef::cell(from));
    let pick = |d: i64, start: u32, end: u32, own: u32| {
        if d > 0 {
            end
        } else if d < 0 {
            start
        } else {
            own
        }
    };
    let row = pick(dr, area.start.row, area.end.row, from.row);
    let col = pick(dc, area.start.col, area.end.col, from.col);
    CellRef::new(if dr == 0 { row } else { walk(&lines.rows, row, dr, MAX_ROWS) }, if dc == 0 { col } else { walk(&lines.cols, col, dc, MAX_COLS) })
}

/// Ctrl+arrow from `from`, landing only on shown cells.
fn edge_of_data(sheet: &Sheet, lines: &SheetLines, from: CellRef, dr: i64, dc: i64) -> CellRef {
    let (dr, dc) = (dr.signum(), dc.signum());
    let area = lines.merges.at(from).unwrap_or(RangeRef::cell(from));
    let start = CellRef::new(
        if dr > 0 {
            area.end.row
        } else if dr < 0 {
            area.start.row
        } else {
            from.row
        },
        if dc > 0 {
            area.end.col
        } else if dc < 0 {
            area.start.col
        } else {
            from.col
        },
    );
    let mut to = data_edge(sheet, start, dr, dc);
    // Each round starts further on, so this ends at the edge of the sheet.
    for _ in 0..10_000 {
        if is_shown(lines, to) {
            return to;
        }
        let back = CellRef::new(
            if dr > 0 { prev_visible(&lines.rows, to.row).unwrap_or(from.row) } else { visible_near(&lines.rows, to.row) },
            if dc > 0 { prev_visible(&lines.cols, to.col).unwrap_or(from.col) } else { visible_near(&lines.cols, to.col) },
        );
        let ahead =
            (back.row > from.row && dr > 0) || (back.row < from.row && dr < 0) || (back.col > from.col && dc > 0) || (back.col < from.col && dc < 0);
        if ahead && sheet.value_ref(back).is_some_and(|v| !v.is_empty()) {
            return back;
        }
        let next = data_edge(sheet, to, dr, dc);
        if next == to {
            break;
        }
        to = next;
    }
    // The sheet ends in hidden lines.
    CellRef::new(
        if dr > 0 { prev_visible(&lines.rows, to.row).unwrap_or(from.row) } else { visible_near(&lines.rows, to.row) },
        if dc > 0 { prev_visible(&lines.cols, to.col).unwrap_or(from.col) } else { visible_near(&lines.cols, to.col) },
    )
}

/// Selects the one cell, or the whole merged area it is in.
pub fn select_cell(book: &mut Book, lines: &SheetLines, cell: CellRef) -> CellRef {
    let area = lines.merges.at(cell).unwrap_or(RangeRef::cell(cell));
    book.set_selection(Selection { active: area.start, anchor: area.start, ranges: vec![area] });
    area.start
}

/// Extends the current area from its anchor to `cell`: dragging and Shift+click.
pub fn drag_to(book: &mut Book, lines: &SheetLines, cell: CellRef) -> CellRef {
    let mut selection = book.selection().clone();
    let anchor = lines.merges.at(selection.anchor).unwrap_or(RangeRef::cell(selection.anchor));
    let area = lines.merges.expand(anchor.union(&RangeRef::cell(cell)));
    if let Some(last) = selection.ranges.last_mut() {
        *last = area;
    }
    book.set_selection(selection);
    cell
}

/// Ctrl/Cmd+click: one more area.
pub fn add_cell(book: &mut Book, lines: &SheetLines, cell: CellRef) -> CellRef {
    let area = lines.merges.at(cell).unwrap_or(RangeRef::cell(cell));
    let mut selection = book.selection().clone();
    selection.active = area.start;
    selection.anchor = area.start;
    selection.ranges.push(area);
    book.set_selection(selection);
    area.start
}

/// An arrow key: `dr` rows and `dc` columns; `extend` is Shift.
pub fn move_by(book: &mut Book, lines: &SheetLines, dr: i64, dc: i64, extend: bool) -> CellRef {
    if !extend {
        let to = stepped(lines, book.selection().active, dr, dc);
        return select_cell(book, lines, to);
    }
    let sheet = book.sheet().clone();
    let mut selection = book.selection().clone();
    selection.extend_by(&sheet, dr, dc);
    let mut end = selection.moving_end();
    // The engine gives up walking a very long hidden run.
    if !is_shown(lines, end) {
        end = CellRef::new(onward(&lines.rows, end.row, dr), onward(&lines.cols, end.col, dc));
        selection.extend_to(end);
        if let Some(last) = selection.ranges.last_mut() {
            *last = lines.merges.expand(*last);
        }
        end = selection.moving_end();
    }
    book.set_selection(selection);
    end
}

/// Ctrl/Cmd+arrow: to the edge of the data.
pub fn jump(book: &mut Book, lines: &SheetLines, dr: i64, dc: i64, extend: bool) -> CellRef {
    let selection = book.selection();
    let from = if extend { selection.moving_end() } else { selection.active };
    let to = edge_of_data(book.sheet(), lines, from, dr, dc);
    if extend {
        return drag_to(book, lines, to);
    }
    select_cell(book, lines, to)
}

fn go(book: &mut Book, lines: &SheetLines, to: CellRef, extend: bool) -> CellRef {
    if extend { drag_to(book, lines, to) } else { select_cell(book, lines, to) }
}

fn current(book: &Book, extend: bool) -> CellRef {
    if extend { book.selection().moving_end() } else { book.selection().active }
}

/// Home: the first column of the row.
pub fn home(book: &mut Book, lines: &SheetLines, extend: bool) -> CellRef {
    let row = current(book, extend).row;
    let to = CellRef::new(row, visible_near(&lines.cols, 0));
    go(book, lines, to, extend)
}

/// Ctrl+Home: the first cell after the frozen lines.
pub fn ctrl_home(book: &mut Book, lines: &SheetLines, extend: bool) -> CellRef {
    let (row, col) = book.sheet().freeze.unwrap_or((0, 0));
    let to = shown(lines, CellRef::new(row.min(MAX_ROWS - 1), col.min(MAX_COLS - 1)));
    go(book, lines, to, extend)
}

/// Ctrl+End: the last used row and column.
pub fn ctrl_end(book: &mut Book, lines: &SheetLines, extend: bool) -> CellRef {
    let end = lines.used.map(|u| u.end).unwrap_or_default();
    let row = prev_visible(&lines.rows, end.row).unwrap_or_else(|| visible_near(&lines.rows, end.row));
    let col = prev_visible(&lines.cols, end.col).unwrap_or_else(|| visible_near(&lines.cols, end.col));
    go(book, lines, CellRef::new(row, col), extend)
}

/// PageUp and PageDown: `rows` shown rows, negative upwards.
pub fn page(book: &mut Book, lines: &SheetLines, rows: i64, extend: bool) -> CellRef {
    let from = current(book, extend);
    let to = stepped(lines, from, rows, 0);
    go(book, lines, to, extend)
}

/// Cells [`cycle`] passes over before it stays where it is.
const CYCLE_LIMIT: u32 = 100_000;

/// Enter and Tab. Inside a selection of several cells the active cell goes round it, passing over
/// hidden cells and the inside of merged areas; else it moves one step and takes the selection.
pub fn cycle(book: &mut Book, lines: &SheetLines, forward: bool, by_row: bool) -> CellRef {
    let step = if forward { 1 } else { -1 };
    let selection = book.selection();
    if selection.is_single_cell() || selection.is_one_merged_cell(book.sheet()) {
        let (dr, dc) = if by_row { (0, step) } else { (step, 0) };
        return move_by(book, lines, dr, dc, false);
    }
    let mut selection = selection.clone();
    for _ in 0..CYCLE_LIMIT {
        selection.cycle(forward, by_row);
        let at = selection.active;
        if is_shown(lines, at) && lines.merges.at(at).is_none_or(|m| m.start == at) {
            break;
        }
    }
    let active = selection.active;
    book.set_selection(selection);
    active
}

/// The whole sheet; the active cell stays.
pub fn select_all(book: &mut Book) -> CellRef {
    let active = book.selection().active;
    book.set_selection(Selection { active, anchor: active, ranges: vec![RangeRef::all()] });
    active
}

fn pick_lines(book: &mut Book, range: RangeRef, active: CellRef, how: Pick) {
    let mut selection = book.selection().clone();
    match how {
        Pick::New => selection = Selection { active, anchor: active, ranges: vec![range] },
        Pick::Add => {
            selection.active = active;
            selection.anchor = active;
            selection.ranges.push(range);
        }
        Pick::Extend => {
            if let Some(last) = selection.ranges.last_mut() {
                *last = range;
            }
        }
    }
    book.set_selection(selection);
}

/// A row header. Extending runs from the anchor's row.
pub fn select_row(book: &mut Book, lines: &SheetLines, row: u32, how: Pick) -> CellRef {
    let from = if how == Pick::Extend { book.selection().anchor.row } else { row };
    let active = CellRef::new(row, visible_near(&lines.cols, 0));
    pick_lines(book, RangeRef::rows(from.min(row), from.max(row)), active, how);
    active
}

/// A column header. Extending runs from the anchor's column.
pub fn select_col(book: &mut Book, lines: &SheetLines, col: u32, how: Pick) -> CellRef {
    let from = if how == Pick::Extend { book.selection().anchor.col } else { col };
    let active = CellRef::new(visible_near(&lines.rows, 0), col);
    pick_lines(book, RangeRef::cols(from.min(col), from.max(col)), active, how);
    active
}
