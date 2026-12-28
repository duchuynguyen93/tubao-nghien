mod common;

use common::at;
use tubao_nghien_core::Draft;
use tubao_nghien_core::draft::Mode;

fn typed() -> Draft {
    Draft::typed(at("A1"), 1, String::new())
}

fn editing(text: &str) -> Draft {
    Draft::editing(at("A1"), 1, text.to_string())
}

#[test]
fn starts_empty_to_type_and_full_to_edit() {
    let t = Draft::typed(at("B2"), 7, "cũ".into());
    assert_eq!((t.text(), t.original(), t.mode(), t.caret()), ("", "cũ", Mode::Enter, 0));
    assert_eq!((t.cell(), t.sheet()), (at("B2"), 7));
    let e = editing("cũ");
    assert_eq!((e.text(), e.mode(), e.caret()), ("cũ", Mode::Edit, "cũ".len()));
    assert!(!e.is_void() && !e.can_undo());
}

#[test]
fn composes_from_the_first_key() {
    let mut d = typed();
    for step in ["t", "ti", "tie", "tiê", "tiên", "tiến", "tiếng"] {
        d.ime_set_marked(None, step, None);
        assert_eq!(d.text(), step);
        assert_eq!(d.ime_marked(), Some(0..step.encode_utf16().count()));
    }
    d.ime_replace(None, "tiếng");
    assert_eq!((d.text(), d.ime_marked(), d.ime_selected()), ("tiếng", None, 5..5));
    assert!(!d.is_void());
    d.undo();
    assert_eq!(d.text(), "", "one step for the whole word");
    assert!(!d.can_undo());
    d.redo();
    assert_eq!(d.text(), "tiếng");
}

#[test]
fn backspace_and_retype_is_one_step() {
    let mut d = typed();
    d.ime_replace(None, "t");
    d.backspace();
    assert!(!d.is_void(), "deleting with keys is still editing");
    for ch in ["t", "i", "e"] {
        d.ime_replace(None, ch);
    }
    d.backspace();
    d.ime_replace(None, "ê");
    d.ime_replace(None, "n");
    d.backspace();
    d.backspace();
    d.ime_replace(None, "ến");
    assert_eq!(d.text(), "tiến");
    d.undo();
    assert_eq!(d.text(), "");
}

#[test]
fn replaces_by_range_from_the_first_key() {
    let mut d = typed();
    d.ime_replace(Some(0..5), "V");
    d.ime_replace(None, "i");
    d.ime_replace(None, "e");
    d.ime_replace(Some(2..3), "ê");
    d.ime_replace(None, "t");
    d.ime_replace(Some(2..4), "ệt");
    assert_eq!((d.text(), d.ime_selected()), ("Việt", 4..4));
}

#[test]
fn a_cancelled_composition_types_nothing() {
    for cancel in [true, false] {
        let mut d = Draft::typed(at("A1"), 1, "cũ".into());
        d.ime_set_marked(None, "x", None);
        d.ime_set_marked(None, "xy", None);
        if cancel {
            d.ime_set_marked(None, "", None);
        } else {
            d.ime_replace(None, "");
        }
        d.unmark();
        assert!(d.is_void() && !d.can_undo(), "{cancel}");
        assert_eq!((d.text(), d.marked()), ("", None));
    }
    let mut d = typed();
    d.ime_set_marked(None, "", None);
    assert!(d.is_void());

    let mut d = editing("một");
    d.ime_set_marked(None, " hai", None);
    d.ime_set_marked(None, "", None);
    assert_eq!(d.text(), "một");
    assert!(!d.is_void() && !d.can_undo());
}

#[test]
fn a_composition_after_typing_leaves_the_typing_when_cancelled() {
    let mut d = typed();
    d.ime_replace(None, "ab");
    d.ime_set_marked(None, "c", None);
    d.ime_set_marked(None, "", None);
    assert_eq!(d.text(), "ab");
    assert!(!d.is_void() && d.can_undo());
}

#[test]
fn ranges_count_from_the_composition_while_composing() {
    let mut d = editing("một hai ba");
    d.ime_set_marked(Some(4..7), "ha", None);
    assert_eq!((d.text(), d.ime_marked()), ("một ha ba", Some(4..6)));
    d.ime_set_marked(Some(1..2), "ả", None);
    assert_eq!((d.text(), d.ime_marked(), d.ime_selected()), ("một hả ba", Some(4..6), 6..6));
    d.ime_set_marked(None, "bốn", Some(1..2));
    assert_eq!((d.text(), d.ime_selected()), ("một bốn ba", 5..6));
    d.unmark();
    assert_eq!((d.text(), d.marked()), ("một bốn ba", None));
}

