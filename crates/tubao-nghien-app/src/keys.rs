//! Keyboard shortcuts and the menu bar.

use gpui_kit::{App, KeyBinding, Menu, MenuItem, actions};
use tubao_nghien_mcp::APP_NAME;

use crate::strings;

/// The key context of the window's content.
pub const CONTEXT: &str = "Grid";

/// What Ctrl/Cmd+Left and Right do in the text being typed: the ends of the line on a Mac, a word
/// elsewhere.
pub(crate) const TEXT_JUMP_IS_LINE: bool = cfg!(target_os = "macos");

actions!(
    tubao_nghien,
    [
        Open,
        CloseWindow,
        Quit,
        Up,
        Down,
        Left,
        Right,
        SelectUp,
        SelectDown,
        SelectLeft,
        SelectRight,
        JumpUp,
        JumpDown,
        JumpLeft,
        JumpRight,
        SelectJumpUp,
        SelectJumpDown,
        SelectJumpLeft,
        SelectJumpRight,
        Home,
        SelectHome,
        SheetStart,
        SelectSheetStart,
        SheetEnd,
        SelectSheetEnd,
        PageUp,
        PageDown,
        SelectPageUp,
        SelectPageDown,
        Tab,
        BackTab,
        Enter,
        BackEnter,
        SelectAll,
        NextSheet,
        PreviousSheet,
        LineEnd,
        SelectLineEnd,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        EditCell,
        Cancel,
        Backspace,
        Delete,
        DeleteWord,
        LineBreak,
        Save,
        SaveAs,
        Undo,
        Redo,
        Bold,
        Italic,
        Underline,
        CopyCells,
        CutCells,
        PasteCells
    ]
);

pub fn bind(cx: &mut App) {
    cx.bind_keys(bindings(cfg!(target_os = "macos")));
    cx.set_menus(vec![
        Menu { name: APP_NAME.into(), items: vec![MenuItem::action(strings::MENU_QUIT, Quit)], disabled: false },
        Menu {
            name: strings::MENU_FILE.into(),
            items: vec![MenuItem::action(strings::OPEN, Open), MenuItem::action(strings::MENU_CLOSE, CloseWindow)],
            disabled: false,
        },
    ]);
}

