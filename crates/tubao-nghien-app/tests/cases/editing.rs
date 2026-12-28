//! Typing, input methods, moving while typing, commands and column widths.

use gpui_kit::{Bounds, EntityInputHandler as _, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, point, px};
use tubao_nghien_core::draft::Mode;

use crate::mac::{Scene, at};

impl Scene {
    pub(crate) fn value(&mut self, a1: &str) -> String {
        let c = at(a1);
        self.update(|a, _, _| a.book().sheet().value(c).display())
    }

    pub(crate) fn drafted(&mut self) -> Option<String> {
        self.update(|a, _, _| a.draft().map(|d| d.text().to_string()))
    }

    fn mode(&mut self) -> Option<Mode> {
        self.update(|a, _, _| a.draft().map(|d| d.mode()))
    }

    fn caret(&mut self) -> usize {
        self.update(|a, _, _| a.draft().expect("a draft").caret())
    }

    pub(crate) fn said(&mut self) -> String {
        self.update(|a, _, _| a.message().unwrap_or_default().to_string())
    }

    pub(crate) fn go(&mut self, a1: &str) {
        let p = self.centre(a1);
        self.click(p, Modifiers::default());
    }

    /// Keys that reach the input handler, as typed without an input method.
    pub(crate) fn typed(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.frame();
    }

    /// Text the input method commits, with the range it replaces.
    fn commits(&mut self, range: Option<std::ops::Range<usize>>, text: &str) {
        self.update(|a, w, cx| a.replace_text_in_range(range, text, w, cx));
        self.frame();
    }

    fn composes(&mut self, text: &str) {
        self.update(|a, w, cx| a.replace_and_mark_text_in_range(None, text, None, w, cx));
        self.frame();
    }

    /// Keys without letting background work run, as a fast typist has them.
    pub(crate) fn hurry(&mut self, keys: &'static str) {
        for key in keys.split_whitespace() {
            let mut stroke = Keystroke::parse(key).expect("keystroke");
            if stroke.modifiers == Modifiers::default() && key.chars().count() == 1 {
                stroke.key_char = Some(key.to_string());
            }
            self.cx
                .update_window(self.window, |_, window, cx| {
                    window.draw(cx).clear(cx);
                    window.dispatch_keystroke(stroke, cx);
                })
                .expect("window");
        }
    }

    fn double_click(&mut self, position: Point<Pixels>) {
        let down = MouseDownEvent { button: MouseButton::Left, position, click_count: 2, ..Default::default() };
        self.cx.simulate_event(self.window, down);
        self.cx.simulate_event(self.window, MouseUpEvent { button: MouseButton::Left, position, click_count: 2, ..Default::default() });
        self.frame();
    }

    fn ime_bounds(&mut self) -> Bounds<Pixels> {
        self.update(|a, w, cx| a.bounds_for_range(0..0, Bounds::default(), w, cx)).expect("a place for the candidates")
    }
}

/// The three ways Vietnamese arrives, each from the first key on a cell not yet being edited.
fn input_methods(scene: &mut Scene) {
    scene.go("M5");
    assert_eq!(scene.drafted(), None);
    let cell = scene.cell("M5");
    assert!(cell.contains(&scene.ime_bounds().origin), "the candidates open at the active cell");
    // Marked text, as macOS composes.
    scene.composes("v");
    assert_eq!((scene.drafted().as_deref(), scene.mode()), (Some("v"), Some(Mode::Enter)));
    assert_eq!(scene.update(|a, w, cx| a.marked_text_range(w, cx)), Some(0..1));
    assert!(cell.contains(&scene.ime_bounds().origin), "and then at the caret");
    scene.composes("việ");
    scene.commits(None, "Việt");
    assert_eq!(scene.update(|a, w, cx| a.marked_text_range(w, cx)), None);
    scene.keys("enter");
    assert_eq!((scene.value("M5").as_str(), scene.selected().as_str()), ("Việt", "M6"));

    // Delete and retype, as EVKey does.
    scene.typed("a");
    scene.keys("backspace");
    assert_eq!(scene.drafted().as_deref(), Some(""), "still being typed");
    scene.commits(None, "â");
    scene.keys("enter");
    assert_eq!(scene.value("M6"), "â");

    // Replacing by range.
    scene.go("M8");
    scene.commits(Some(0..0), "a");
    scene.commits(Some(0..1), "á");
    scene.commits(None, "n");
    scene.keys("enter");
    assert_eq!(scene.value("M8"), "án");

    cancelled(scene);
}

