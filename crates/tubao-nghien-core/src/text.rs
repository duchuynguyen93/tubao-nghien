//! What a cell's text is and how far it may reach, given widths only the window can measure.

use gridcraft_core::Value;
use gridcraft_core::region::Region;
use gridcraft_engine::display::{format_in, formula_text_in};
use gridcraft_engine::numfmt::format_general_fit_in;
use gridcraft_model::{HAlign, Workbook};

use crate::cells::PaintCell;
use crate::geometry::Viewport;
use crate::look::Rgb;

/// Space between a cell's edge and its text at 100%.
pub const PADDING: f64 = 2.5;
/// Most `#` a cell is filled with.
const MAX_HASHES: f64 = 2000.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub text: String,
    /// A colour the number format asks for; else use the look's `text_color`.
    pub color: Option<Rgb>,
    /// Numbers that don't fit show as `####` instead of spilling.
    pub numeric: bool,
}

/// The text of `cell`, `width_px` wide on screen, in a font whose digit `0` is `char_w` wide,
/// as `region` writes it.
pub fn display(wb: &Workbook, cell: &PaintCell, width_px: f64, char_w: f64, region: &'static Region) -> Shown {
    if let Some(formula) = &cell.formula {
        // `formula_text_in` takes the text without its `=`.
        let text = formula.strip_prefix('=').map_or_else(|| formula.to_string(), |f| format!("={}", formula_text_in(f, region)));
        return Shown { text: one_line(cell, text), color: None, numeric: false };
    }
    if cell.hide_zero {
        return Shown::default();
    }
    let mut code = cell.look.num_fmt.as_str();
    // There are no checkboxes to draw yet, so their value shows as it is.
    if code == "checkbox" {
        code = "General";
    }
    if code == "General"
        && let Value::Number(n) = cell.value
    {
        let max_chars = ((width_px - 4.0) / char_w.max(1.0)).floor().max(1.0) as usize;
        let text = format_general_fit_in(n, max_chars.min(11), region).unwrap_or_else(|| "#".repeat(max_chars));
        return Shown { text, color: None, numeric: true };
    }
    let formatted = format_in(&cell.value, code, wb, region);
    let mut text = formatted.text;
    if let Some((_, at)) = formatted.fill
        && text.is_char_boundary(at)
    {
        text.insert(at, ' ');
    }
    let color = formatted.color.map(|c| c.rgb().unwrap_or([0, 0, 0]));
    Shown { text: one_line(cell, text), color, numeric: formatted.numeric }
}

/// Without wrapping, line breaks are ignored.
fn one_line(cell: &PaintCell, text: String) -> String {
    if cell.look.wrap || !text.contains(['\n', '\r']) { text } else { text.replace(['\n', '\r'], "") }
}

/// The first and last column a text `text_width` wide is drawn over.
pub fn overflow(cell: &PaintCell, shown: &Shown, text_width: f64, view: &Viewport) -> (u32, u32) {
    let col = cell.cell.col;
    let width = view.col_width(col);
    let padding = PADDING * view.zoom;
    let stays = !cell.area.is_single()
        || cell.look.wrap
        || shown.numeric
        || shown.text.is_empty()
        || (cell.formula.is_none() && matches!(cell.value, Value::Number(_)))
        || text_width <= width - 2.0 * padding;
    if stays {
        return (col, col);
    }
    // How much room the text wants beyond the cell, on each side it can grow.
    let extra = text_width + 2.0 * padding - width;
    let (left, right) = match cell.h {
        HAlign::Left | HAlign::Justify => (0.0, extra),
        HAlign::Right => (extra, 0.0),
        // Centring across a selection isn't done yet: at least the text isn't cut off.
        HAlign::Center | HAlign::CenterAcross => (extra / 2.0, extra / 2.0),
        _ => (0.0, 0.0),
    };
    let (mut first, mut last) = (col, col);
    let mut reach = 0.0;
    while reach < right && last < cell.room.1 {
        last += 1;
        reach += view.col_width(last);
    }
    let mut reach = 0.0;
    while reach < left && first > cell.room.0 {
        first -= 1;
        reach += view.col_width(first);
    }
    (first, last)
}

/// `####` filling `width` with a `#` that is `hash_width` wide.
pub fn hashes(width: f64, hash_width: f64) -> String {
    let count = (width / hash_width).floor().clamp(1.0, MAX_HASHES);
    "#".repeat(if count.is_nan() { 1 } else { count as usize })
}
