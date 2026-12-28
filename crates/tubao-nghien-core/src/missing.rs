//! What a sheet holds that the window doesn't paint yet.

use std::collections::HashSet;

use gridcraft_model::{CfRule, HAlign, Sheet, Style, StyleId, Workbook};

/// Most cells read to see which styles a sheet uses. A larger sheet is judged by the workbook's
/// style table, so it may be told of something only another sheet has.
const READ_CELLS: usize = 200_000;

/// Whether `sheet` uses a style that `wanted` picks. Cells are read only when the workbook has one.
fn uses(sheet: &Sheet, wb: &Workbook, wanted: fn(&Style) -> bool) -> bool {
    let ids: HashSet<StyleId> = wb.styles.iter().filter(|(_, s)| wanted(s)).map(|(id, _)| id).collect();
    if ids.is_empty() || sheet.cells.len() > READ_CELLS {
        return !ids.is_empty();
    }
    let mut lines = sheet.rows.values().chain(sheet.cols.values());
    sheet.cells.iter().any(|(_, c)| ids.contains(&c.style)) || lines.any(|l| l.style.is_some_and(|id| ids.contains(&id)))
}

/// Vietnamese names of what `sheet` has and won't be seen.
pub fn missing(sheet: &Sheet, wb: &Workbook) -> Vec<&'static str> {
    let rule = |wanted: fn(&CfRule) -> bool| sheet.cond_formats.iter().any(|f| wanted(&f.rule));
    let style = |wanted: fn(&Style) -> bool| uses(sheet, wb, wanted);
    let found = [
        (!sheet.charts.is_empty(), "biểu đồ"),
        (!sheet.images.is_empty() || !sheet.cell_pictures.is_empty(), "ảnh"),
        (!sheet.shapes.is_empty(), "hình vẽ"),
        (!sheet.sparklines.is_empty(), "sparkline"),
        (!sheet.slicers.is_empty(), "slicer"),
        (!sheet.controls.is_empty(), "nút điều khiển"),
        (rule(|r| matches!(r, CfRule::DataBar { .. })), "thanh dữ liệu"),
        (rule(|r| matches!(r, CfRule::IconSet { .. })), "bộ biểu tượng"),
        (sheet.right_to_left, "bảng viết từ phải sang trái"),
        (style(|s| s.align.rotation != 0), "chữ xoay"),
        (style(|s| s.align.shrink), "chữ thu nhỏ cho vừa ô"),
        (style(|s| s.align.h == HAlign::CenterAcross), "chữ căn giữa qua nhiều ô"),
        (style(|s| !s.borders.diag_down.is_none() || !s.borders.diag_up.is_none()), "viền chéo"),
    ];
    found.into_iter().filter_map(|(present, name)| present.then_some(name)).collect()
}
