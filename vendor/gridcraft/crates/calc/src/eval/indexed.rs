//! Lookups and criteria aggregates answered from the host's indexes. A table an index answers for
//! isn't built as an array; whatever the index can't answer goes to the function, over the same
//! values the scan would have read.

use std::sync::Arc;

use gridcraft_core::{Array, CellError, CellRef, RangeRef, Value};
use gridcraft_functions::{Arg, LookupIndex, ifs_indexed, lookup_result};

use super::{Area, Ev, Evaluator};

/// A lookup table charged to the work budget but not read yet.
pub(super) struct DeferredTable {
    sheet: usize,
    range: RangeRef,
    index: Arc<LookupIndex>,
}

impl DeferredTable {
    /// The number of values the array would hold.
    pub(super) fn cells(&self) -> u64 {
        u64::from(self.range.height()) * u64::from(self.range.width())
    }
}

/// The table argument of a lookup: left unread for an index to answer, or its value.
pub(super) enum Table {
    Deferred(DeferredTable),
    Read(Value),
}

impl Table {
    /// The argument's value, a blank standing in for a table left unread (which goes to `deferred`).
    pub(super) fn value_into(self, deferred: &mut Option<DeferredTable>) -> Value {
        match self {
            Table::Read(value) => value,
            Table::Deferred(table) => {
                *deferred = Some(table);
                Value::Empty
            }
        }
    }
}

impl Evaluator<'_> {
    /// Argument `i` of `name`, when it is the table of VLOOKUP, MATCH or XMATCH given as one
    /// reference to several cells.
    pub(super) fn lookup_argument(&mut self, name: &str, i: usize, ev: &Ev) -> Option<Table> {
        if i != 1 || !matches!(name, "VLOOKUP" | "MATCH" | "XMATCH") {
            return None;
        }
        let Ev::R(areas) = ev else { return None };
        let [area] = areas.as_slice() else { return None };
        (!area.range.is_single()).then(|| self.lookup_table(name, area))
    }

    /// The table of a lookup over `area` (several cells), charged as reading it is.
    pub(super) fn lookup_table(&mut self, name: &str, area: &Area) -> Table {
        let range = match self.charge_area(area) {
            Ok(range) => range,
            Err(error) => return Table::Read(error),
        };
        // VLOOKUP searches the first column; the others a single row or column.
        let keys = if name == "VLOOKUP" {
            Some(RangeRef::new(range.start, CellRef::new(range.end.row, range.start.col)))
        } else {
            (range.width() == 1 || range.height() == 1).then_some(range)
        };
        match keys.and_then(|keys| self.host.lookup_index(area.sheet, range, keys)) {
            Some(index) => Table::Deferred(DeferredTable { sheet: area.sheet, range, index }),
            None => Table::Read(self.read_area(area.sheet, range)),
        }
    }

    /// The result of a call an index answers, its arguments evaluated. `None`: call the function,
    /// with `args` now holding the deferred table's values.
    pub(super) fn indexed_call(&mut self, name: &str, args: &mut [Arg], deferred: Option<&DeferredTable>) -> Option<Value> {
        if let Some(table) = deferred {
            let answer = self.indexed_lookup(name, args, table);
            if answer.is_none() {
                let values = self.deferred_values(table);
                if let Some(arg) = args.get_mut(1) {
                    arg.value = values;
                }
            }
            return answer;
        }
        let value = ifs_indexed(name, args, &mut |array| self.host.criteria_index(array));
        #[cfg(test)]
        if value.is_some() {
            crate::recalc::probe::hit(crate::recalc::probe::Hit::Criteria);
        }
        value
    }

    /// The values the table held when it was deferred, which arguments evaluated since may have
    /// spilled over.
    fn deferred_values(&mut self, table: &DeferredTable) -> Value {
        if !self.host.spill_meets(table.sheet, table.range) {
            return self.read_area(table.sheet, table.range);
        }
        let data = table.range.iter().map(|c| self.host.unspilled_value(table.sheet, c)).collect();
        Array::new(table.range.height() as usize, table.range.width() as usize, data).map(Value::from).unwrap_or(Value::Error(CellError::Value))
    }

    /// Exact VLOOKUP, MATCH and XMATCH (XLOOKUP asks as XMATCH) from the index. Every other mode,
    /// and arguments that need coercing or lifting, are the function's to answer.
    fn indexed_lookup(&mut self, name: &str, args: &[Arg], table: &DeferredTable) -> Option<Value> {
        let needle = &args.first()?.value;
        let value = |i: usize| args.get(i).map(|a| &a.value);
        // The column VLOOKUP returns (none: the position), whether wildcards count, and whether
        // the search runs from the end.
        let (column, wild, reverse) = match name {
            "VLOOKUP" if matches!(value(3)?, Value::Bool(false) | Value::Number(0.0)) => {
                let &Value::Number(n) = value(2)? else { return None };
                if !(1.0..=f64::from(table.range.width())).contains(&n) || n.fract() != 0.0 {
                    return None;
                }
                (Some(n as u32 - 1), true, false)
            }
            "MATCH" if matches!(value(2)?, Value::Number(0.0)) => (None, true, false),
            "XMATCH" => {
                let wild = match value(2) {
                    None | Some(Value::Number(0.0)) => false,
                    Some(Value::Number(2.0)) => true,
                    _ => return None,
                };
                let reverse = match value(3) {
                    None | Some(Value::Number(1.0)) => false,
                    Some(Value::Number(-1.0)) => true,
                    _ => return None,
                };
                (None, wild, reverse)
            }
            _ => return None,
        };
        let found = table.index.find(needle, wild, reverse)?;
        #[cfg(test)]
        note_lookup(needle, reverse);
        let Some(position) = found else { return Some(Value::Error(CellError::NA)) };
        let Some(column) = column else { return Some(Value::Number((position + 1) as f64)) };
        let cell = CellRef::new(table.range.start.row + position as u32, table.range.start.col + column);
        let value = if self.host.spill_meets(table.sheet, table.range) {
            self.host.unspilled_value(table.sheet, cell)
        } else {
            self.host.cell_value(table.sheet, cell)
        };
        Some(lookup_result(value))
    }
}

#[cfg(test)]
fn note_lookup(needle: &Value, reverse: bool) {
    use crate::recalc::probe::{Hit, hit};
    hit(if matches!(needle, Value::Text(_)) { Hit::Text } else { Hit::Number });
    if reverse {
        hit(Hit::Reverse);
    }
}
