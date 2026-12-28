//! The Vietnamese way of writing numbers and dates: typing, showing, the status bar's button and
//! the clipboard. A window and a data folder of its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{ClipboardItem, Modifiers, point, px};
use gridcraft_core::Value;
use gridcraft_core::date::{DateSystem, serial_from_ymd};
use gridcraft_core::parse::current_year;
use gridcraft_engine::io;
use gridcraft_model::features::LineInfo;
use gridcraft_model::{Cell, NumFmt, Style, Workbook};
use tubao_nghien_app::{Question, Reply, strings};
use tubao_nghien_core::Book;
use tubao_nghien_core::cells::{Looks, PaneCells, display};
use tubao_nghien_core::recovery::{Shelf, Slot};
use tubao_nghien_core::settings::vietnamese;

use crate::mac::{Picture, Scene, WIDTH, at};

impl Scene {
    fn region_tag(&mut self) -> &'static str {
        self.update(|a, _, _| a.region().tag)
    }

    fn number(&mut self, a1: &str) -> f64 {
        let c = at(a1);
        let value = self.update(|a, _, _| a.book().sheet().value(c));
        let Value::Number(n) = value else { panic!("{a1}: {value:?}") };
        n
    }

    /// The text the grid draws in `a1`, given room enough.
    fn on_grid(&mut self, a1: &str) -> String {
        let c = at(a1);
        self.update(|a, _, _| {
            let view = a.viewport();
            let (book, mut looks) = (a.book(), Looks::default());
            let panes = view.panes().iter();
            let mut cells = panes.flat_map(|p| PaneCells::read(book.workbook(), book.sheet_index(), p, view.lines(), &mut looks).cells);
            let found = cells.find(|x| x.cell == c).expect("in view");
            display(book.workbook(), &found, 200.0, 7.0, a.region()).text
        })
    }

    fn content_of(&mut self, a1: &str) -> String {
        self.go(a1);
        self.update(|a, _, _| a.content())
    }

    fn enter(&mut self, a1: &str, text: &str) {
        self.go(a1);
        self.typed(text);
        self.keys("enter");
    }

    /// The status bar's button, at its right end under the tabs.
    fn click_region(&mut self) {
        let below = self.update(|a, _, _| a.grid_bounds().bottom());
        self.click(point(px(WIDTH - 24.0), below + px(40.0)), Modifiers::default());
    }

    fn clipboard_text(&mut self) -> String {
        self.cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
    }

    fn workbook(&mut self) -> Arc<Workbook> {
        self.update(|a, _, _| a.book().workbook().clone())
    }
}

fn saved_tag(data: &Path) -> String {
    std::fs::read_to_string(data.join("settings.json")).unwrap_or_default()
}

fn day(year: i64, month: u32, day: u32) -> f64 {
    serial_from_ymd(DateSystem::D1900, year, i64::from(month), i64::from(day)).expect("a date")
}

/// Cell, what is typed, what the grid shows, what the formula bar shows.
fn entries() -> Vec<(&'static str, &'static str, String, String)> {
    let year = current_year();
    let same = |cell, typed: &'static str, grid: &str, bar: &str| (cell, typed, grid.to_string(), bar.to_string());
    vec![
        same("A1", "1.000.000", "1.000.000", "1000000"),
        same("A2", "1,5", "1,5", "1,5"),
        same("A3", "23/12/2026", "23/12/2026", "23/12/2026"),
        ("A4", "5/12", "5-Thg 12".to_string(), format!("05/12/{year}")),
        same("A5", "12,5%", "12,50%", "12,5%"),
        same("A6", "=SUM(1,5;2)", "3,5", "=SUM(1,5;2)"),
        same("A7", "=ROUND(A1,2)", "1000000", "=ROUND(A1;2)"),
    ]
}

fn typing(scene: &mut Scene) {
    assert_eq!(scene.region_tag(), "vi-VN", "as the window was configured");
    let entries = entries();
    for (cell, typed, ..) in &entries {
        scene.enter(cell, typed);
    }
    for (cell, typed, grid, bar) in &entries {
        assert_eq!(&scene.on_grid(cell), grid, "{typed} on the grid");
        assert_eq!(&scene.content_of(cell), bar, "{typed} in the formula bar");
    }
    let values: Vec<f64> = entries.iter().map(|(cell, ..)| scene.number(cell)).collect();
    let year = current_year();
    assert_eq!(values, [1_000_000.0, 1.5, day(2026, 12, 23), day(year, 12, 5), 0.125, 3.5, 1_000_000.0]);

    let before = scene.workbook();
    for (cell, typed, ..) in &entries {
        scene.go(cell);
        scene.keys("f2 enter");
        assert!(Arc::ptr_eq(&before, &scene.workbook()), "{typed} was rewritten");
    }

    scene.go("A2");
    let p = scene.centre("A6");
    scene.click(p, Modifiers::shift());
    let line = scene.update(|a, _, _| a.stats_line()).expect("counted");
    assert!(line.contains(',') && line.contains("Số ô: 5"), "{line}");
}

