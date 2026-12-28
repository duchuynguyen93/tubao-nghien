//! A cell's style resolved into what gets painted, and the memory that keeps it between frames.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use gridcraft_core::{CellRef, RangeRef};
use gridcraft_engine::cf::{CfCache, CfLook};
use gridcraft_engine::tables::table_cell_shown_style;
use gridcraft_model::{
    BorderLine, BorderStyle, Color, HAlign, NumFmt, PatternType, Sheet, Style, StyleId, Table, Theme, Underline, VAlign, Workbook,
};

pub type Rgb = [u8; 3];

/// Looks kept for cells a table or conditional format styles one by one.
const SPECIAL_LIMIT: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Border {
    pub style: BorderStyle,
    pub color: Rgb,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Borders {
    pub left: Option<Border>,
    pub right: Option<Border>,
    pub top: Option<Border>,
    pub bottom: Option<Border>,
}

impl Borders {
    pub fn is_empty(&self) -> bool {
        *self == Borders::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Line {
    #[default]
    None,
    Single,
    Double,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub name: String,
    /// Points; multiply by 96/72 and the zoom for pixels.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: Line,
    pub strike: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub fill: Option<Rgb>,
    pub text_color: Rgb,
    pub font: Font,
    /// As the style says; `PaintCell::h` has `General` resolved against the value.
    pub h: HAlign,
    pub v: VAlign,
    pub wrap: bool,
    pub indent: u8,
    pub borders: Borders,
    pub num_fmt: NumFmt,
}

fn border(line: BorderLine, theme: &Theme) -> Option<Border> {
    (!line.is_none()).then(|| Border { style: line.style, color: line.color.resolve(theme).unwrap_or([0, 0, 0]) })
}

fn fill_of(style: &Style, theme: &Theme) -> Option<Rgb> {
    match style.fill.pattern {
        PatternType::None => None,
        PatternType::Solid => style.fill.fg.resolve(theme),
        // Patterns are approximated by a blend of the two colours.
        _ => {
            let fg = style.fill.fg.resolve(theme).unwrap_or([0, 0, 0]);
            let bg = style.fill.bg.resolve(theme).unwrap_or([255, 255, 255]);
            Some(std::array::from_fn(|i| {
                let of = |c: Rgb| u16::from(c.get(i).copied().unwrap_or(0));
                ((of(fg) + of(bg) * 3) / 4) as u8
            }))
        }
    }
}

fn resolve(theme: &Theme, style: &Style, scale_fill: Option<Rgb>) -> Look {
    let font = &style.font;
    let underline = match font.underline {
        Underline::None => Line::None,
        Underline::Double | Underline::DoubleAccounting => Line::Double,
        Underline::Single | Underline::SingleAccounting => Line::Single,
    };
    let b = &style.borders;
    Look {
        fill: scale_fill.or_else(|| fill_of(style, theme)),
        text_color: font.color.resolve(theme).unwrap_or([0, 0, 0]),
        font: Font { name: font.name.clone(), size: font.size, bold: font.bold, italic: font.italic, underline, strike: font.strike },
        h: style.align.h,
        v: style.align.v,
        wrap: style.align.wrap || style.align.h == HAlign::Justify,
        indent: style.align.indent,
        borders: Borders { left: border(b.left, theme), right: border(b.right, theme), top: border(b.top, theme), bottom: border(b.bottom, theme) },
        num_fmt: style.num_fmt.clone(),
    }
}

/// Lays a conditional format's differential style over `style`.
fn apply_cf(style: &mut Style, over: &Style) {
    if over.fill.pattern != PatternType::None {
        style.fill = over.fill;
    }
    if over.font.color != Color::Auto {
        style.font.color = over.font.color;
    }
    style.font.bold |= over.font.bold;
    style.font.italic |= over.font.italic;
    style.font.strike |= over.font.strike;
    if over.font.underline != Underline::None {
        style.font.underline = over.font.underline;
    }
    // In a differential style General means "not set".
    if over.num_fmt.as_str() != "General" {
        style.num_fmt = over.num_fmt.clone();
    }
    for (dst, src) in [
        (&mut style.borders.left, over.borders.left),
        (&mut style.borders.right, over.borders.right),
        (&mut style.borders.top, over.borders.top),
        (&mut style.borders.bottom, over.borders.bottom),
    ] {
        if !src.is_none() {
            *dst = src;
        }
    }
}

/// The sheet being read, with the tables and conditional ranges that reach the pane.
pub(crate) struct Context<'a> {
    pub wb: &'a Workbook,
    pub si: usize,
    pub sheet: &'a Sheet,
    pub tables: Vec<&'a Table>,
    pub conditional: Vec<RangeRef>,
}

/// Resolved looks, kept across frames. Everything is dropped when the workbook becomes a new
/// version or another sheet is read.
#[derive(Default)]
pub struct Looks {
    /// Weak, but enough to force `Arc::make_mut` to move an edited workbook.
    key: Option<(Weak<Workbook>, usize)>,
    plain: HashMap<StyleId, Arc<Look>>,
    special: HashMap<CellRef, Arc<Look>>,
    cf: CfCache,
}

impl Looks {
    pub(crate) fn sync(&mut self, wb: &Arc<Workbook>, si: usize) {
        if self.key.as_ref().is_some_and(|(seen, sheet)| std::ptr::eq(seen.as_ptr(), Arc::as_ptr(wb)) && *sheet == si) {
            return;
        }
        *self = Looks { key: Some((Arc::downgrade(wb), si)), ..Looks::default() };
    }

    pub(crate) fn of(&mut self, cx: &Context<'_>, cell: CellRef, id: StyleId) -> Arc<Look> {
        let table = cx.tables.iter().find(|t| t.range.contains(cell)).copied();
        let conditional = cx.conditional.iter().any(|r| r.contains(cell));
        if table.is_none() && !conditional {
            return self.plain.entry(id).or_insert_with(|| Arc::new(resolve(&cx.wb.theme, cx.wb.styles.get(id), None))).clone();
        }
        if let Some(look) = self.special.get(&cell) {
            return look.clone();
        }
        let mut style = match table {
            Some(t) => table_cell_shown_style(cx.wb, cx.si, t, self.cf.table_edges(cx.sheet, t), cell),
            None => cx.wb.styles.get(id).clone(),
        };
        let found: Option<CfLook> = if conditional { self.cf.look(cx.wb, cx.si, cell) } else { None };
        if let Some(over) = found.as_ref().and_then(|f| f.style.as_ref()) {
            apply_cf(&mut style, over);
        }
        let look = Arc::new(resolve(&cx.wb.theme, &style, found.and_then(|f| f.scale_fill)));
        if self.special.len() >= SPECIAL_LIMIT {
            self.special.clear();
        }
        self.special.insert(cell, look.clone());
        look
    }
}
