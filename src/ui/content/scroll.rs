//! Scroll position of a view, in points. The views place their visible
//! items themselves: millions of points down, `Pixels` (f32) are too coarse.

use super::geo::Rect;
use crate::ui::theme;
use gpui_kit::component::scroll::ScrollbarHandle;
use gpui_kit::{point, px, size, Bounds, Pixels, Point, Size};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct State {
    /// Top left corner of what is visible.
    at: (f64, f64),
    /// Size of what is visible.
    view: (f64, f64),
    content: (f64, f64),
    /// On screen.
    bounds: Bounds<Pixels>,
}

impl State {
    fn clamp(&mut self) {
        self.at.0 = self.at.0.min(self.content.0 - self.view.0).max(0.0);
        self.at.1 = self.at.1.min(self.content.1 - self.view.1).max(0.0);
    }
}

#[derive(Clone, Default)]
pub struct Scroll(Rc<RefCell<State>>);

fn k() -> f64 {
    theme::scale() as f64
}

impl Scroll {
    /// Sizes of this frame. The position is kept on whole pixels of the
    /// screen (`ppp` per point): the text stays sharp.
    pub fn layout(&self, view: (f64, f64), content: (f64, f64), ppp: f64) {
        let mut s = self.0.borrow_mut();
        s.view = view;
        s.content = content;
        s.clamp();
        s.at = ((s.at.0 * ppp).round() / ppp, (s.at.1 * ppp).round() / ppp);
    }

    pub fn set_bounds(&self, b: Bounds<Pixels>) {
        self.0.borrow_mut().bounds = b;
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        self.0.borrow().bounds
    }

    pub fn at(&self) -> (f64, f64) {
        self.0.borrow().at
    }

    pub fn visible(&self) -> Rect {
        let s = self.0.borrow();
        Rect::new(s.at.0, s.at.1, s.view.0, s.view.1)
    }

    pub fn reset(&self) {
        self.0.borrow_mut().at = (0.0, 0.0);
    }

    /// Returns whether it moved.
    pub fn by(&self, dx: f64, dy: f64) -> bool {
        let mut s = self.0.borrow_mut();
        let old = s.at;
        s.at = (old.0 + dx, old.1 + dy);
        s.clamp();
        s.at != old
    }

    /// Shows `r`, moving as little as possible.
    pub fn reveal(&self, r: Rect) {
        let mut s = self.0.borrow_mut();
        let to = |at: f64, view: f64, a: f64, b: f64| at.max(b - view).min(a);
        s.at = (to(s.at.0, s.view.0, r.x0, r.x1), to(s.at.1, s.view.1, r.y0, r.y1));
        s.clamp();
    }

    /// Point of the content at this place of the window.
    pub fn content_point(&self, p: Point<Pixels>) -> (f64, f64) {
        let s = self.0.borrow();
        let rel = p - s.bounds.origin;
        (f64::from(rel.x) / k() + s.at.0, f64::from(rel.y) / k() + s.at.1)
    }
}

impl ScrollbarHandle for Scroll {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.bounds()
    }

    fn offset(&self) -> Point<Pixels> {
        let (x, y) = self.at();
        point(px((-x * k()) as f32), px((-y * k()) as f32))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let mut s = self.0.borrow_mut();
        s.at = (-f64::from(offset.x) / k(), -f64::from(offset.y) / k());
        s.clamp();
    }

    fn content_size(&self) -> Size<Pixels> {
        let (w, h) = self.0.borrow().content;
        size(px((w * k()) as f32), px((h * k()) as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_as_little_as_possible() {
        let s = Scroll::default();
        s.layout((100.0, 200.0), (100.0, 1000.0), 1.0);
        s.reveal(Rect::new(0.0, 50.0, 100.0, 20.0));
        assert_eq!(s.at(), (0.0, 0.0));
        s.reveal(Rect::new(0.0, 500.0, 100.0, 20.0));
        assert_eq!(s.at(), (0.0, 320.0));
        s.reveal(Rect::new(0.0, 300.0, 100.0, 20.0));
        assert_eq!(s.at(), (0.0, 300.0));
        assert!(s.by(0.0, 5000.0));
        assert!(!s.by(10.0, 10.0));
        assert_eq!(s.at(), (0.0, 800.0));
        // The folder got shorter.
        s.layout((100.0, 200.0), (100.0, 150.0), 1.0);
        assert_eq!(s.at(), (0.0, 0.0));
    }
}
