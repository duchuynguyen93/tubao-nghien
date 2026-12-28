//! The files the window test opens, written by the engine.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_engine::io;
use gridcraft_model::features::{CfRule, CfValueKind, CondFormat, LineInfo, Table, TableColumn, TotalsFn};
use gridcraft_model::{BorderLine, BorderStyle, Cell, Color, Fill, HAlign, NumFmt, Sheet, Style, Underline, VAlign, Visibility, Workbook};
use serde_json::json;
use tubao_nghien_core::Book;

fn at(a1: &str) -> CellRef {
    CellRef::parse(a1).expect("a1")
}

fn range(a1: &str) -> RangeRef {
    RangeRef::parse(a1).expect("range")
}

fn text(s: &str) -> Value {
    Value::Text(s.into())
}

/// Puts `value` at `a1` in a style made by `edit` from Times New Roman 11.
fn put(wb: &mut Workbook, sheet: usize, a1: &str, value: Value, edit: impl FnOnce(&mut Style)) {
    let mut style = Style::default();
    style.font.name = "Times New Roman".into();
    style.font.size = 11.0;
    edit(&mut style);
    let style = wb.styles.intern(style);
    let sheet = Arc::make_mut(&mut wb.sheets[sheet]);
    sheet.cells.set(at(a1), Cell { value, style, ..Default::default() });
}

fn boxed(s: &mut Style) {
    let line = BorderLine { style: BorderStyle::Thin, color: Color::Rgb(0x333333) };
    (s.borders.left, s.borders.right, s.borders.top, s.borders.bottom) = (line, line, line, line);
}

fn width(sheet: &mut Sheet, col: u32, size: f32) {
    sheet.cols.insert(col, LineInfo { size: Some(size), custom: true, ..Default::default() });
}

fn height(sheet: &mut Sheet, row: u32, size: f32) {
    sheet.rows.insert(row, LineInfo { size: Some(size), custom: true, ..Default::default() });
}

fn save(wb: &Workbook, path: &Path) {
    let bytes = io::save_bytes(wb, path.to_str().expect("utf-8")).expect("xlsx");
    std::fs::write(path, bytes).expect("write");
}

const NAMES: [&str; 6] =
    ["Thu tiền bán hàng", "Chi trả lương nhân viên", "Mua văn phòng phẩm", "Tiền điện nước tháng", "Thuế giá trị gia tăng", "Đặt cọc thuê kho"];

fn title_and_headings(wb: &mut Workbook) {
    put(wb, 0, "A1", text("BÁO CÁO THU CHI QUÝ IV — Công ty TNHH Nghiên Bút"), |s| {
        s.font.size = 14.0;
        s.font.bold = true;
        s.font.color = Color::Rgb(0x1f4e79);
        s.fill = Fill::solid(Color::Rgb(0xddebf7));
        s.align.h = HAlign::Center;
        s.align.v = VAlign::Center;
        boxed(s);
    });
    for (i, name) in ["STT", "Diễn giải", "Ngày", "Thu", "Chi", "Tỷ lệ"].into_iter().enumerate() {
        let a1 = format!("{}2", char::from(b'A' + i as u8));
        put(wb, 0, &a1, text(name), |s| {
            s.font.bold = true;
            s.font.color = Color::Rgb(0xffffff);
            s.fill = Fill::solid(Color::Rgb(0x1f4e79));
            s.align.h = HAlign::Center;
            boxed(s);
        });
    }
}

fn rows(wb: &mut Workbook) {
    for i in 0..78u32 {
        let row = i + 3;
        let n = f64::from(i);
        let name = NAMES[i as usize % NAMES.len()];
        put(wb, 0, &format!("A{row}"), Value::Number(n + 1.0), |s| {
            s.align.h = HAlign::Center;
            boxed(s);
        });
        put(wb, 0, &format!("B{row}"), text(name), boxed);
        put(wb, 0, &format!("C{row}"), Value::Number(46000.0 + n), |s| {
            s.num_fmt = NumFmt::new("dd/mm/yyyy");
            boxed(s);
        });
        for (col, value) in [("D", 1_250_000.0 + 37_000.0 * n), ("E", 400_000.0 + 91_000.0 * f64::from(i % 11))] {
            put(wb, 0, &format!("{col}{row}"), Value::Number(value), |s| {
                s.num_fmt = NumFmt::new("#,##0");
                boxed(s);
            });
        }
        put(wb, 0, &format!("F{row}"), Value::Number(f64::from(i % 10) / 10.0), |s| {
            s.num_fmt = NumFmt::new("0%");
            boxed(s);
        });
    }
}

