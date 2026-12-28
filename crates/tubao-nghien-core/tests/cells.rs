mod common;

use std::sync::Arc;

use common::{at, filled, hide_rows, put, set_style, style, text, view, workbook};
use gridcraft_core::region::EN_US;
use gridcraft_core::{RangeRef, Value};
use gridcraft_engine::Session;
use gridcraft_model::features::{CfOperator, CfRule, CfValueKind, CondFormat, LineInfo, SheetProtection};
use gridcraft_model::{BorderLine, BorderStyle, Color, Fill, HAlign, Sheet, Style, Workbook};
use serde_json::json;
use tubao_nghien_core::cells::{Looks, PaintCell, PaneCells, Side, display, hashes, overflow};

fn read_at(wb: &Arc<Workbook>, scroll: (f64, f64), looks: &mut Looks) -> Vec<PaintCell> {
    let v = view(wb, 500.0, 300.0, scroll);
    v.panes().iter().flat_map(|p| PaneCells::read(wb, 0, p, v.lines(), looks).cells).collect()
}

fn read(wb: &Arc<Workbook>) -> Vec<PaintCell> {
    read_at(wb, (0.0, 0.0), &mut Looks::default())
}

fn find<'a>(cells: &'a [PaintCell], a1: &str) -> &'a PaintCell {
    cells.iter().find(|c| c.cell == at(a1)).unwrap_or_else(|| panic!("{a1} not listed"))
}

fn range(a1: &str) -> RangeRef {
    RangeRef::parse(a1).unwrap()
}