#[test]
fn emoji_and_combining_marks() {
    let mut d = typed();
    d.ime_replace(None, "😀e\u{301}a");
    assert_eq!(d.ime_selected(), 5..5);
    d.ime_replace(Some(4..5), "à");
    assert_eq!(d.text(), "😀e\u{301}à");
    assert_eq!(d.ime_text_for_range(0..2), ("😀".to_string(), 0..2));
    assert_eq!(d.ime_text_for_range(1..99).1, 0..5);
    // Input methods may address one code point of a cluster.
    d.ime_replace(Some(3..4), "\u{300}");
    assert_eq!(d.text(), "😀e\u{300}à");
    d.left(false);
    assert_eq!(d.caret(), 4, "the letter and its mark move as one");
    d.backspace();
    assert_eq!(d.text(), "e\u{300}à");
    d.delete();
    assert_eq!(d.text(), "à");
}

#[test]
fn wild_ranges_never_panic() {
    #[allow(clippy::reversed_empty_ranges)]
    let ranges = [0..0, 3..1, 1..99, 99..100, usize::MAX..usize::MAX, 0..usize::MAX, 1..2];
    for a in &ranges {
        for b in &ranges {
            let mut d = editing("😀ế e\u{302}\u{301}\nx");
            d.ime_replace(Some(a.clone()), "ậ");
            d.ime_set_marked(Some(b.clone()), "😀", Some(a.clone()));
            d.ime_set_marked(Some(a.clone()), "ô", Some(b.clone()));
            d.ime_text_for_range(b.clone());
            d.ime_selected();
            d.ime_marked();
            d.place(a.start, true);
            d.ime_replace(Some(b.clone()), "");
            d.undo();
            d.undo();
            d.redo();
        }
    }
}

#[test]
fn moving_and_selecting() {
    let mut d = editing("một hai\nbốn năm sáu");
    d.line_home(false);
    assert_eq!(&d.text()[d.caret()..], "bốn năm sáu");
    d.word_right(true);
    assert_eq!(&d.text()[d.selection()], "bốn");
    d.right(false);
    assert_eq!(&d.text()[d.caret()..], " năm sáu", "collapsing goes to the end of the selection");
    d.up(false);
    assert_eq!(&d.text()[..d.caret()], "một", "the same column");
    d.up(false);
    assert_eq!(d.caret(), 0);
    d.down(false);
    assert_eq!(&d.text()[d.caret()..], "bốn năm sáu");
    d.down(false);
    assert_eq!(d.caret(), d.text().len());
    d.word_left(false);
    assert_eq!(&d.text()[d.caret()..], "sáu");
    d.delete_word_back();
    assert_eq!(d.text(), "một hai\nbốn sáu");
    d.line_end(true);
    assert_eq!(&d.text()[d.selection()], "sáu");
    d.select_all();
    assert_eq!(d.selection(), 0..d.text().len());
    d.left(false);
    assert_eq!(d.caret(), 0);
    d.place(2, false);
    assert_eq!(d.caret(), 1, "back to the start of the letter");
    d.place(999, true);
    assert_eq!(d.selection(), 1..d.text().len());
}

#[test]
fn moving_accepts_the_composition_and_splits_the_undo() {
    let mut d = typed();
    d.ime_set_marked(None, "ab", None);
    d.left(false);
    assert_eq!((d.marked(), d.caret()), (None, 1));
    d.ime_replace(None, "x");
    d.undo();
    assert_eq!(d.text(), "ab");
    d.undo();
    assert_eq!(d.text(), "");
    d.redo();
    d.redo();
    assert_eq!(d.text(), "axb");
}

#[test]
fn a_paste_is_its_own_step() {
    let mut d = typed();
    d.ime_replace(None, "a");
    d.insert("b\r\nc");
    d.ime_replace(None, "d");
    assert_eq!(d.text(), "ab\ncd");
    d.undo();
    assert_eq!(d.text(), "ab\nc");
    d.undo();
    assert_eq!(d.text(), "a");
    d.ime_replace(None, "z");
    d.redo();
    assert_eq!(d.text(), "az", "a new edit drops what could be redone");
}
