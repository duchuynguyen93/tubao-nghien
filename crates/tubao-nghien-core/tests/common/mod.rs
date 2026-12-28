#![allow(dead_code)]

use std::sync::Arc;

use gridcraft_core::{CellRef, Value};
use gridcraft_model::features::LineInfo;
use gridcraft_model::{Cell, Color, Fill, Sheet, Style, StyleId, Workbook};
use tubao_nghien_core::geometry::{SheetLines, Viewport};

pub fn at(a1: &str) -> CellRef {
    CellRef::parse(a1).expect("a1")
}

pub fn workbook(edit: impl FnOnce(&mut Sheet)) -> Arc<Workbook> {
    let mut wb = Workbook::new();
    edit(Arc::make_mut(&mut wb.sheets[0]));
    Arc::new(wb)
}

pub fn put(sheet: &mut Sheet, a1: &str, value: Value) {
    sheet.set_value(at(a1), value);
}

pub fn text(s: &str) -> Value {
    Value::Text(s.into())
}

pub fn style(wb: &mut Arc<Workbook>, edit: impl FnOnce(&mut Style)) -> StyleId {
    let mut s = Style::default();
    edit(&mut s);
    Arc::make_mut(wb).styles.intern(s)
}

pub fn filled(wb: &mut Arc<Workbook>, rgb: u32) -> StyleId {
    style(wb, |s| s.fill = Fill::solid(Color::Rgb(rgb)))
}

pub fn set_style(wb: &mut Arc<Workbook>, a1: &str, id: StyleId) {
    let sheet = Arc::make_mut(&mut Arc::make_mut(wb).sheets[0]);
    let mut cell: Cell = sheet.cells.get(at(a1)).cloned().unwrap_or_default();
    cell.style = id;
    sheet.cells.set(at(a1), cell);
}

pub fn hide_rows(sheet: &mut Sheet, rows: std::ops::Range<u32>) {
    for r in rows {
        sheet.rows.insert(r, LineInfo { hidden: true, ..Default::default() });
    }
}

pub fn hide_cols(sheet: &mut Sheet, cols: std::ops::Range<u32>) {
    for c in cols {
        sheet.cols.insert(c, LineInfo { hidden: true, ..Default::default() });
    }
}

pub fn row_height(sheet: &mut Sheet, row: u32, size: f32) {
    sheet.rows.insert(row, LineInfo { size: Some(size), ..Default::default() });
}

pub fn view(wb: &Workbook, width: f64, height: f64, scroll: (f64, f64)) -> Viewport {
    let sheet = &wb.sheets[0];
    Viewport::new(sheet, Arc::new(SheetLines::of(sheet)), width, height, scroll)
}

/// Deterministic xorshift, so failures reproduce.
pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n.max(1)
    }
}
