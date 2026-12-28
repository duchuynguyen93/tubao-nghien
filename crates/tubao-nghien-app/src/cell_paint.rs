//! The cells of one pane: fills, text and borders, in that order over the gridlines.

use gpui_kit::{
    App, Bounds, Hsla, Pixels, ShapedLine, SharedString, StrikethroughStyle, TextAlign, TextRun, UnderlineStyle, WrappedLine, px, rgb, size,
};
use gridcraft_core::region::Region;
use gridcraft_core::{CellRef, RangeRef};
use gridcraft_model::{HAlign, VAlign, Workbook};
use tubao_nghien_core::cells::{PADDING, PaintCell, Shown, Side, Underline, display, hashes, overflow};
use tubao_nghien_core::geometry::{Pane, Rect, Viewport};

use crate::borders::{border, colour};
use crate::canvas::{Canvas, near, with_lines};
use crate::text::{Fonts, Keep, cut};

/// Width of one step of indent at 100%.
const INDENT: f32 = 9.0;
/// The narrowest glyph worth counting on, as a share of the digit `0`: how many characters could
/// possibly be seen is judged by it.
const NARROW: f32 = 0.25;
/// Most characters ever shaped for one cell.
const MAX_CHARS: usize = 8192;

enum Glyphs {
    Line(Box<ShapedLine>),
    Wrapped(Vec<WrappedLine>),
}

/// A cell's text, shaped and placed.
struct Laid {
    glyphs: Glyphs,
    /// Top left of the first line, or of the wrapping box.
    x: f32,
    y: f32,
    line_height: f32,
    align: TextAlign,
    wrap_width: f32,
    clip: Rect,
    /// Double underline: the line's width and colour.
    double: Option<(f32, f32, Hsla)>,
    /// First and last column the text runs over.
    across: (CellRef, u32),
}

/// What laying out a cell needs to know about where it is.
pub(crate) struct Place<'a> {
    pub view: &'a Viewport,
    pub pane: &'a Pane,
    pub wb: &'a Workbook,
    pub region: &'static Region,
}

/// Everything about one cell's text that shaping depends on.
struct Style<'a> {
    cell: &'a PaintCell,
    area: Rect,
    zoom: f32,
    size: f32,
    padding: f32,
    indent: f32,
    run: TextRun,
    zero: f32,
    hash: f32,
}

