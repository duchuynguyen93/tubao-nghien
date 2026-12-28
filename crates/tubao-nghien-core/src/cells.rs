//! The cells of one pane, ready to paint.

use std::collections::HashMap;
use std::sync::Arc;

use gridcraft_core::{CellRef, MAX_COLS, RangeRef, Value};
use gridcraft_engine::display::formula_hidden;
use gridcraft_model::{Cell, HAlign, Sheet, StyleId, Workbook};

use crate::geometry::{Line, Pane, SheetLines, line_size};
use crate::look::Context;
pub use crate::look::{Border, Borders, Font, Line as Underline, Look, Looks, Rgb};
pub use crate::text::{PADDING, Shown, display, hashes, overflow};

/// How many columns beside a pane are looked at for text reaching into it.
const REACH: u32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// One visible piece of a merged area's outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub side: Side,
    /// The column of a top or bottom piece, the row of a left or right one.
    pub line: u32,
    pub border: Border,
}

#[derive(Clone, Debug)]
pub struct PaintCell {
    /// The cell, or the top left one of a merged area.
    pub cell: CellRef,
    /// The cell or the whole merged area.
    pub area: RangeRef,
    pub look: Arc<Look>,
    pub value: Value,
    /// Horizontal alignment with `General` resolved.
    pub h: HAlign,
    /// `=...`, only on a sheet that shows formulas and when the formula isn't protected.
    pub formula: Option<Arc<str>>,
    /// A zero on a sheet that hides them.
    pub hide_zero: bool,
    /// First and last column the text could reach: itself and the empty cells beside it.
    pub room: (u32, u32),
    /// The outline of a merged area; its `look.borders` are not to be used.
    pub edges: Vec<Edge>,
    /// Beside the pane, listed only for the text it may spill into it.
    pub outside: bool,
}

#[derive(Debug, Default)]
pub struct PaneCells {
    /// Row by row, then the `outside` ones. Blank cells with nothing to paint are left out.
    pub cells: Vec<PaintCell>,
}

impl PaneCells {
    pub fn read(wb: &Arc<Workbook>, sheet_index: usize, pane: &Pane, lines: &SheetLines, looks: &mut Looks) -> PaneCells {
        let Some(sheet) = wb.sheet(sheet_index) else { return PaneCells::default() };
        if pane.rows.is_empty() || pane.cols.is_empty() {
            return PaneCells::default();
        }
        looks.sync(wb, sheet_index);
        let mut reader = Reader::new(wb, sheet_index, sheet, pane, lines);
        reader.fetch();
        reader.find_rules();
        reader.find_merges();
        reader.read(looks)
    }
}

struct Reader<'a> {
    cx: Context<'a>,
    pane: &'a Pane,
    lines: &'a SheetLines,
    /// Columns looked at: the pane's and `REACH` more, on its side of the freeze.
    window: (u32, u32),
    stored: HashMap<CellRef, &'a Cell>,
    spilled: HashMap<CellRef, &'a Value>,
    merges: Vec<RangeRef>,
    /// Which merge each cell of a visible row is in.
    merged: HashMap<CellRef, usize>,
    /// Per visible row, the sorted columns text can't pass through.
    blockers: HashMap<u32, Vec<u32>>,
}

/// Runs of consecutive rows, so that hidden ones are never walked.
fn runs(lines: &[Line]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for line in lines {
        match out.last_mut() {
            Some((_, end)) if *end + 1 == line.index => *end = line.index,
            _ => out.push((line.index, line.index)),
        }
    }
    out
}

/// The part of `lines` numbered `from..=to`.
fn between(lines: &[Line], from: u32, to: u32) -> &[Line] {
    let a = lines.partition_point(|l| l.index < from);
    let b = lines.partition_point(|l| l.index <= to);
    lines.get(a..b).unwrap_or_default()
}

fn window(pane: &Pane, freeze_col: u32) -> (u32, u32) {
    let first = pane.cols.first().map_or(0, |l| l.index);
    let last = pane.cols.last().map_or(0, |l| l.index);
    let (low, high) = if pane.frozen_cols { (0, freeze_col.saturating_sub(1)) } else { (freeze_col, MAX_COLS - 1) };
    (first.saturating_sub(REACH).max(low), last.saturating_add(REACH).min(high))
}

