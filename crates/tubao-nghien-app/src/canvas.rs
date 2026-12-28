//! Filling rectangles given in grid coordinates: pixels from the grid's top left corner.

use gpui_kit::{Bounds, ContentMask, Hsla, Pixels, Point, Window, fill, point, px, size};
use tubao_nghien_core::geometry::{Pane, Rect};

/// The window being painted, with the grid's origin.
pub(crate) struct Canvas<'a> {
    pub origin: Point<Pixels>,
    pub window: &'a mut Window,
}

impl Canvas<'_> {
    pub fn bounds(&self, r: Rect) -> Bounds<Pixels> {
        Bounds::new(self.at(r.left, r.top), size(px(r.width().max(0.0)), px(r.height().max(0.0))))
    }

    /// The window position of a grid position.
    pub fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        self.origin + point(px(x), px(y))
    }

    pub fn fill(&mut self, r: Rect, color: impl Into<Hsla>) {
        if r.right > r.left && r.bottom > r.top {
            let bounds = self.bounds(r);
            self.window.paint_quad(fill(bounds, color.into()));
        }
    }

    pub fn clipped<R>(&mut self, r: Rect, f: impl FnOnce(&mut Canvas<'_>) -> R) -> R {
        let mask = ContentMask { bounds: self.bounds(r) };
        let origin = self.origin;
        self.window.with_content_mask(Some(mask), |window| f(&mut Canvas { origin, window }))
    }

    /// `end` moved to a device pixel.
    pub fn snap(&self, end: f32) -> f32 {
        f32::from(self.window.pixel_snap(px(end)))
    }

    /// Where the one pixel line just before `end` starts.
    pub fn hair(&self, end: f32) -> f32 {
        self.snap(end) - 1.0
    }
}

/// `r` without what is far outside `pane`: whole rows and columns are millions of pixels long.
pub(crate) fn near(pane: &Pane, r: Rect) -> Rect {
    let far = 8.0;
    Rect {
        left: r.left.max(pane.rect.left - far),
        top: r.top.max(pane.rect.top - far),
        right: r.right.min(pane.rect.right + far),
        bottom: r.bottom.min(pane.rect.bottom + far),
    }
}

/// `r` grown by `by` to the left and upwards, where the lines of its first cells are.
pub(crate) fn with_lines(r: Rect, by: f32) -> Rect {
    Rect { left: r.left - by, top: r.top - by, ..r }
}
