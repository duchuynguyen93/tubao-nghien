mod common;

use std::path::Path;
use std::sync::Arc;

use common::{at, put, set_style, style, text, workbook};
use gridcraft_core::Value;
use gridcraft_engine::io;
use gridcraft_model::features::{CfRule, CfValueKind, CondFormat};
use gridcraft_model::password::PasswordHash;
use gridcraft_model::workbook::WriteReservation;
use gridcraft_model::{Color, Sheet, Workbook};
use tubao_nghien_core::Book;
use tubao_nghien_core::missing::missing;

fn save(wb: &Workbook, path: &Path) {
    let bytes = io::save_bytes(wb, path.to_str().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn a_book_can_be_opened_on_another_thread() {
    fn assert_send<T: Send>() {}
    assert_send::<Book>();
}

#[test]
fn blank() {
    let mut book = Book::blank();
    assert_eq!(book.session().documents().len(), 1);
    assert!(!book.dirty());
    assert_eq!(book.path(), None);
    assert_eq!(book.title(), "Book1");
    assert!(book.take_ui_requests().is_empty());
    assert!(book.activate_sheet(7).is_err());
}

#[test]
fn opens_what_was_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bảng lương.xlsx");
    let mut wb = Workbook::new();
    let first = Arc::make_mut(&mut wb.sheets[0]);
    put(first, "A1", text("Họ tên"));
    put(first, "B2", Value::Number(1500.0));
    first.view_top_left = at("B20");
    let mut second = Sheet::new("Thuế");
    put(&mut second, "A1", text("hai"));
    wb.sheets.push(Arc::new(second));
    save(&wb, &path);

    let mut book = Book::open(&path).unwrap();
    assert_eq!(book.session().documents().len(), 1);
    assert_eq!(book.sheet().value(at("A1")), text("Họ tên"));
    assert_eq!(book.view_top_left(), at("B20"));
    assert_eq!(book.path().as_deref(), Some(path.as_path()));
    assert_eq!(book.title(), "bảng lương.xlsx");
    assert!(!book.dirty());
    book.activate_sheet(1).unwrap();
    assert_eq!((book.sheet_index(), book.sheet().name.as_str()), (1, "Thuế"));
    assert_eq!(book.sheet().value(at("A1")), text("hai"));
    assert!(!book.dirty(), "looking at a sheet is not an edit");
}

#[test]
fn explains_in_vietnamese_why_a_file_does_not_open() {
    let dir = tempfile::tempdir().unwrap();
    let gone = Book::open(&dir.path().join("không có.xlsx")).err().unwrap();
    assert!(gone.starts_with("Không đọc được file:"), "{gone}");

    let junk = dir.path().join("hỏng.xlsx");
    std::fs::write(&junk, b"PK\x03\x04 not a zip").unwrap();
    assert!(Book::open(&junk).err().unwrap().starts_with("Không đọc được file:"));

    let locked = dir.path().join("khoá.xlsx");
    let mut wb = Workbook::new();
    let password = Some(PasswordHash::new_for_files("bí mật", &[7; 16]));
    wb.write_reservation = Some(WriteReservation { user_name: "A".into(), read_only_recommended: false, password });
    save(&wb, &locked);
    let why = Book::open(&locked).err().unwrap();
    assert!(why.starts_with("File có mật khẩu") && why.contains(io::MODIFY_PASSWORD_REQUIRED), "{why}");
}

#[cfg(unix)]
#[test]
fn refuses_a_path_that_is_not_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let path = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff.xlsx"));
    assert!(Book::open(path).err().unwrap().contains("UTF-8"));
}

#[test]
fn says_what_is_not_painted() {
    let plain = workbook(|_| {});
    assert!(missing(&plain.sheets[0], &plain).is_empty());
    let mut wb = workbook(|s| {
        s.right_to_left = true;
        let rule = CfRule::DataBar { min: CfValueKind::Min, max: CfValueKind::Max, color: Color::Auto, gradient: false, show_value: true };
        s.cond_formats.push(CondFormat { ranges: vec![], rule, priority: 1, stop_if_true: false });
    });
    let turned = style(&mut wb, |s| s.align.rotation = 45);
    assert_eq!(missing(&wb.sheets[0], &wb).len(), 2, "no cell of this sheet is turned");
    set_style(&mut wb, "B2", turned);
    assert_eq!(missing(&wb.sheets[0], &wb), ["thanh dữ liệu", "bảng viết từ phải sang trái", "chữ xoay"]);
}