impl<'a> Style<'a> {
    fn new(place: &Place<'_>, cell: &'a PaintCell, fonts: &mut Fonts, canvas: &Canvas<'_>) -> Style<'a> {
        let zoom = place.view.zoom as f32;
        let look = &cell.look.font;
        let size = (look.size * 96.0 / 72.0 * zoom).max(1.0);
        let font = fonts.font(&look.name, look.bold, look.italic);
        let digits = fonts.digits(&font, size, canvas.window);
        let color = colour(cell.look.text_color);
        let run = TextRun { len: 0, font, color, background_color: None, underline: None, strikethrough: None };
        let padding = PADDING as f32 * zoom;
        let indent = f32::from(cell.look.indent) * INDENT * zoom;
        Style { cell, area: place.view.rect_of(cell.area, place.pane), zoom, size, padding, indent, run, zero: digits.zero, hash: digits.hash }
    }

    fn run_for(&self, len: usize) -> TextRun {
        let mut run = self.run.clone();
        run.len = len;
        let thickness = px(self.zoom.max(1.0).floor());
        let font = &self.cell.look.font;
        if font.underline == Underline::Single {
            run.underline = Some(UnderlineStyle { thickness, color: Some(run.color), wavy: false });
        }
        if font.strike {
            run.strikethrough = Some(StrikethroughStyle { thickness, color: Some(run.color) });
        }
        run
    }

    fn shape(&self, text: SharedString, canvas: &Canvas<'_>) -> ShapedLine {
        let run = self.run_for(text.len());
        canvas.window.text_system().shape_line(text, px(self.size), &[run], None)
    }

    /// Where the text's box starts, for a box `height` tall.
    fn top(&self, height: f32, keep_top: bool) -> f32 {
        let y = match self.cell.look.v {
            VAlign::Top => self.area.top + self.zoom,
            VAlign::Center | VAlign::Justify | VAlign::Distributed => (self.area.top + self.area.bottom - height) / 2.0,
            VAlign::Bottom => self.area.bottom - height,
        };
        if keep_top { y.max(self.area.top) } else { y }
    }

    fn align(&self) -> TextAlign {
        match self.cell.h {
            HAlign::Right => TextAlign::Right,
            HAlign::Center | HAlign::CenterAcross | HAlign::Distributed => TextAlign::Center,
            _ => TextAlign::Left,
        }
    }

    fn keep(&self) -> Keep {
        match self.align() {
            TextAlign::Left => Keep::Start,
            TextAlign::Center => Keep::Middle,
            TextAlign::Right => Keep::End,
        }
    }
}

/// Text in one line, spilling into empty neighbours or turned into `####`.
fn single_line(place: &Place<'_>, style: &Style<'_>, shown: &Shown, canvas: &Canvas<'_>) -> Laid {
    let (area, padding) = (style.area, style.padding);
    // By the whole grid, not the pane: a merged area across the freeze must cut the same in both.
    let seen = place.view.width as f32;
    let chars = ((2.0 * seen / (style.zero * NARROW)) as usize).min(MAX_CHARS);
    let mut shaped = style.shape(cut(&shown.text, chars, 1, style.keep()).into_owned().into(), canvas);
    let inside = area.width() - 2.0 * padding - style.indent;
    if shown.numeric && f32::from(shaped.width()) > inside {
        shaped = style.shape(hashes(f64::from(area.width() - 2.0 * padding), f64::from(style.hash)).into(), canvas);
    }
    let width = f32::from(shaped.width());
    let cell = style.cell.cell;
    let (first, last) = overflow(style.cell, shown, f64::from(width + style.indent), place.view);
    let mut clip = area;
    if (first, last) != (cell.col, cell.col) {
        let reach = place.view.rect_of(RangeRef::new(CellRef::new(cell.row, first), CellRef::new(cell.row, last)), place.pane);
        (clip.left, clip.right) = (reach.left, reach.right);
    }
    let x = match style.align() {
        TextAlign::Right => area.right - padding - style.indent - width,
        TextAlign::Center => (area.left + area.right - width) / 2.0,
        TextAlign::Left => area.left + padding + style.indent,
    };
    let line_height = (style.size * 1.25).round();
    let y = style.top(line_height, true);
    let double = (style.cell.look.font.underline == Underline::Double).then(|| {
        let baseline = y + (line_height + f32::from(shaped.ascent) - f32::from(shaped.descent)) / 2.0;
        (baseline, width, style.run.color)
    });
    let across = (CellRef::new(cell.row, first), last);
    Laid { glyphs: Glyphs::Line(Box::new(shaped)), x, y, line_height, align: TextAlign::Left, wrap_width: width, clip, double, across }
}

/// Text wrapped inside its cell.
fn wrapped(style: &Style<'_>, shown: &Shown, canvas: &Canvas<'_>) -> Option<Laid> {
    let area = style.area;
    let line_height = (style.size * 1.25).round();
    let wrap_width = (area.width() - 2.0 * style.padding - style.indent).max(4.0);
    // A cell taller than any window shows no more lines than a window holds.
    let rows = ((area.height().min(4000.0) / line_height).ceil() as usize).max(1) + 1;
    let chars = (rows * ((wrap_width / (style.zero * NARROW)) as usize + 1)).min(MAX_CHARS);
    let keep = match style.cell.look.v {
        VAlign::Top => Keep::Start,
        VAlign::Bottom => Keep::End,
        _ => Keep::Middle,
    };
    let text = shown.text.replace('\r', "");
    let text: SharedString = cut(&text, chars, rows, keep).into_owned().into();
    let run = style.run_for(text.len());
    let lines = canvas.window.text_system().shape_text(text, px(style.size), &[run], Some(px(wrap_width)), None).ok()?;
    let count: usize = lines.iter().map(|l| l.wrap_boundaries.len() + 1).sum();
    let height = count as f32 * line_height;
    let y = style.top(height, false);
    let mut clip = area;
    // Text read from the top shows whole lines only.
    if style.cell.look.v == VAlign::Top && y + height > area.bottom {
        clip.bottom = y + ((area.bottom - y) / line_height + 0.05).floor().max(0.0) * line_height;
    }
    let x = area.left + style.padding + if style.align() == TextAlign::Left { style.indent } else { 0.0 };
    let across = (style.cell.cell, style.cell.cell.col);
    let glyphs = Glyphs::Wrapped(lines.into_iter().collect());
    Some(Laid { glyphs, x, y, line_height, align: style.align(), wrap_width, clip, double: None, across })
}

fn lay(place: &Place<'_>, cell: &PaintCell, fonts: &mut Fonts, canvas: &Canvas<'_>) -> Option<Laid> {
    if cell.value.is_empty() && cell.formula.is_none() {
        return None;
    }
    let style = Style::new(place, cell, fonts, canvas);
    if style.area.width() <= 0.0 || style.area.height() <= 0.0 {
        return None;
    }
    let shown = display(place.wb, cell, f64::from(style.area.width()), f64::from(style.zero), place.region);
    if shown.text.is_empty() {
        return None;
    }
    let mut style = style;
    if let Some(rgb) = shown.color {
        style.run.color = colour(rgb);
    }
    if cell.look.wrap && !shown.numeric { wrapped(&style, &shown, canvas) } else { Some(single_line(place, &style, &shown, canvas)) }
}

/// Text running into empty cells hides the gridlines it crosses. Fills painted afterwards cover
/// these strips again.
fn hide_crossed_lines(canvas: &mut Canvas<'_>, pane: &Pane, laid: &Laid) {
    let (first, last) = laid.across;
    if first.col == last {
        return;
    }
    let Some(row) = pane.rows.iter().find(|r| r.index == first.row) else { return };
    let bottom = canvas.hair(row.end);
    let from = pane.cols.partition_point(|c| c.index < first.col);
    for col in pane.cols.iter().skip(from).take_while(|c| c.index < last) {
        let x = canvas.hair(col.end);
        canvas.fill(Rect { left: x, top: row.start, right: x + 1.0, bottom }, rgb(0xffffff));
    }
}

fn fill_cell(canvas: &mut Canvas<'_>, place: &Place<'_>, cell: &PaintCell) {
    let merged = !cell.area.is_single();
    if cell.outside || (cell.look.fill.is_none() && !merged) {
        return;
    }
    let area = near(place.pane, place.view.rect_of(cell.area, place.pane));
    let (right, bottom) = (canvas.snap(area.right), canvas.snap(area.bottom));
    match cell.look.fill {
        // A fill hides the gridlines on all four sides.
        Some(rgb) => {
            let r = Rect { left: canvas.hair(area.left), top: canvas.hair(area.top), right, bottom };
            canvas.fill(r, colour(rgb));
        }
        // A merged area hides the ones inside it.
        None => {
            let r = Rect { left: canvas.snap(area.left), top: canvas.snap(area.top), right: right - 1.0, bottom: bottom - 1.0 };
            canvas.fill(r, rgb(0xffffff));
        }
    }
}

fn paint_text(canvas: &mut Canvas<'_>, laid: &Laid, cx: &mut App) {
    canvas.clipped(laid.clip, |canvas| {
        let line_height = px(laid.line_height);
        match &laid.glyphs {
            Glyphs::Line(line) => {
                let at = canvas.at(laid.x, laid.y);
                line.paint(at, line_height, TextAlign::Left, None, canvas.window, cx).ok();
            }
            Glyphs::Wrapped(lines) => {
                let mut y = laid.y;
                for wrapped in lines {
                    let height: Pixels = wrapped.size(line_height).height;
                    let at = canvas.at(laid.x, y);
                    let bounds = Bounds::new(at, size(px(laid.wrap_width), height));
                    wrapped.paint(at, line_height, laid.align, Some(bounds), canvas.window, cx).ok();
                    y += f32::from(height);
                }
            }
        }
        if let Some((baseline, width, color)) = laid.double {
            for below in [1.5, 3.5] {
                canvas.fill(Rect { left: laid.x, top: baseline + below, right: laid.x + width, bottom: baseline + below + 1.0 }, color);
            }
        }
    });
}

fn outline(canvas: &mut Canvas<'_>, place: &Place<'_>, cell: &PaintCell) {
    if cell.outside {
        return;
    }
    let (view, pane) = (place.view, place.pane);
    let area = near(pane, view.rect_of(cell.area, pane));
    if cell.area.is_single() {
        let b = cell.look.borders;
        for (side, line) in [(Side::Top, b.top), (Side::Bottom, b.bottom), (Side::Left, b.left), (Side::Right, b.right)] {
            if let Some(line) = line {
                border(canvas, side, area, line, pane.rect);
            }
        }
        return;
    }
    for edge in &cell.edges {
        // The piece of the outline beside one row or column.
        let mut piece = area;
        if matches!(edge.side, Side::Top | Side::Bottom) {
            let col = view.rect_of(RangeRef::cell(CellRef::new(cell.area.start.row, edge.line)), pane);
            (piece.left, piece.right) = (col.left, col.right);
        } else {
            let row = view.rect_of(RangeRef::cell(CellRef::new(edge.line, cell.area.start.col)), pane);
            (piece.top, piece.bottom) = (row.top, row.bottom);
        }
        border(canvas, edge.side, piece, edge.border, pane.rect);
    }
}

/// Paints `cells` into `place.pane`, whose gridlines are already there.
pub(crate) fn cells(canvas: &mut Canvas<'_>, place: &Place<'_>, cells: &[PaintCell], fonts: &mut Fonts, cx: &mut App) {
    let laid: Vec<Laid> = cells.iter().filter_map(|c| lay(place, c, fonts, canvas)).collect();
    canvas.clipped(with_lines(place.pane.rect, 1.0), |canvas| {
        for text in &laid {
            hide_crossed_lines(canvas, place.pane, text);
        }
        for cell in cells {
            fill_cell(canvas, place, cell);
        }
    });
    canvas.clipped(place.pane.rect, |canvas| {
        for text in &laid {
            paint_text(canvas, text, cx);
        }
    });
    canvas.clipped(with_lines(place.pane.rect, 2.0), |canvas| {
        for cell in cells {
            outline(canvas, place, cell);
        }
    });
}
