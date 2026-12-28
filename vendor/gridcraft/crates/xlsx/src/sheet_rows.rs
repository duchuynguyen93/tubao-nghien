//! The rows of a worksheet part, turned into XML a batch at a time.

use craft_xlsx::{Cell as CraftCell, Row as CraftRow, SheetPart as CraftSheetPart};
use gridcraft_core::{CellRef, RangeRef};

use crate::IoError;

/// Cells held as [`CraftRow`]s at once. One takes some 240 bytes, many times its XML: a sheet of
/// millions held whole would need several times the memory of the workbook.
const BATCH: usize = if cfg!(test) { 3 } else { 16_384 };

const OPEN: &[u8] = b"<sheetData>";
const CLOSE: &[u8] = b"</sheetData>";

pub(crate) struct RowsXml {
    xml: Vec<u8>,
    batch: Vec<CraftRow>,
    cells: usize,
    limit: usize,
    /// From the first to the last cell, for the part's `<dimension>`.
    used: Option<RangeRef>,
}

impl Default for RowsXml {
    fn default() -> Self {
        RowsXml::with_limit(BATCH)
    }
}

impl RowsXml {
    fn with_limit(limit: usize) -> RowsXml {
        RowsXml { xml: Vec::new(), batch: Vec::new(), cells: 0, limit, used: None }
    }

    pub(crate) fn push(&mut self, row: CraftRow) -> Result<(), IoError> {
        for c in &row.cells {
            let (r, c) = (c.at.row, c.at.col);
            let u = self.used.get_or_insert(RangeRef::cell(CellRef::new(r, c)));
            u.start = CellRef::new(u.start.row.min(r), u.start.col.min(c));
            u.end = CellRef::new(u.end.row.max(r), u.end.col.max(c));
        }
        // A row without cells counts too, so rows alone don't pile up.
        self.cells += row.cells.len().max(1);
        self.batch.push(row);
        if self.cells >= self.limit { self.flush() } else { Ok(()) }
    }

    fn flush(&mut self) -> Result<(), IoError> {
        if !self.batch.is_empty() {
            let part = CraftSheetPart::default().to_xml(&self.batch);
            let (from, to) = data_of(&part)?;
            self.xml.extend_from_slice(part.get(from..to).unwrap_or_default());
            self.batch.clear();
            self.cells = 0;
        }
        Ok(())
    }

    /// `part` with these rows as its `sheetData`: what `part.to_xml` gives for all of them.
    pub(crate) fn finish(mut self, part: &CraftSheetPart) -> Result<Vec<u8>, IoError> {
        if self.xml.is_empty() {
            return Ok(part.to_xml(&self.batch));
        }
        self.flush()?;
        // The corners stand in for the rows, so the dimension comes out right.
        let corner = |c: CellRef| CraftCell { at: craft_xlsx::CellRef::new(c.row, c.col), ..Default::default() };
        let cells = self.used.map(|u| vec![corner(u.start), corner(u.end)]).unwrap_or_default();
        let around = part.to_xml(&[CraftRow { cells, ..Default::default() }]);
        let (from, to) = data_of(&around)?;
        let (head, tail) = (around.get(..from).unwrap_or_default(), around.get(to..).unwrap_or_default());
        let mut xml = self.xml;
        xml.reserve_exact(head.len() + tail.len());
        xml.splice(0..0, head.iter().copied());
        xml.extend_from_slice(tail);
        Ok(xml)
    }
}

/// Where the content of `sheetData` starts and ends. Text can't hold a bare `<`, so the first
/// opening tag and the last closing one are the element's own.
fn data_of(part: &[u8]) -> Result<(usize, usize), IoError> {
    let open = part.windows(OPEN.len()).position(|w| w == OPEN).map(|p| p + OPEN.len());
    let close = part.windows(CLOSE.len()).rposition(|w| w == CLOSE);
    open.zip(close).filter(|(a, b)| a <= b).ok_or_else(|| IoError::Format("the sheet's rows could not be written".into()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use craft_xlsx::{CellFormula, CellValue, Column};

    use super::*;

    fn cell(row: u32, col: u32, value: CellValue) -> CraftCell {
        CraftCell { at: craft_xlsx::CellRef::new(row, col), value, ..Default::default() }
    }

    fn rows() -> Vec<CraftRow> {
        let row = |index, cells| CraftRow { index, cells, ..Default::default() };
        let formula = CellFormula { text: "A1&\"</sheetData>\"".into(), ..Default::default() };
        vec![
            row(1, vec![cell(1, 4, CellValue::Number(1.5)), cell(1, 5, CellValue::Shared(0))]),
            CraftRow { index: 2, hidden: true, height: Some(20.0), custom_height: true, ..Default::default() },
            row(3, vec![CraftCell { formula: Some(formula), ..cell(3, 2, CellValue::Text("<sheetData>&".into())) }]),
            row(4, (0..9).map(|c| cell(4, c, CellValue::Bool(true))).collect()),
            CraftRow { index: 9, style: Some(2), ..Default::default() },
        ]
    }

    #[test]
    fn any_batch_gives_the_same_part() {
        let mut part = CraftSheetPart { root: craft_xml::El::new("worksheet"), ..Default::default() };
        part.columns = vec![Column { first: 0, last: 3, width: Some(9.5), ..Default::default() }];
        part.merges = vec![craft_xlsx::Range::new(craft_xlsx::CellRef::new(0, 0), craft_xlsx::CellRef::new(1, 1))];
        let bare = rows().into_iter().filter(|r| r.cells.is_empty()).collect();
        for all in [rows(), bare, Vec::new()] {
            let whole = part.to_xml(&all);
            for limit in [1, 2, 3, 10, 1000] {
                let mut out = RowsXml::with_limit(limit);
                for row in all.clone() {
                    out.push(row).unwrap();
                }
                let batched = out.finish(&part).unwrap();
                assert_eq!(String::from_utf8_lossy(&batched), String::from_utf8_lossy(&whole), "{} rows by {limit}", all.len());
            }
        }
    }
}