/// The shortcuts, for macOS or for Windows and Linux. The second set binds no `alt-`: AltGr there
/// is Ctrl+Alt, and typing with it must reach the document. Alt+Enter, the line break, types nothing.
fn bindings(mac: bool) -> Vec<KeyBinding> {
    let c = Some(CONTEXT);
    let secondary = |on_mac: &'static str, elsewhere: &'static str| if mac { on_mac } else { elsewhere };
    let mut out = vec![
        KeyBinding::new(secondary("cmd-o", "ctrl-o"), Open, None),
        KeyBinding::new(secondary("cmd-w", "ctrl-w"), CloseWindow, None),
        KeyBinding::new(secondary("cmd-q", "ctrl-q"), Quit, None),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new(secondary("cmd-up", "ctrl-up"), JumpUp, c),
        KeyBinding::new(secondary("cmd-down", "ctrl-down"), JumpDown, c),
        KeyBinding::new(secondary("cmd-left", "ctrl-left"), JumpLeft, c),
        KeyBinding::new(secondary("cmd-right", "ctrl-right"), JumpRight, c),
        KeyBinding::new(secondary("cmd-shift-up", "ctrl-shift-up"), SelectJumpUp, c),
        KeyBinding::new(secondary("cmd-shift-down", "ctrl-shift-down"), SelectJumpDown, c),
        KeyBinding::new(secondary("cmd-shift-left", "ctrl-shift-left"), SelectJumpLeft, c),
        KeyBinding::new(secondary("cmd-shift-right", "ctrl-shift-right"), SelectJumpRight, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("shift-home", SelectHome, c),
        KeyBinding::new(secondary("cmd-home", "ctrl-home"), SheetStart, c),
        KeyBinding::new(secondary("cmd-shift-home", "ctrl-shift-home"), SelectSheetStart, c),
        KeyBinding::new(secondary("cmd-end", "ctrl-end"), SheetEnd, c),
        KeyBinding::new(secondary("cmd-shift-end", "ctrl-shift-end"), SelectSheetEnd, c),
        KeyBinding::new("pageup", PageUp, c),
        KeyBinding::new("pagedown", PageDown, c),
        KeyBinding::new("shift-pageup", SelectPageUp, c),
        KeyBinding::new("shift-pagedown", SelectPageDown, c),
        KeyBinding::new("tab", Tab, c),
        KeyBinding::new("shift-tab", BackTab, c),
        KeyBinding::new("enter", Enter, c),
        KeyBinding::new("shift-enter", BackEnter, c),
        KeyBinding::new(secondary("cmd-a", "ctrl-a"), SelectAll, c),
        KeyBinding::new(secondary("cmd-pagedown", "ctrl-pagedown"), NextSheet, c),
        KeyBinding::new(secondary("cmd-pageup", "ctrl-pageup"), PreviousSheet, c),
    ];
    out.extend(editing_bindings(mac));
    out
}

/// The keys of editing, saving and the clipboard.
fn editing_bindings(mac: bool) -> Vec<KeyBinding> {
    let c = Some(CONTEXT);
    let secondary = |on_mac: &'static str, elsewhere: &'static str| if mac { on_mac } else { elsewhere };
    let mut out = vec![
        KeyBinding::new("end", LineEnd, c),
        KeyBinding::new("shift-end", SelectLineEnd, c),
        KeyBinding::new("f2", EditCell, c),
        KeyBinding::new("escape", Cancel, c),
        KeyBinding::new("backspace", Backspace, c),
        // Vietnamese key tools delete and retype, also while Shift is held.
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new(secondary("alt-backspace", "ctrl-backspace"), DeleteWord, c),
        // Alt on both: it types nothing, so AltGr loses nothing.
        KeyBinding::new("alt-enter", LineBreak, c),
        KeyBinding::new(secondary("cmd-s", "ctrl-s"), Save, c),
        KeyBinding::new(secondary("cmd-shift-s", "ctrl-shift-s"), SaveAs, c),
        KeyBinding::new(secondary("cmd-z", "ctrl-z"), Undo, c),
        KeyBinding::new(secondary("cmd-shift-z", "ctrl-y"), Redo, c),
        KeyBinding::new(secondary("cmd-b", "ctrl-b"), Bold, c),
        KeyBinding::new(secondary("cmd-i", "ctrl-i"), Italic, c),
        KeyBinding::new(secondary("cmd-u", "ctrl-u"), Underline, c),
        KeyBinding::new(secondary("cmd-c", "ctrl-c"), CopyCells, c),
        KeyBinding::new(secondary("cmd-x", "ctrl-x"), CutCells, c),
        KeyBinding::new(secondary("cmd-v", "ctrl-v"), PasteCells, c),
    ];
    if mac {
        out.extend([
            KeyBinding::new("alt-left", WordLeft, c),
            KeyBinding::new("alt-right", WordRight, c),
            KeyBinding::new("alt-shift-left", SelectWordLeft, c),
            KeyBinding::new("alt-shift-right", SelectWordRight, c),
        ]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_does_one_thing_and_alt_is_only_for_the_mac_but_for_the_line_break() {
        for mac in [true, false] {
            let all = bindings(mac);
            let mut seen = std::collections::HashSet::new();
            for binding in &all {
                for key in binding.keystrokes() {
                    let m = key.modifiers();
                    assert!(seen.insert((*m, key.key().to_string())), "mac {mac}: {m:?} {} is bound twice", key.key());
                    assert!(mac || !m.alt || key.key() == "enter", "alt-{} outside macOS", key.key());
                    assert!(if mac { !m.control } else { !m.platform }, "mac {mac}: wrong modifier on {}", key.key());
                }
            }
        }
    }
}