/// A composition given up leaves the cell alone, as do the characters keys like Escape send.
fn cancelled(scene: &mut Scene) {
    scene.go("B4");
    let before = scene.value("B4");
    let wb = scene.update(|a, _, _| a.book().workbook().clone());
    scene.composes("x");
    scene.composes("");
    assert_eq!(scene.drafted(), None);
    scene.composes("y");
    scene.commits(None, "");
    scene.commits(None, "");
    scene.commits(None, "\u{1b}");
    assert_eq!(scene.drafted(), None);
    assert_eq!(scene.value("B4"), before);
    assert!(scene.update(|a, _, _| std::sync::Arc::ptr_eq(&wb, a.book().workbook())), "nothing was written");
}

fn moving(scene: &mut Scene) {
    scene.go("M10");
    scene.typed("ab");
    assert_eq!(scene.mode(), Some(Mode::Enter));
    scene.keys("right");
    assert_eq!((scene.value("M10").as_str(), scene.selected().as_str(), scene.drafted()), ("ab", "N10", None));
    scene.go("M10");
    scene.keys("f2");
    assert_eq!((scene.drafted().as_deref(), scene.mode()), (Some("ab"), Some(Mode::Edit)));
    for (key, caret) in [("left", 1), ("cmd-left", 0), ("right", 1), ("cmd-right", 2), ("alt-left", 0), ("end", 2), ("home", 0), ("cmd-down", 2)] {
        scene.keys(key);
        assert_eq!((scene.caret(), scene.selected().as_str()), (caret, "M10"), "after {key}");
    }
    scene.keys("cmd-up delete");
    assert_eq!(scene.drafted().as_deref(), Some("b"));
    scene.keys("escape");
    assert_eq!((scene.drafted(), scene.value("M10").as_str()), (None, "ab"));

    // Each key writes and then moves.
    for (from, key, to) in [("M11", "tab", "N11"), ("N11", "shift-tab", "M11"), ("M11", "enter", "M12"), ("M12", "shift-enter", "M11")] {
        scene.go(from);
        scene.typed("q");
        scene.keys(key);
        assert_eq!((scene.value(from).as_str(), scene.selected().as_str()), ("q", to), "after {key}");
    }
    for (key, to) in [("down", "M12"), ("up", "M10"), ("left", "K11"), ("shift-down", "M11:M12"), ("cmd-right", "N11")] {
        scene.go("M11");
        scene.typed("r");
        scene.keys(key);
        assert_eq!((scene.value("M11").as_str(), scene.selected().as_str()), ("r", to), "after {key}");
        scene.keys("cmd-home");
    }
    // F2 again turns typing into editing, so that arrows stay.
    scene.go("M11");
    scene.typed("st");
    scene.keys("f2 left");
    assert_eq!((scene.caret(), scene.selected().as_str(), scene.mode()), (1, "M11", Some(Mode::Edit)));
    scene.keys("escape");
}

fn formulas(scene: &mut Scene) {
    scene.go("M12");
    scene.typed("=1+2*3");
    scene.keys("enter");
    assert_eq!(scene.value("M12"), "7");

    scene.go("M13");
    scene.typed("=1+*");
    scene.keys("enter");
    assert!(scene.said().starts_with("Công thức sai cú pháp"), "{}", scene.said());
    let kept = (Some("=1+*".to_string()), 4, "M13".to_string());
    assert_eq!((scene.drafted(), scene.caret(), scene.selected()), kept);
    scene.shot("12-cong-thuc-sai");
    scene.go("M15");
    scene.keys("cmd-pagedown");
    scene.keys("cmd-s");
    scene.keys("tab");
    assert_eq!((scene.drafted(), scene.caret(), scene.selected()), kept, "nothing gets away from it");
    assert_eq!(scene.update(|a, _, _| (a.book().sheet_index(), a.is_saving(), a.question())), (0, false, None));
    assert!(!scene.said().is_empty());
    scene.keys("escape");
    assert_eq!((scene.drafted(), scene.value("M13").as_str()), (None, ""));
}

fn in_the_cell(scene: &mut Scene) {
    scene.go("M5");
    scene.composes("Tiếng Việt đang ghép dài hơn một ô");
    let shot = scene.shot("10-go-trong-o");
    // The box has grown over the next column: its frame runs along there.
    let next = scene.cell("N5");
    shot.assert_colour(point(next.left() + px(20.), next.bottom() - px(1.)), 0x1a73e8, "the editor's frame");
    scene.keys("escape");

    let p = scene.centre("B3");
    scene.double_click(p);
    assert_eq!(scene.mode(), Some(Mode::Edit));
    let source = scene.drafted().expect("editing");
    let cell = scene.cell("B3");
    let start = point(cell.left() + px(4.), cell.center().y);
    scene.click(start, Modifiers::default());
    assert_eq!((scene.caret(), scene.selected().as_str()), (0, "B3"), "a click in the text places the caret");
    scene.drag(start, point(cell.right() - px(2.), cell.center().y));
    let chosen = scene.update(|a, _, _| a.draft().map(|d| d.selection())).expect("a draft");
    assert!(chosen.start == 0 && chosen.end > 3, "a drag selects in the text: {chosen:?}");
    assert_eq!(scene.drafted(), Some(source));
    scene.keys("escape");

    several_lines(scene);

    // As long as a cell can hold: only what is in sight is laid out.
    scene.go("M16");
    scene.commits(None, &"chữ dài ".repeat(4096));
    scene.keys("cmd-left cmd-right left");
    assert!(scene.update(|a, w, cx| a.bounds_for_range(0..0, Bounds::default(), w, cx)).is_some());
    scene.keys("escape");
}