fn session_workbook(run: &[(&str, serde_json::Value)]) -> Arc<Workbook> {
    let mut s = Session::new();
    s.new_workbook();
    for (id, params) in run {
        s.execute(id, params.clone()).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    s.active().unwrap().wb.clone()
}

#[test]
fn a_merged_area_is_one_cell_even_with_its_corner_out_of_sight() {
    let wb = workbook(|s| {
        put(s, "B2", text("Tổng cộng"));
        s.merges.push(range("B2:D40"));
    });
    let looks = &mut Looks::default();
    for scroll in [(0.0, 0.0), (100.0, 400.0)] {
        let cells = read_at(&wb, scroll, looks);
        let merged: Vec<_> = cells.iter().filter(|c| c.area.intersects(&range("B2:D40"))).collect();
        assert_eq!(merged.len(), 1, "scroll {scroll:?}");
        assert_eq!((merged[0].cell, merged[0].area), (at("B2"), range("B2:D40")));
        assert_eq!(merged[0].value, text("Tổng cộng"));
    }
}

#[test]
fn a_merged_outline_comes_from_the_cells_on_each_edge() {
    let mut wb = workbook(|s| s.merges.push(range("B2:C3")));
    let thick = style(&mut wb, |s| s.borders.right = BorderLine { style: BorderStyle::Thick, color: Color::Rgb(0xff0000) });
    let top = style(&mut wb, |s| s.borders.top = BorderLine::thin());
    set_style(&mut wb, "C3", thick);
    set_style(&mut wb, "B2", top);
    let cells = read(&wb);
    let edges = &find(&cells, "B2").edges;
    let mut got: Vec<_> = edges.iter().map(|e| (e.side, e.line, e.border.style)).collect();
    got.sort_by_key(|e| e.1);
    assert_eq!(got, [(Side::Top, 1, BorderStyle::Thin), (Side::Right, 2, BorderStyle::Thick)]);
    assert_eq!(edges.iter().find(|e| e.side == Side::Right).unwrap().border.color, [255, 0, 0]);
}

#[test]
fn text_spills_only_over_empty_cells() {
    let long = "Báo cáo doanh thu quý bốn";
    let mut wb = workbook(|s| {
        put(s, "A1", text(long));
        put(s, "C1", text("x"));
        put(s, "E2", text(long));
        put(s, "B2", text("y"));
        put(s, "A3", Value::Number(123_456_789.0));
        put(s, "C4", text(long));
    });
    let right = style(&mut wb, |s| s.align.h = HAlign::Right);
    let centre = style(&mut wb, |s| s.align.h = HAlign::Center);
    set_style(&mut wb, "E2", right);
    set_style(&mut wb, "C4", centre);
    let v = view(&wb, 500.0, 300.0, (0.0, 0.0));
    let cells = read(&wb);
    let spill = |a1: &str, width: f64| {
        let cell = find(&cells, a1);
        overflow(cell, &display(&wb, cell, 64.0, 7.0, &EN_US), width, &v)
    };
    assert_eq!(spill("A1", 170.0), (0, 1), "C1 stops it");
    assert_eq!(spill("E2", 500.0), (2, 4), "B2 stops it on the left");
    assert_eq!(spill("E2", 100.0), (3, 4), "no further than needed");
    assert_eq!(spill("C4", 180.0), (1, 3), "both ways");
    assert_eq!(spill("A1", 40.0), (0, 0), "it fits");
    assert_eq!(spill("A3", 500.0), (0, 0), "numbers never spill");
}

#[test]
fn text_beside_the_pane_is_listed_and_the_freeze_stops_it() {
    let wb = workbook(|s| put(s, "A2", text("một dòng chữ rất dài tràn sang phải")));
    let cells = read_at(&wb, (200.0, 0.0), &mut Looks::default());
    let cell = find(&cells, "A2");
    assert!(cell.outside && cell.room.1 > 4, "{cell:?}");
    let frozen = workbook(|s| {
        put(s, "A2", text("một dòng chữ rất dài tràn sang phải"));
        s.freeze = Some((0, 2));
    });
    assert_eq!(find(&read(&frozen), "A2").room, (0, 1));
}

#[test]
fn numbers_narrow_then_hash() {
    let wb = workbook(|s| put(s, "A1", Value::Number(1_234.567_891)));
    let cells = read(&wb);
    let cell = find(&cells, "A1");
    assert_eq!(cell.h, HAlign::Right);
    assert_eq!(display(&wb, cell, 200.0, 7.0, &EN_US).text, "1234.567891");
    assert_eq!(display(&wb, cell, 46.0, 7.0, &EN_US).text, "1234.6");
    assert_eq!(display(&wb, cell, 20.0, 7.0, &EN_US).text, "##");
    assert_eq!(hashes(50.0, 8.0), "######");
    assert_eq!(hashes(2.0, 8.0), "#");
    assert_eq!(hashes(50.0, 0.0).len(), 2000);
}

#[test]
fn formats_vietnamese_zero_and_formulas() {
    let wb = session_workbook(&[
        ("cell.set", json!({"cell": "A1", "input": "Đặng Thị Huyền"})),
        ("cell.set", json!({"cell": "A2", "input": "0"})),
        ("cell.set", json!({"cell": "A3", "input": "=1+2"})),
        ("cell.set", json!({"cell": "A4", "input": "1,234.50"})),
    ]);
    let cells = read(&wb);
    let shown = |a1: &str| display(&wb, find(&cells, a1), 100.0, 7.0, &EN_US);
    assert_eq!(shown("A1").text, "Đặng Thị Huyền");
    assert_eq!(shown("A4").text, "1,234.50");

    let mut hidden = (*wb).clone();
    let sheet = Arc::make_mut(&mut hidden.sheets[0]);
    sheet.show_formulas = true;
    sheet.show_zeros = false;
    let hidden = Arc::new(hidden);
    let cells = read(&hidden);
    assert_eq!(display(&hidden, find(&cells, "A3"), 100.0, 7.0, &EN_US).text, "=1+2");
    assert_eq!(display(&hidden, find(&cells, "A2"), 100.0, 7.0, &EN_US).text, "");

    // A protected sheet doesn't give away a formula marked hidden.
    let mut locked = (*hidden).clone();
    let secret = locked.styles.intern(Style { protection: gridcraft_model::style::Protection { locked: true, hidden: true }, ..Style::default() });
    let sheet = Arc::make_mut(&mut locked.sheets[0]);
    sheet.protection = Some(SheetProtection::default());
    let mut cell = sheet.cells.get(at("A3")).unwrap().clone();
    cell.style = secret;
    sheet.cells.set(at("A3"), cell);
    let locked = Arc::new(locked);
    assert_eq!(display(&locked, find(&read(&locked), "A3"), 100.0, 7.0, &EN_US).text, "3");
}

#[test]
fn blank_cells_show_the_style_of_their_column_row_or_self() {
    let mut wb = workbook(|_| {});
    let red = filled(&mut wb, 0xff0000);
    let blue = filled(&mut wb, 0x0000ff);
    let sheet = Arc::make_mut(&mut Arc::make_mut(&mut wb).sheets[0]);
    sheet.cols.insert(2, LineInfo { style: Some(red), ..Default::default() });
    sheet.rows.insert(3, LineInfo { style: Some(blue), ..Default::default() });
    let cells = read(&wb);
    assert_eq!(find(&cells, "C1").look.fill, Some([255, 0, 0]));
    assert_eq!(find(&cells, "A4").look.fill, Some([0, 0, 255]));
    assert_eq!(find(&cells, "C4").look.fill, Some([0, 0, 255]), "the row wins");
    assert!(cells.iter().all(|c| c.cell.col == 2 || c.cell.row == 3), "nothing else to paint");
}

#[test]
fn table_styles_paint_blank_and_filled_cells() {
    let wb = session_workbook(&[
        ("cell.set", json!({"cell": "A1", "input": "Tên"})),
        ("cell.set", json!({"cell": "B1", "input": "Lương"})),
        ("cell.set", json!({"cell": "A2", "input": "An"})),
        ("home.formatAsTable", json!({"range": "A1:B4", "style": "TableStyleMedium2"})),
    ]);
    let cells = read(&wb);
    let header = find(&cells, "A1");
    assert!(header.look.fill.is_some() && header.look.font.bold);
    assert_ne!(header.look.fill, find(&cells, "B2").look.fill);
    assert!(find(&cells, "B2").look.fill.is_some(), "banded and blank");
}

#[test]
fn conditional_styles_and_colour_scales_follow_the_values() {
    let wb = workbook(|s: &mut Sheet| {
        for (a1, n) in [("A1", 1.0), ("A2", 5.0), ("A3", 9.0), ("B1", 1.0), ("B2", 9.0)] {
            put(s, a1, Value::Number(n));
        }
        let red = Style { fill: Fill::solid(Color::Rgb(0xff0000)), num_fmt: gridcraft_model::NumFmt::new("0.00"), ..Style::default() };
        s.cond_formats.push(CondFormat {
            ranges: vec![range("A1:A3")],
            rule: CfRule::CellIs { op: CfOperator::Greater, a: "4".into(), b: None, style: Box::new(red) },
            priority: 1,
            stop_if_true: false,
        });
        let stops = vec![(CfValueKind::Min, Color::Rgb(0x000000)), (CfValueKind::Max, Color::Rgb(0x00ff00))];
        s.cond_formats.push(CondFormat { ranges: vec![range("B1:B2")], rule: CfRule::ColorScale { stops }, priority: 2, stop_if_true: false });
    });
    let cells = read(&wb);
    assert_eq!(find(&cells, "A1").look.fill, None);
    let hit = find(&cells, "A2");
    assert_eq!(hit.look.fill, Some([255, 0, 0]));
    assert_eq!(display(&wb, hit, 100.0, 7.0, &EN_US).text, "5.00");
    assert_eq!(find(&cells, "B1").look.fill, Some([0, 0, 0]));
    assert_eq!(find(&cells, "B2").look.fill, Some([0, 255, 0]));
}

#[test]
fn spilled_arrays_are_read() {
    let wb = session_workbook(&[("cell.set", json!({"cell": "B2", "input": "=SEQUENCE(3,2)"}))]);
    let cells = read(&wb);
    assert_eq!(find(&cells, "B2").value, Value::Number(1.0));
    assert_eq!(find(&cells, "C4").value, Value::Number(6.0));
}

#[test]
fn filtered_rows_are_not_listed() {
    let wb = workbook(|s| {
        for r in 0..3000u32 {
            s.set_value(gridcraft_core::CellRef::new(r, 0), Value::Number(f64::from(r)));
        }
        hide_rows(s, 2..2900);
    });
    let rows: Vec<u32> = read(&wb).iter().map(|c| c.cell.row).collect();
    assert_eq!(&rows[..4], &[0, 1, 2900, 2901]);
    assert!(rows.len() < 20);
}

#[test]
fn looks_are_shared_until_the_workbook_changes() {
    let mut wb = workbook(|_| {});
    let red = filled(&mut wb, 0xff0000);
    let blue = filled(&mut wb, 0x0000ff);
    set_style(&mut wb, "A1", red);
    set_style(&mut wb, "B1", red);
    let looks = &mut Looks::default();
    let first = read_at(&wb, (0.0, 0.0), looks);
    let again = read_at(&wb, (0.0, 0.0), looks);
    assert!(Arc::ptr_eq(&find(&first, "A1").look, &find(&first, "B1").look));
    assert!(Arc::ptr_eq(&find(&first, "A1").look, &find(&again, "A1").look));
    set_style(&mut wb, "A1", blue);
    let after = read_at(&wb, (0.0, 0.0), looks);
    assert_eq!(find(&after, "A1").look.fill, Some([0, 0, 255]));
}
