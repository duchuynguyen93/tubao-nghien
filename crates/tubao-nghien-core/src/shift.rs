//! Where selections go when an agent inserts or deletes rows, columns or cells. The engine moves
//! formula references with [`adjust`]; the same function moves a selection here.

use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use gridcraft_engine::Selection;
use gridcraft_engine::formula::adjust::{Axis, Edit, adjust};
use gridcraft_engine::formula::{Anchor, Expr, RefKind, Reference, SheetSel};
use serde_json::{Map, Value as Json};

/// `None` when the edit deletes the whole range.
pub fn shift_range(r: RangeRef, edits: &[Edit]) -> Option<RangeRef> {
    edits.iter().try_fold(r, |r, e| {
        let across = match e {
            Edit::Insert { axis, .. } | Edit::Delete { axis, .. } | Edit::InsertCells { axis, .. } | Edit::DeleteCells { axis, .. } => *axis,
            _ => return Some(r),
        };
        // Whole columns stay whole when rows move, and the other way round.
        if (across == Axis::Rows && r.is_full_cols()) || (across == Axis::Cols && r.is_full_rows()) {
            return Some(r);
        }
        let end = |c: CellRef| Anchor { row: c.row, col: c.col, row_abs: false, col_abs: false };
        let range = Reference { sheet: SheetSel::Current, kind: RefKind::Range(end(r.start), end(r.end)) };
        match adjust(Expr::Ref(range), "S", "S", e) {
            Expr::Ref(moved) => Some(moved.range()),
            _ => None,
        }
    })
}

pub fn shift_cell(c: CellRef, edits: &[Edit]) -> Option<CellRef> {
    shift_range(RangeRef::cell(c), edits).map(|r| r.start)
}

/// A selection that was deleted entirely stays at the address it had.
pub fn shift_selection(s: &Selection, edits: &[Edit]) -> Selection {
    let mut ranges: Vec<RangeRef> = s.ranges.iter().filter_map(|r| shift_range(*r, edits)).collect();
    if ranges.is_empty() {
        ranges.push(RangeRef::cell(s.active));
    }
    let last = ranges.last().copied().unwrap_or(RangeRef::cell(s.active));
    let keep = |c: CellRef| shift_cell(c, edits).filter(|c| last.contains(*c)).unwrap_or(last.start);
    Selection { active: keep(s.active), anchor: keep(s.anchor), ranges }
}

/// One `3`, `3:5`, `B` or `B:D`, as zero-based first and last lines.
fn span(part: &str, rows: bool) -> Option<(u32, u32)> {
    let of_axis = |c: char| if rows { c.is_ascii_digit() } else { c.is_ascii_alphabetic() };
    let ends: Vec<&str> = part.split(':').collect();
    if ends.len() > 2 || ends.iter().any(|e| e.is_empty() || !e.chars().all(of_axis)) {
        return None;
    }
    let text = if ends.len() == 2 { part.to_string() } else { format!("{part}:{part}") };
    let r = RangeRef::parse(&text)?;
    Some(if rows { (r.start.row, r.end.row) } else { (r.start.col, r.end.col) })
}

fn lines(params: &Map<String, Json>, key: &str, rows: bool) -> Result<Vec<(u32, u32)>, String> {
    let form = if rows { "\"3\" hay \"3:5\"" } else { "\"B\" hay \"B:D\"" };
    let text = params.get(key).and_then(Json::as_str).ok_or_else(|| format!("Phải ghi rõ `{key}`, ví dụ {form}."))?;
    text.split(',').map(|p| span(p.trim(), rows).ok_or_else(|| format!("`{key}` không đúng dạng: viết {form}, sheet ghi ở `sheet`."))).collect()
}

fn inserted(params: &Map<String, Json>, key: &str, axis: Axis) -> Result<Vec<Edit>, String> {
    let rows = axis == Axis::Rows;
    let spans = lines(params, key, rows)?;
    let &[(at, end)] = spans.as_slice() else { return Err(format!("Chèn thì `{key}` chỉ nhận một vùng.")) };
    let limit = if rows { MAX_ROWS } else { MAX_COLS };
    let count = match params.get("count") {
        None => end - at + 1,
        Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| (1..=limit).contains(n)).ok_or("`count` phải là số nguyên dương.")?,
    };
    Ok(vec![Edit::Insert { axis, at, count }])
}

/// Deleted areas, merged and last first, as the engine takes them.
fn deleted(params: &Map<String, Json>, key: &str, axis: Axis) -> Result<Vec<Edit>, String> {
    let mut spans = lines(params, key, axis == Axis::Rows)?;
    spans.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::new();
    for (a, b) in spans {
        match merged.last_mut() {
            Some(last) if a <= last.1.saturating_add(1) => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    Ok(merged.into_iter().rev().map(|(a, b)| Edit::Delete { axis, at: a, count: b - a + 1 }).collect())
}

fn cells(params: &Map<String, Json>, insert: bool) -> Result<Vec<Edit>, String> {
    let range = params
        .get("range")
        .and_then(Json::as_str)
        .filter(|t| !t.contains(['!', ',']))
        .and_then(RangeRef::parse)
        .ok_or("Phải ghi rõ `range` là một vùng như \"B2:C4\", sheet ghi ở `sheet`.")?;
    let shift = params.get("shift").and_then(Json::as_str);
    let axis = match (insert, shift) {
        (true, Some("down")) | (false, Some("up")) => Axis::Rows,
        (true, Some("right")) | (false, Some("left")) => Axis::Cols,
        (true, _) => return Err("Phải ghi `shift`: \"down\" hay \"right\" (cả dòng, cả cột thì dùng home.insertRows/insertColumns).".into()),
        (false, _) => return Err("Phải ghi `shift`: \"up\" hay \"left\" (cả dòng, cả cột thì dùng home.deleteRows/deleteColumns).".into()),
    };
    Ok(vec![if insert { Edit::InsertCells { axis, range } } else { Edit::DeleteCells { axis, range } }])
}

/// The structural edits a command makes; empty for every other command. Those commands must say
/// where, so that this and the engine can't disagree.
pub(crate) fn edits(id: &str, params: &Map<String, Json>) -> Result<Vec<Edit>, String> {
    match id {
        "home.insertRows" => inserted(params, "rows", Axis::Rows),
        "home.insertColumns" => inserted(params, "cols", Axis::Cols),
        "home.deleteRows" => deleted(params, "rows", Axis::Rows),
        "home.deleteColumns" => deleted(params, "cols", Axis::Cols),
        "home.insertCells" => cells(params, true),
        "home.deleteCells" => cells(params, false),
        _ => Ok(Vec::new()),
    }
}