/// To the right of the ledger: wrapping, spilling, `####`, the kinds of line and of emphasis.
fn showcase(wb: &mut Workbook) {
    put(
        wb,
        0,
        "H3",
        text("Ghi chú dài được xuống dòng trong ô: số liệu đã đối chiếu với sổ phụ ngân hàng ngày 24/12, chờ kế toán trưởng duyệt."),
        |s| {
            s.align.wrap = true;
            s.align.v = VAlign::Top;
            boxed(s);
        },
    );
    put(wb, 0, "H5", text("Chữ dài tràn sang các ô trống bên cạnh, dấu: ặ ệ ỗ ữ Đ"), |_| {});
    put(wb, 0, "H6", text("Tràn tới ô có nền thì dừng lại ở đó"), |_| {});
    // Empty but filled: the text runs over it and the fill stays.
    put(wb, 0, "J6", Value::Empty, |s| s.fill = Fill::solid(Color::Rgb(0xfff2cc)));
    put(wb, 0, "G7", Value::Number(123_456_789_012.0), |s| s.num_fmt = NumFmt::new("#,##0"));
    put(wb, 0, "H7", text("← cột hẹp"), |_| {});
    let styles = [
        ("H9", "Mảnh", BorderStyle::Thin),
        ("J9", "Vừa", BorderStyle::Medium),
        ("H11", "Đậm", BorderStyle::Thick),
        ("J11", "Đôi", BorderStyle::Double),
        ("H13", "Đứt", BorderStyle::Dashed),
        ("J13", "Chấm", BorderStyle::Dotted),
        ("H15", "Tơ", BorderStyle::Hair),
        ("J15", "Gạch chấm", BorderStyle::DashDot),
    ];
    for (a1, name, style) in styles {
        put(wb, 0, a1, text(name), |s| {
            let line = BorderLine { style, color: Color::Rgb(0xc00000) };
            (s.borders.left, s.borders.right, s.borders.top, s.borders.bottom) = (line, line, line, line);
            s.align.h = HAlign::Center;
        });
    }
    put(wb, 0, "H17", text("Gạch chân"), |s| s.font.underline = Underline::Single);
    put(wb, 0, "J17", text("Gạch đôi"), |s| s.font.underline = Underline::Double);
    put(wb, 0, "H18", text("Gạch ngang"), |s| s.font.strike = true);
    put(wb, 0, "J18", text("Nghiêng đỏ"), |s| {
        s.font.italic = true;
        s.font.color = Color::Rgb(0xc00000);
    });
    put(wb, 0, "H19", text("Thụt hai nấc"), |s| s.align.indent = 2);
    put(wb, 0, "J19", text("Xoay"), |s| s.align.rotation = 45);
    put(wb, 0, "H29", text(&"chữ rất dài không xuống dòng ".repeat(1100)), |_| {});
    put(wb, 0, "H30", text(&"Đoạn rất dài trong ô xuống dòng. ".repeat(990)), |s| {
        s.align.wrap = true;
        s.align.v = VAlign::Top;
        boxed(s);
    });
    put(wb, 0, "H31", text("Dòng một\nDòng hai\nDòng ba không còn chỗ"), |s| {
        s.align.wrap = true;
        s.align.v = VAlign::Top;
        boxed(s);
    });
    put(wb, 0, "H20", text("Trên"), |s| s.align.v = VAlign::Top);
    put(wb, 0, "I20", text("Giữa"), |s| s.align.v = VAlign::Center);
    put(wb, 0, "J20", text("Dưới"), |_| {});
    put(wb, 0, "H21", text("Phông Calibri"), |s| s.font.name = "Calibri".into());
    put(wb, 0, "J21", Value::Number(-1234.5), |s| s.num_fmt = NumFmt::new("#,##0.00;[Red]-#,##0.00"));
    put(wb, 0, "H22", text("Gộp ô có viền"), |s| {
        s.align.h = HAlign::Center;
        s.align.v = VAlign::Center;
        boxed(s);
    });
    for a1 in ["I22", "J22", "H23", "I23", "J23"] {
        put(wb, 0, a1, Value::Empty, boxed);
    }
}

fn table(wb: &mut Workbook) {
    for (row, name, amount) in [(25, "Khoản", None), (26, "Lương", Some(12.0)), (27, "Thưởng", Some(3.0)), (28, "Phụ cấp", Some(1.5))] {
        put(wb, 0, &format!("H{row}"), text(name), |_| {});
        let value = amount.map_or_else(|| text("Triệu"), Value::Number);
        put(wb, 0, &format!("I{row}"), value, |_| {});
    }
    let column =
        |name: &str| TableColumn { name: name.into(), totals: TotalsFn::None, totals_label: None, formula: None, unique_name: None, xml: None };
    Arc::make_mut(&mut wb.sheets[0]).tables.push(Table {
        id: 1,
        name: "Bang1".into(),
        range: range("H25:I28"),
        header_row: true,
        totals_row: false,
        columns: vec![column("Khoản"), column("Triệu")],
        style: "TableStyleMedium2".into(),
        banded_rows: true,
        banded_cols: false,
        first_col: false,
        last_col: false,
        filter_button: false,
        filter: Vec::new(),
        table_type: None,
        connection_id: None,
    });
}

