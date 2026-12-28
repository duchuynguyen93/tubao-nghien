//! Writing to the workbook, always through `Session::execute`.

use std::ops::RangeInclusive;
use std::sync::Arc;

use gridcraft_core::{CellRef, RangeRef, col_to_letters};
use gridcraft_engine::display::{edit_text_in, formula_hidden};
use gridcraft_engine::{EngineError, Selection};
use gridcraft_model::{Sheet, Workbook};
use serde_json::{Value as Json, json};

use crate::agent::STEP;
use crate::book::Book;
use crate::draft::Draft;
use crate::errors::explain;

/// These would leave the `Book` with no document or with two.
const DOCUMENT_COMMANDS: [&str; 4] = ["file.close", "file.new", "file.open", "window.close"];
/// The widest column the engine takes, in its pixels.
const MAX_COL_WIDTH: f64 = 1800.0;

fn in_large_array(sheet: &Sheet, cell: CellRef) -> bool {
    let large = |at: CellRef| {
        let array = sheet.cell(at).and_then(|c| c.formula.as_ref()).and_then(|f| f.array);
        array.is_some_and(|a| !a.is_single() && a.contains(cell))
    };
    large(cell) || sheet.spill_ranges.iter().any(|(&anchor, range)| range.contains(cell) && large(anchor))
}

/// Why `cell` can't be edited, whatever is typed.
pub(crate) fn refusal(wb: &Workbook, sheet: &Sheet, cell: CellRef) -> Option<&'static str> {
    if sheet.cell(cell).is_some_and(|c| c.py.is_some()) {
        Some("Ô này chứa mã Python, Nghiên chưa sửa được")
    } else if in_large_array(sheet, cell) {
        Some("Ô này thuộc công thức mảng nhiều ô, không sửa riêng được")
    } else if formula_hidden(wb, sheet, cell) {
        Some("Công thức của ô này bị ẩn trên sheet được bảo vệ")
    } else {
        None
    }
}

impl Book {
    /// What editing `cell` of the shown sheet starts from. A cell that only shows a spilled
    /// value starts empty.
    pub fn edit_source(&self, cell: CellRef) -> Result<String, String> {
        let (wb, sheet) = (self.workbook(), self.sheet());
        if let Some(why) = refusal(wb, sheet, cell) {
            return Err(why.to_string());
        }
        let empty = sheet.cell(cell).is_none_or(|c| c.formula.is_none() && c.value.is_empty());
        if empty && sheet.spill.contains_key(&cell) {
            return Ok(String::new());
        }
        Ok(edit_text_in(wb, sheet, cell, self.region()))
    }

    /// A draft for `cell` of the shown sheet, or for the merged area it is in. `typed` replaces
    /// the content; otherwise it is edited. A locked cell gets no draft.
    pub fn begin(&self, cell: CellRef, typed: bool) -> Result<Draft, String> {
        let sheet = self.sheet();
        let cell = sheet.merges.iter().find(|m| m.contains(cell)).map_or(cell, |m| m.start);
        if let Some(why) = self.session.locked_cell_message(self.sheet_index(), cell) {
            return Err(explain(&EngineError::Other(why)));
        }
        let source = self.edit_source(cell)?;
        let uid = sheet.uid.get();
        let draft = if typed { Draft::typed(cell, uid, source) } else { Draft::editing(cell, uid, source) };
        Ok(draft.in_region(self.region()))
    }

    /// Writes the draft; `false` when there was nothing to write. On an error the workbook is as
    /// it was.
    pub fn commit(&mut self, draft: &Draft) -> Result<bool, String> {
        // An untouched F2 must not turn a date into another or mark the workbook as changed.
        if draft.is_void() || draft.text() == draft.original() {
            return Ok(false);
        }
        let wb = self.workbook();
        let found = wb.sheets.iter().position(|s| s.uid.get() == draft.sheet());
        let Some((index, sheet)) = found.and_then(|i| Some((i, wb.sheet(i)?))) else {
            return Err("Sheet của ô đang sửa không còn nữa".to_string());
        };
        let cell = draft.cell();
        if let Some(why) = refusal(wb, sheet, cell) {
            return Err(why.to_string());
        }
        let array = sheet.cell(cell).and_then(|c| c.formula.as_ref()).is_some_and(|f| f.array.is_some());
        let params = json!({"sheet": index, "cell": cell.a1(), "input": draft.text(), "array": array, "region": draft.region().tag});
        if array {
            self.set_array(params, cell)?
        } else {
            self.run("cell.set", params)?
        };
        Ok(true)
    }