impl<'a> Reader<'a> {
    fn new(wb: &'a Workbook, si: usize, sheet: &'a Sheet, pane: &'a Pane, lines: &'a SheetLines) -> Reader<'a> {
        let window = window(pane, sheet.freeze.map_or(0, |f| f.1));
        Reader {
            cx: Context { wb, si, sheet, tables: Vec::new(), conditional: Vec::new() },
            pane,
            lines,
            window,
            stored: HashMap::new(),
            spilled: HashMap::new(),
            merges: Vec::new(),
            merged: HashMap::new(),
            blockers: HashMap::new(),
        }
    }

    fn fetch(&mut self) {
        let sheet = self.cx.sheet;
        let (c0, c1) = self.window;
        for (r0, r1) in runs(&self.pane.rows) {
            let range = RangeRef::new(CellRef::new(r0, c0), CellRef::new(r1, c1));
            self.stored.extend(sheet.cells.iter_range(range));
            let spilled = sheet.spill.range(range.start..=range.end).filter(|(c, _)| range.contains(**c));
            self.spilled.extend(spilled.map(|(c, v)| (*c, v)));
            self.merges.extend(self.lines.merges.intersecting(range));
        }
        self.merges.sort_by_key(|m| (m.start.row, m.start.col));
        self.merges.dedup();
        // A merged area's content lives in its first cell, which may be out of sight.
        for m in &self.merges {
            if let Some(cell) = sheet.cells.get(m.start) {
                self.stored.insert(m.start, cell);
            }
            if let Some(value) = sheet.spill.get(&m.start) {
                self.spilled.insert(m.start, value);
            }
        }
    }

    /// The tables and conditional ranges any cell to be read can be in, merged areas included.
    fn find_rules(&mut self) {
        let (Some(first), Some(last)) = (self.pane.rows.first(), self.pane.rows.last()) else { return };
        let seen = RangeRef::new(CellRef::new(first.index, self.window.0), CellRef::new(last.index, self.window.1));
        let bounds = self.merges.iter().fold(seen, |a, m| a.union(m));
        let sheet = self.cx.sheet;
        self.cx.tables = sheet.tables.iter().filter(|t| t.range.intersects(&bounds)).collect();
        self.cx.conditional = sheet.cond_formats.iter().flat_map(|f| f.ranges.iter()).filter(|r| r.intersects(&bounds)).copied().collect();
    }

    fn find_merges(&mut self) {
        let (c0, c1) = self.window;
        for (i, m) in self.merges.iter().enumerate() {
            for row in between(&self.pane.rows, m.start.row, m.end.row) {
                for col in m.start.col.max(c0)..=m.end.col.min(c1) {
                    self.merged.insert(CellRef::new(row.index, col), i);
                }
            }
        }
        let filled = self.stored.keys().chain(self.spilled.keys()).filter(|c| !self.value(**c).is_empty());
        let mut blockers: HashMap<u32, Vec<u32>> = HashMap::new();
        for c in filled.chain(self.merged.keys()) {
            blockers.entry(c.row).or_default().push(c.col);
        }
        for cols in blockers.values_mut() {
            cols.sort_unstable();
            cols.dedup();
        }
        self.blockers = blockers;
    }

    /// What `Sheet::value_ref` would show.
    fn value(&self, c: CellRef) -> &'a Value {
        static EMPTY: Value = Value::Empty;
        match self.stored.get(&c) {
            Some(cell) if !cell.value.is_empty() || cell.formula.is_some() => &cell.value,
            _ => self.spilled.get(&c).copied().unwrap_or(&EMPTY),
        }
    }

    /// `Sheet::style_id` for a cell inside what was fetched.
    fn style_id(&self, c: CellRef) -> StyleId {
        if let Some(cell) = self.stored.get(&c) {
            return cell.style;
        }
        let sheet = self.cx.sheet;
        let line = sheet.rows.get(&c.row).and_then(|r| r.style);
        line.or_else(|| sheet.cols.get(&c.col).and_then(|r| r.style)).unwrap_or_default()
    }

    fn room(&self, c: CellRef) -> (u32, u32) {
        let cols = self.blockers.get(&c.row).map_or(&[][..], Vec::as_slice);
        let before = cols.partition_point(|&x| x < c.col);
        let after = cols.partition_point(|&x| x <= c.col);
        let first = before.checked_sub(1).and_then(|i| cols.get(i)).map_or(self.window.0, |&x| x + 1);
        let last = cols.get(after).map_or(self.window.1, |&x| x - 1);
        (first.min(c.col), last.max(c.col))
    }

    fn formula(&self, c: CellRef) -> Option<Arc<str>> {
        let sheet = self.cx.sheet;
        if !sheet.show_formulas {
            return None;
        }
        let formula = self.stored.get(&c)?.formula.as_ref()?;
        (!formula_hidden(self.cx.wb, sheet, c)).then(|| format!("={}", formula.text).into())
    }

    fn cell(&self, cell: CellRef, looks: &mut Looks) -> PaintCell {
        let value = self.value(cell);
        let look = looks.of(&self.cx, cell, self.style_id(cell));
        let h = match (look.h, value) {
            (HAlign::General, Value::Number(_)) => HAlign::Right,
            (HAlign::General, Value::Bool(_) | Value::Error(_)) => HAlign::Center,
            (HAlign::General, _) => HAlign::Left,
            (h, _) => h,
        };
        PaintCell {
            cell,
            area: RangeRef::cell(cell),
            h,
            formula: self.formula(cell),
            hide_zero: !self.cx.sheet.show_zeros && value.as_f64() == Some(0.0),
            room: (cell.col, cell.col),
            value: value.clone(),
            look,
            edges: Vec::new(),
            outside: false,
        }
    }

    fn merged_cell(&self, area: RangeRef, looks: &mut Looks) -> PaintCell {
        let mut out = self.cell(area.start, looks);
        out.area = area;
        out.edges = self.edges(area, looks);
        out
    }

    fn edges(&self, m: RangeRef, looks: &mut Looks) -> Vec<Edge> {
        let mut out = Vec::new();
        let sheet = self.cx.sheet;
        let mut push = |side: Side, line: u32, at: CellRef| {
            let borders = looks.of(&self.cx, at, sheet.style_id(at)).borders;
            let border = match side {
                Side::Left => borders.left,
                Side::Right => borders.right,
                Side::Top => borders.top,
                Side::Bottom => borders.bottom,
            };
            out.extend(border.map(|border| Edge { side, line, border }));
        };
        for col in between(&self.pane.cols, m.start.col, m.end.col) {
            push(Side::Top, col.index, CellRef::new(m.start.row, col.index));
            push(Side::Bottom, col.index, CellRef::new(m.end.row, col.index));
        }
        for row in between(&self.pane.rows, m.start.row, m.end.row) {
            push(Side::Left, row.index, CellRef::new(row.index, m.start.col));
            push(Side::Right, row.index, CellRef::new(row.index, m.end.col));
        }
        out
    }

    fn read(&self, looks: &mut Looks) -> PaneCells {
        let mut cells = Vec::new();
        let mut done = vec![false; self.merges.len()];
        for row in &self.pane.rows {
            for col in &self.pane.cols {
                let at = CellRef::new(row.index, col.index);
                match self.merged.get(&at) {
                    Some(&i) => {
                        if let (Some(done), Some(&area)) = (done.get_mut(i), self.merges.get(i))
                            && !std::mem::replace(done, true)
                        {
                            cells.push(self.merged_cell(area, looks));
                        }
                    }
                    None => cells.extend(self.plain_cell(at, looks)),
                }
            }
        }
        for row in &self.pane.rows {
            cells.extend(self.spilling_in(row.index, looks));
        }
        PaneCells { cells }
    }

    /// A cell that isn't merged, unless there is nothing to paint.
    fn plain_cell(&self, at: CellRef, looks: &mut Looks) -> Option<PaintCell> {
        let mut out = self.cell(at, looks);
        let blank = out.value.is_empty() && out.formula.is_none();
        if blank && out.look.fill.is_none() && out.look.borders.is_empty() {
            return None;
        }
        out.room = self.room(at);
        Some(out)
    }

    /// The nearest filled cell on each side of the pane, when its text may spill into it.
    fn spilling_in(&self, row: u32, looks: &mut Looks) -> Vec<PaintCell> {
        let (Some(first), Some(last)) = (self.pane.cols.first(), self.pane.cols.last()) else { return Vec::new() };
        let cols = self.blockers.get(&row).map_or(&[][..], Vec::as_slice);
        let left = cols.partition_point(|&x| x < first.index).checked_sub(1).and_then(|i| cols.get(i));
        let right = cols.get(cols.partition_point(|&x| x <= last.index));
        let mut out = Vec::new();
        for &col in left.into_iter().chain(right) {
            let at = CellRef::new(row, col);
            if self.merged.contains_key(&at) || line_size(&self.lines.cols, col) <= 0.0 {
                continue;
            }
            let value = self.value(at);
            if matches!(value, Value::Number(_)) && self.formula(at).is_none() {
                continue;
            }
            if let Some(mut cell) = self.plain_cell(at, looks) {
                cell.outside = true;
                out.push(cell);
            }
        }
        out
    }
}