fn several_lines(scene: &mut Scene) {
    scene.go("M14");
    scene.typed("Dòng một");
    scene.keys("alt-enter");
    scene.typed("Dòng hai dài hơn");
    scene.keys("alt-enter");
    scene.typed("Ba");
    scene.shot("13-o-nhieu-dong");
    scene.keys("enter");
    assert_eq!(scene.value("M14"), "Dòng một\nDòng hai dài hơn\nBa");
    scene.keys("cmd-z");
    assert_eq!(scene.value("M14"), "");
}

fn formula_bar(scene: &mut Scene) {
    scene.go("B5");
    let source = scene.update(|a, _, _| a.content());
    let bar = scene.update(|a, _, _| a.bar_bounds());
    let start = point(bar.left() + px(4.), bar.center().y);
    scene.click(start, Modifiers::default());
    assert_eq!(scene.drafted(), Some(source.clone()));
    assert_eq!((scene.mode(), scene.caret(), scene.update(|a, _, _| a.in_bar())), (Some(Mode::Edit), 0, true));
    assert!(bar.contains(&scene.ime_bounds().origin), "the candidates open in the bar");
    scene.keys("cmd-right");
    scene.typed(" đủ");
    scene.keys("shift-left shift-left");
    scene.shot("11-thanh-cong-thuc");
    scene.keys("enter");
    assert_eq!((scene.value("B5"), scene.selected()), (format!("{source} đủ"), "B6".to_string()));
    scene.keys("cmd-z");
    assert_eq!(scene.value("B5"), source);
}

fn merged(scene: &mut Scene) {
    scene.scroll_to(0.0, 200.0);
    scene.go("I22");
    scene.typed("gộp");
    assert_eq!(scene.update(|a, _, _| a.draft().map(|d| d.cell())), Some(at("H22")));
    scene.keys("enter");
    assert_eq!(scene.value("H22"), "gộp");
    scene.keys("cmd-z");
    scene.scroll_to(0.0, 0.0);
}

fn commands(scene: &mut Scene) {
    scene.go("M5");
    let p = scene.centre("M6");
    scene.click(p, Modifiers::shift());
    scene.keys("backspace");
    assert_eq!((scene.value("M5").as_str(), scene.value("M6").as_str()), ("", ""));
    scene.keys("cmd-z");
    assert_eq!((scene.value("M5").as_str(), scene.value("M6").as_str()), ("Việt", "â"));
    scene.keys("cmd-shift-z");
    assert_eq!(scene.value("M5"), "");
    scene.keys("cmd-z delete");
    assert_eq!(scene.value("M5"), "");
    scene.keys("cmd-z");

    let style = |scene: &mut Scene| {
        scene.update(|a, _, _| {
            let font = &a.book().workbook().styles.get(a.book().sheet().style_id(at("M5"))).font;
            (font.bold, font.italic, font.underline != gridcraft_model::Underline::None)
        })
    };
    scene.go("M5");
    scene.keys("cmd-b cmd-i cmd-u");
    assert_eq!(style(scene), (true, true, true));
    scene.keys("cmd-z cmd-z cmd-z");
    assert_eq!(style(scene), (false, false, false));

    clipboard(scene);

    // The engine asking for the editor gets it.
    scene.go("M5");
    scene.update(|a, _, cx| a.command("edit.beginEdit", serde_json::json!({}), cx));
    scene.frame();
    assert_eq!(scene.drafted().as_deref(), Some("Việt"));
    scene.keys("escape");
}