    /// With `array` the engine takes the whole selection and empties the rest of it, so the
    /// selection is the one cell while it runs.
    fn set_array(&mut self, params: Json, cell: CellRef) -> Result<Json, String> {
        let selection = self.selection().clone();
        self.set_selection(Selection { active: cell, anchor: cell, ranges: vec![RangeRef::cell(cell)] });
        let done = self.run("cell.set", params);
        self.set_selection(selection.clone());
        // Undo must lead back to what the person had selected.
        if done.is_ok()
            && let Some(step) = self.session.active_mut().and_then(|d| d.undo.last_mut())
        {
            step.selection = selection;
        }
        done
    }

    /// Undo, formats, clipboard and the rest. Commands that close the document or add another
    /// one are refused.
    pub fn run(&mut self, id: &str, params: Json) -> Result<Json, String> {
        if DOCUMENT_COMMANDS.contains(&id) {
            return Err(format!("Không làm được: lệnh {id} mở hoặc đóng sổ, Nghiên không chạy ở đây"));
        }
        self.session.execute(id, params).map_err(|e| explain(&e))
    }

    /// Undoing an agent's step leaves the person on their sheet and selection.
    pub fn undo(&mut self) -> Result<(), String> {
        let agents = self.session.active().and_then(|d| d.undo.last()).is_some_and(|s| s.label.starts_with(STEP));
        if agents { self.in_place("edit.undo", json!({})) } else { self.time_travel("edit.undo") }
    }

    pub fn redo(&mut self) -> Result<(), String> {
        let agents = self.session.active().and_then(|d| d.redo.last()).is_some_and(|s| s.label.starts_with(STEP));
        if agents { self.in_place("edit.redo", json!({})) } else { self.time_travel("edit.redo") }
    }

    /// Runs undo or redo. When the shown sheet stays as it was and exactly one other changes,
    /// that one is shown, with the selection the engine gives it.
    fn time_travel(&mut self, id: &str) -> Result<(), String> {
        // Holding the old version keeps its sheets' addresses from being used again.
        let before = self.workbook().clone();
        let (viewed, mine) = (self.sheet().uid.get(), self.selection().clone());
        self.run(id, json!({}))?;
        let changed = |sheet: &Arc<Sheet>| !before.sheets.iter().any(|old| Arc::ptr_eq(old, sheet));
        let sheets = &self.workbook().sheets;
        let Some(here) = sheets.iter().position(|s| s.uid.get() == viewed) else { return Ok(()) };
        let changed: Vec<usize> = sheets.iter().enumerate().filter(|(_, s)| changed(s)).map(|(i, _)| i).collect();
        let &[other] = changed.as_slice() else { return Ok(()) };
        if other == here {
            return Ok(());
        }
        let theirs = self.selection().clone();
        // The engine may be there already. Going by way of the viewed sheet is what keeps its
        // selection: switching remembers the selection of the sheet being left.
        self.activate_sheet(here)?;
        self.set_selection(mine);
        self.activate_sheet(other)?;
        self.set_selection(theirs);
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        self.session.active().is_some_and(|d| !d.undo.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        self.session.active().is_some_and(|d| !d.redo.is_empty())
    }

    /// `px` is at 100% zoom (the model's unit); zero hides the columns.
    pub fn set_column_width(&mut self, cols: RangeInclusive<u32>, px: f64) -> Result<(), String> {
        let lines = format!("{}:{}", col_to_letters(*cols.start()), col_to_letters(*cols.end()));
        self.run("home.columnWidth", json!({"cols": lines, "width": px.clamp(0.0, MAX_COL_WIDTH)})).map(|_| ())
    }
}