/// A click changes the way of writing and nothing in the book.
fn button(scene: &mut Scene, data: &Path, dir: &Path) {
    scene.keys("cmd-s");
    scene.save_as(Some(dir.join("số.xlsx")));
    assert!(!scene.dirty());
    let (before, undo) = (scene.workbook(), scene.update(|a, _, _| a.book().can_undo()));
    scene.go("A1");

    scene.click_region();
    assert_eq!((scene.region_tag(), scene.on_grid("A1").as_str()), ("en-US", "1,000,000"));
    assert_eq!(saved_tag(data), r#"{"region":"en-US"}"#);
    assert_eq!(scene.content_of("A6"), "=SUM(1.5,2)");
    assert!(!scene.dirty() && Arc::ptr_eq(&before, &scene.workbook()));
    assert_eq!(scene.update(|a, _, _| a.book().can_undo()), undo);

    scene.click_region();
    assert_eq!((scene.region_tag(), saved_tag(data).as_str()), ("vi-VN", r#"{"region":"vi-VN"}"#));
    assert_eq!(scene.update(|a, _, _| a.message().map(str::to_string)), None);
}

/// The draft stays as typed, keeps the keyboard and is read the way it was begun.
fn button_while_typing(scene: &mut Scene) {
    scene.go("C1");
    scene.typed("2,5");
    scene.click_region();
    assert_eq!((scene.region_tag(), scene.drafted().as_deref()), ("en-US", Some("2,5")));
    scene.keys("enter");
    assert_eq!(scene.number("C1"), 2.5);
    assert_eq!(scene.on_grid("C1"), "2.5");
    scene.click_region();
}

/// A bold formula copied and pasted inside the app is still a bold formula.
fn clipboard_inside(scene: &mut Scene) {
    scene.enter("C3", "=1+0,5");
    scene.go("C3");
    scene.keys("cmd-b cmd-c");
    assert_eq!(scene.clipboard_text().trim_end(), "1,5");
    scene.go("D3");
    scene.keys("cmd-v");
    let (formula, bold) = scene.update(|a, _, _| {
        let (wb, sheet) = (a.book().workbook(), a.book().sheet());
        let cell = sheet.cell(at("D3")).expect("pasted");
        (cell.formula.as_ref().map(|f| f.text.clone()), wb.styles.get(cell.style).font.bold)
    });
    assert_eq!((formula.as_deref(), bold, scene.number("D3")), (Some("1+0.5"), true, 1.5));

    scene.go("A1");
    let p = scene.centre("A3");
    scene.click(p, Modifiers::shift());
    scene.keys("cmd-c");
    assert_eq!(scene.clipboard_text().trim_end(), "1.000.000\n1,5\n23/12/2026");
}

fn clipboard_outside(scene: &mut Scene) {
    scene.update(|_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string("1.234,5\t23/12/2026".to_string())));
    scene.go("C5");
    scene.keys("cmd-v");
    assert_eq!((scene.number("C5"), scene.number("D5")), (1234.5, day(2026, 12, 23)));
}

/// Labels and numbers of every kind that is written differently.
fn samples(dir: &Path) -> PathBuf {
    let mut wb = Workbook::new();
    let when = day(2026, 12, 23);
    let rows: [(&str, f64, &str); 8] = [
        ("Tiền", 1_234_567.0, "#,##0 \"₫\""),
        ("Phần trăm", 0.125, "0.00%"),
        ("Ngày", when, "m/d/yyyy"),
        ("Ngày giờ", when + 14.5 / 24.0, "m/d/yyyy h:mm"),
        ("Tên tháng", when, "d mmmm yyyy"),
        ("Số âm", -9_876_543.21, "#,##0.00;[Red]-#,##0.00"),
        ("General lẻ", 1234.5678, "General"),
        ("Cột hẹp và vừa", 7_654_321.5, "#,##0.00"),
    ];
    let style = |wb: &mut Workbook, code: &str| wb.styles.intern(Style { num_fmt: NumFmt::new(code), ..Default::default() });
    for (row, (label, n, code)) in rows.into_iter().enumerate() {
        let number = style(&mut wb, code);
        let sheet = Arc::make_mut(&mut wb.sheets[0]);
        let row = row + 1;
        sheet.cells.set(at(&format!("A{row}")), Cell { value: Value::Text(label.into()), ..Default::default() });
        sheet.cells.set(at(&format!("B{row}")), Cell { value: Value::Number(n), style: number, ..Default::default() });
    }
    // The last row's number again: too wide for `C`, only just not for `D`.
    let number = style(&mut wb, "#,##0.00");
    let sheet = Arc::make_mut(&mut wb.sheets[0]);
    for cell in ["C8", "D8"] {
        sheet.cells.set(at(cell), Cell { value: Value::Number(7_654_321.5), style: number, ..Default::default() });
    }
    for (col, size) in [(0, 120.0), (1, 150.0), (2, 56.0), (3, 86.0)] {
        sheet.cols.insert(col, LineInfo { size: Some(size), custom: true, ..Default::default() });
    }
    let path = dir.join("kiểu số.xlsx");
    std::fs::write(&path, io::save_bytes(&wb, path.to_str().expect("utf-8")).expect("xlsx")).expect("write");
    path
}

/// Opens `path`, dropping what was in the window.
fn replace_with(scene: &mut Scene, path: &Path) {
    scene.open(path);
    if scene.question() == Some(Question::Unsaved) {
        scene.answer(Reply::Discard);
    }
    assert_eq!(scene.file().as_deref(), Some(path));
}

/// Pixels across the number in `a1`.
fn ink(scene: &mut Scene, picture: &Picture, a1: &str) -> Vec<[u8; 3]> {
    let cell = scene.cell(a1);
    let across = (0..f32::from(cell.size.width) as u16 - 2).map(f32::from);
    across.flat_map(|x| (3..16).map(move |y| (x, y as f32))).map(|(x, y)| picture.colour(cell.origin + point(px(x), px(y)))).collect()
}

/// A file opened later keeps the window's way of writing; a picture of each.
fn files_and_pictures(scene: &mut Scene, dir: &Path) {
    let path = samples(dir);
    replace_with(scene, &path);
    assert_eq!(scene.region_tag(), "vi-VN");
    scene.go("B3");
    assert_eq!(scene.update(|a, _, _| a.content()), "23/12/2026");
    let shown = ["B1", "B3", "B4", "B5", "B6"].map(|c| scene.on_grid(c));
    assert_eq!(shown, ["1.234.567 ₫", "23/12/2026", "23/12/2026 14:30", "23 tháng 12 2026", "-9.876.543,21"]);
    let vi = scene.shot("22-so-kieu-viet");
    let vi = ink(scene, &vi, "B1");

    scene.click_region();
    let us = scene.shot("23-so-kieu-my");
    assert!(ink(scene, &us, "B1") != vi, "the grid was painted again");
    assert_eq!(scene.update(|a, _, _| a.content()), "12/23/2026");

    let other = crate::fixture::small(dir);
    replace_with(scene, &other);
    assert_eq!(scene.region_tag(), "en-US", "another file, the same way of writing");
    scene.click_region();
    replace_with(scene, &path);
    assert_eq!((scene.region_tag(), scene.on_grid("B2").as_str()), ("vi-VN", "12,50%"));
}

/// A copy left unsaved and opened again is written the window's way too.
fn restored(scene: &mut Scene, data: &Path) {
    let mut left = Book::blank();
    left.run("cell.set", serde_json::json!({"cell": "A1", "input": "1.5"})).expect("set");
    Slot::new(&Shelf::of(data)).expect("slot").write(left.recovery_job(), 1).expect("write");
    scene.cx.update_window(scene.window, |_, window, _| window.remove_window()).expect("window");
    scene.cx.run_until_parked();
    scene.reopen_in(data, vietnamese());
    scene.update(|a, w, cx| a.restore_offer(w, cx));
    scene.frame();
    assert_eq!((scene.region_tag(), scene.on_grid("A1").as_str()), ("vi-VN", "1,5"));
}

pub(crate) fn run(scene: &mut Scene, dir: &Path) {
    assert_eq!((strings::REGION_VIETNAM, strings::REGION_US), ("Số kiểu Việt Nam", "Số kiểu Mỹ"));
    let root = dir.join("vùng");
    std::fs::create_dir(&root).expect("dir");
    let data = root.join("data");
    scene.reopen_in(&data, vietnamese());
    typing(scene);
    button(scene, &data, &root);
    button_while_typing(scene);
    clipboard_inside(scene);
    clipboard_outside(scene);
    files_and_pictures(scene, &root);
    restored(scene, &root.join("khôi phục"));
    scene.cx.update_window(scene.window, |_, window, _| window.remove_window()).expect("window");
    scene.cx.run_until_parked();
}