/// The test platform keeps its own clipboard; the person's is not touched.
fn clipboard(scene: &mut Scene) {
    let held = |scene: &mut Scene| scene.cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    scene.go("M5");
    let p = scene.centre("M6");
    scene.click(p, Modifiers::shift());
    scene.keys("cmd-c");
    assert_eq!(held(scene).trim_end(), "Việt\nâ");
    scene.go("N5");
    scene.keys("cmd-v");
    assert_eq!((scene.value("N5").as_str(), scene.value("N6").as_str()), ("Việt", "â"));
    scene.keys("cmd-x");
    scene.go("N8");
    scene.keys("cmd-v");
    assert_eq!((scene.value("N8").as_str(), scene.value("N5").as_str()), ("Việt", ""));

    // While typing, the clipboard works on the text.
    scene.go("M5");
    scene.keys("cmd-c");
    scene.go("N12");
    scene.typed("x");
    scene.keys("cmd-v");
    assert_eq!(scene.drafted().as_deref(), Some("xViệt"));
    scene.keys("cmd-a cmd-c");
    assert_eq!(held(scene), "xViệt");
    scene.keys("cmd-x");
    assert_eq!(scene.drafted().as_deref(), Some(""));
    scene.keys("cmd-z");
    assert_eq!(scene.drafted().as_deref(), Some("xViệt"));
    scene.keys("escape");
}

/// Writing while the sum of a large selection is still being worked out.
fn counting(scene: &mut Scene) {
    scene.keys("cmd-home cmd-pagedown");
    scene.keys("cmd-home");
    scene.hurry("cmd-a 7 enter");
    assert_eq!(scene.raw(|a, _, _| (a.draft().is_none(), a.stats_line())), (true, Some("Đang tính tổng…".to_string())));
    scene.frame();
    assert_eq!(scene.value("A1"), "7");
    assert_eq!(scene.update(|a, _, _| a.stats().map(|s| s.sum)), Some(6_000_007.0));
    scene.keys("cmd-z");
    assert_eq!(scene.update(|a, _, _| a.stats().map(|s| s.sum)), Some(6_000_000.0));
    scene.keys("cmd-home cmd-pageup");
}

fn column_widths(scene: &mut Scene) {
    let header = scene.grid(0.0, 6.0).y;
    let width = |scene: &mut Scene, a1: &str| f32::from(scene.cell(a1).size.width).round();
    let edge = point(scene.cell("M5").right() - px(1.), header);
    let at_rest = (scene.scroll(), scene.selected(), width(scene, "M5"));
    scene.drag(edge, point(edge.x + px(30.), header));
    assert_eq!((scene.scroll(), scene.selected(), width(scene, "M5")), (at_rest.0, at_rest.1, at_rest.2 + 30.0));
    scene.keys("cmd-z");
    assert_eq!(width(scene, "M5"), at_rest.2);

    // An edge inside a selection of whole columns sizes them all.
    let (m, n) = (point(scene.centre("M5").x, header), point(scene.centre("N5").x, header));
    scene.drag(m, n);
    let edge = point(scene.cell("M5").right() - px(1.), header);
    scene.drag(edge, point(edge.x - px(14.), header));
    assert_eq!((width(scene, "M5"), width(scene, "N5")), (at_rest.2 - 14.0, at_rest.2 - 14.0));
    scene.keys("cmd-z cmd-home");
}

/// Each sheet keeps its own scroll, however the sheets move about.
fn scrolls_follow_sheets(scene: &mut Scene) {
    let to = |scene: &mut Scene, name: &str| {
        let index = scene.update(|a, _, _| a.book().workbook().sheets.iter().position(|s| s.name == name)).expect("sheet");
        scene.update(|a, _, cx| a.activate_sheet(index, cx));
        scene.frame();
    };
    let run = |scene: &mut Scene, id: &str| {
        scene.update(|a, _, cx| a.command(id, serde_json::json!({}), cx));
        scene.frame();
    };
    to(scene, "Thuế");
    scene.scroll_to(0.0, 300.0);
    // An active cell in sight: a command that lands on this sheet has nothing to bring into view.
    let p = scene.grid(100.0, 100.0);
    scene.click(p, Modifiers::default());
    to(scene, "Sổ quỹ");
    scene.scroll_to(0.0, 40.0);
    run(scene, "home.insertSheet");
    let added = scene.update(|a, _, _| a.book().sheet().name.clone());
    let kept = |scene: &mut Scene| {
        for (name, scroll) in [("Thuế", 300.0), ("Sổ quỹ", 40.0)] {
            to(scene, name);
            assert_eq!(scene.scroll(), (0.0, scroll), "{name}");
        }
    };
    kept(scene);
    to(scene, &added);
    run(scene, "home.deleteSheet");
    kept(scene);
    scene.keys("cmd-z");
    kept(scene);
    scene.keys("cmd-z");
    to(scene, "Sổ quỹ");
    scene.scroll_to(0.0, 0.0);
}

pub(crate) fn run(scene: &mut Scene) {
    scene.keys("cmd-home");
    input_methods(scene);
    moving(scene);
    formulas(scene);
    in_the_cell(scene);
    formula_bar(scene);
    merged(scene);
    commands(scene);
    counting(scene);
    column_widths(scene);
    scrolls_follow_sheets(scene);
}
