//! Fonts, the widths measured in them, and cutting text down to what can be seen.

use std::borrow::Cow;
use std::collections::HashMap;

use gpui_kit::{Font, FontStyle, FontWeight, Hsla, Pixels, ShapedLine, SharedString, TextRun, Window, font, px};

/// Stand-ins, best first, for fonts a file names and the system hasn't got. All have Vietnamese.
const SANS: [&str; 6] = ["Helvetica Neue", "Arial", "Liberation Sans", "DejaVu Sans", "Segoe UI", "Noto Sans"];
const CALIBRI: [&str; 1] = ["Carlito"];
const SERIF: [&str; 5] = ["Liberation Serif", "Tinos", "Noto Serif", "Times New Roman", "DejaVu Serif"];
/// gpui's name for the system's interface font.
const LAST_RESORT: &str = ".SystemUIFont";

/// Widths of `0` and `#`.
#[derive(Clone, Copy)]
pub(crate) struct Digits {
    pub zero: f32,
    pub hash: f32,
}

pub(crate) struct Fonts {
    /// Lower-cased names of the installed families, with the names as the system spells them.
    installed: HashMap<String, SharedString>,
    /// What each name from a file is drawn with.
    families: HashMap<String, SharedString>,
    widths: HashMap<(SharedString, u32, bool, bool), Digits>,
}

/// The families to try for `name`, which is lower-cased.
fn stand_ins(name: &str) -> impl Iterator<Item = &'static str> {
    let first: &[&str] = match name {
        "calibri" | "calibri light" => &CALIBRI,
        "cambria" | "times new roman" => &SERIF,
        _ => &[],
    };
    first.iter().copied().chain(SANS)
}

fn choose(installed: &HashMap<String, SharedString>, name: &str) -> SharedString {
    let name = name.to_lowercase();
    let found = installed.get(&name).or_else(|| stand_ins(&name).find_map(|f| installed.get(&f.to_lowercase())));
    found.cloned().unwrap_or_else(|| LAST_RESORT.into())
}

impl Fonts {
    pub fn new(window: &Window) -> Fonts {
        let installed = window.text_system().all_font_names().into_iter().map(|n| (n.to_lowercase(), SharedString::from(n))).collect();
        Fonts { installed, families: HashMap::new(), widths: HashMap::new() }
    }

    pub fn family(&mut self, name: &str) -> SharedString {
        if let Some(found) = self.families.get(name) {
            return found.clone();
        }
        let found = choose(&self.installed, name);
        self.families.insert(name.to_string(), found.clone());
        found
    }

    pub fn font(&mut self, name: &str, bold: bool, italic: bool) -> Font {
        let mut out = font(self.family(name));
        out.weight = if bold { FontWeight::BOLD } else { FontWeight::NORMAL };
        out.style = if italic { FontStyle::Italic } else { FontStyle::Normal };
        out
    }

    pub fn digits(&mut self, font: &Font, size: f32, window: &Window) -> Digits {
        let key = (font.family.clone(), size.to_bits(), font.weight == FontWeight::BOLD, font.style == FontStyle::Italic);
        *self.widths.entry(key).or_insert_with(|| {
            let width = |text: &'static str| f32::from(line(text.into(), font.clone(), px(size), gpui_kit::black(), window).width()).max(1.0);
            Digits { zero: width("0"), hash: width("#") }
        })
    }
}

/// One line shaped in one font and colour. `text` must not hold `\n`.
pub(crate) fn line(text: SharedString, font: Font, size: Pixels, color: Hsla, window: &Window) -> ShapedLine {
    let run = TextRun { len: text.len(), font, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text, size, &[run], None)
}

/// Which part of a too long text is the one in sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keep {
    Start,
    Middle,
    End,
}

impl Keep {
    fn skipped(self, have: usize, room: usize) -> usize {
        let extra = have.saturating_sub(room);
        match self {
            Keep::Start => 0,
            Keep::Middle => extra / 2,
            Keep::End => extra,
        }
    }
}

/// At most `rows` lines and `chars` characters of `text`.
pub(crate) fn cut(text: &str, chars: usize, rows: usize, keep: Keep) -> Cow<'_, str> {
    let mut out = Cow::Borrowed(text);
    let lines = text.split('\n').count();
    if lines > rows {
        let kept: Vec<&str> = text.split('\n').skip(keep.skipped(lines, rows)).take(rows).collect();
        out = Cow::Owned(kept.join("\n"));
    }
    // No text has more characters than bytes.
    if out.len() > chars {
        let have = out.chars().count();
        if have > chars {
            out = Cow::Owned(out.chars().skip(keep.skipped(have, chars)).take(chars).collect());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(names: &[&str]) -> HashMap<String, SharedString> {
        names.iter().map(|n| (n.to_lowercase(), SharedString::from(n.to_string()))).collect()
    }

    #[test]
    fn a_missing_font_is_replaced_by_one_like_it() {
        let have = installed(&["Arial", "Carlito", "Liberation Serif", "Times New Roman"]);
        assert_eq!(choose(&have, "TIMES new roman"), "Times New Roman");
        assert_eq!(choose(&have, "Calibri"), "Carlito");
        assert_eq!(choose(&have, "Cambria"), "Liberation Serif");
        assert_eq!(choose(&have, "Wingdings"), "Arial");
        assert_eq!(choose(&installed(&[]), "Calibri"), LAST_RESORT);
    }

    #[test]
    fn cutting_keeps_the_part_in_sight() {
        assert_eq!(cut("một hai ba", 100, 1, Keep::Start), "một hai ba");
        assert_eq!(cut("đđđabc", 3, 1, Keep::Start), "đđđ");
        assert_eq!(cut("đđđabc", 3, 1, Keep::End), "abc");
        assert_eq!(cut("abcdefg", 3, 1, Keep::Middle), "cde");
        assert_eq!(cut("1\n2\n3\n4", 100, 2, Keep::End), "3\n4");
        assert_eq!(cut("1\n2\n3\n4", 100, 2, Keep::Start), "1\n2");
    }
}