fn layout(wb: &mut Workbook) {
    let sheet = Arc::make_mut(&mut wb.sheets[0]);
    sheet.name = "Sổ quỹ".into();
    for (col, size) in [(0, 40.0), (1, 170.0), (2, 85.0), (3, 90.0), (4, 80.0), (5, 55.0), (6, 24.0), (7, 110.0), (8, 62.0), (9, 80.0), (10, 80.0)] {
        width(sheet, col, size);
    }
    height(sheet, 0, 34.0);
    height(sheet, 2, 38.0);
    height(sheet, 19, 34.0);
    height(sheet, 29, 44.0);
    height(sheet, 30, 40.0);
    sheet.rows.insert(23, LineInfo { hidden: true, ..Default::default() });
    for row in [9, 11, 13] {
        height(sheet, row - 1, 24.0);
    }
    sheet.cols.insert(11, LineInfo { hidden: true, ..Default::default() });
    sheet.merges.push(range("A1:F1"));
    sheet.merges.push(range("H22:J23"));
    sheet.freeze = Some((2, 1));
    sheet.tab_color = Some(Color::Rgb(0x2e9e4f));
    sheet.cond_formats.push(CondFormat {
        ranges: vec![range("E3:E80")],
        rule: CfRule::ColorScale { stops: vec![(CfValueKind::Min, Color::Rgb(0xffffff)), (CfValueKind::Max, Color::Rgb(0xf8696b))] },
        priority: 1,
        stop_if_true: false,
    });
    sheet.view_active = at("A1");
}

fn other_sheets(wb: &mut Workbook) {
    let mut tax = Sheet::new("Thuế");
    tax.tab_color = Some(Color::Rgb(0xc00000));
    tax.show_gridlines = true;
    width(&mut tax, 0, 180.0);
    width(&mut tax, 1, 220.0);
    let mut hidden = Sheet::new("Nháp");
    hidden.visibility = Visibility::Hidden;
    let mut zoomed = Sheet::new("Phóng to");
    zoomed.zoom = 150;
    width(&mut zoomed, 0, 190.0);
    width(&mut zoomed, 1, 120.0);
    wb.sheets.extend([Arc::new(tax), Arc::new(hidden), Arc::new(zoomed)]);
    for (row, name) in ["Thuế môn bài", "Thuế thu nhập doanh nghiệp", "Thuế thu nhập cá nhân"].into_iter().enumerate() {
        put(wb, 1, &format!("A{}", row + 1), text(name), |_| {});
        put(wb, 1, &format!("B{}", row + 1), Value::Number(1_000_000.0 * (row as f64 + 1.0)), |s| s.num_fmt = NumFmt::new("#,##0 \"đ\""));
    }
    put(wb, 1, "B1048576", text("Dòng cuối cùng: ậ ễ ộ ự ỹ"), boxed);
    for (row, name) in ["Phóng to 150%", "Đường lưới và viền", "Chữ vẫn sắc nét"].into_iter().enumerate() {
        put(wb, 3, &format!("A{}", row + 1), text(name), boxed);
        put(wb, 3, &format!("B{}", row + 1), Value::Number(45.5 * (row as f64 + 1.0)), |s| {
            s.num_fmt = NumFmt::new("#,##0.00");
            boxed(s);
        });
    }
}

/// A small accounting book in Vietnamese with something of everything the window draws.
pub fn ledger(dir: &Path) -> PathBuf {
    let mut wb = Workbook::new();
    title_and_headings(&mut wb);
    rows(&mut wb);
    showcase(&mut wb);
    table(&mut wb);
    layout(&mut wb);
    other_sheets(&mut wb);

    let mut book = Book::blank();
    book.session_mut().active_mut().expect("a document").wb = Arc::new(wb);
    for (cell, input) in [("D81", "=SUM(D3:D80)"), ("E81", "=SUM(E3:E80)"), ("K81", "=D81-E81")] {
        book.session_mut().execute("cell.set", json!({ "cell": cell, "input": input })).expect("formula");
    }
    let path = dir.join("sổ quỹ.xlsx");
    save(book.workbook(), &path);
    path
}

pub fn small(dir: &Path) -> PathBuf {
    let mut wb = Workbook::new();
    put(&mut wb, 0, "A1", text("nhỏ"), |_| {});
    Arc::make_mut(&mut wb.sheets[0]).view_top_left = at("C40");
    let path = dir.join("nhỏ.xlsx");
    save(&wb, &path);
    path
}
