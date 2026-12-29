//! Where the items of a view are. Everything is in points, in the
//! coordinates of the whole content (not only what is visible).

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x0: x, y0: y, x1: x + w, y1: y + h }
    }

    /// From two opposite corners.
    pub fn between(a: (f64, f64), b: (f64, f64)) -> Rect {
        Rect { x0: a.0.min(b.0), y0: a.1.min(b.1), x1: a.0.max(b.0), y1: a.1.max(b.1) }
    }

    pub fn shrink(self, d: f64) -> Rect {
        Rect { x0: self.x0 + d, y0: self.y0 + d, x1: self.x1 - d, y1: self.y1 - d }
    }

    pub fn moved(self, dx: f64, dy: f64) -> Rect {
        Rect { x0: self.x0 + dx, y0: self.y0 + dy, x1: self.x1 + dx, y1: self.y1 + dy }
    }

    pub fn w(self) -> f64 {
        self.x1 - self.x0
    }

    pub fn h(self) -> f64 {
        self.y1 - self.y0
    }

    pub fn contains(self, (x, y): (f64, f64)) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Geo {
    /// `left`: free gutter before the rows; `right`: end of the rows.
    Rows { top: f64, row_h: f64, left: f64, right: f64 },
    Grid { pad: (f64, f64), cell: (f64, f64), cols: usize },
    /// Top to bottom, then left to right.
    Columns { pad: (f64, f64), col_w: f64, row_h: f64, rows: usize },
}

/// Cells of size `step` (the first at `pad`) touched by `from..=to`.
fn cells(from: f64, to: f64, pad: f64, step: f64, n: usize) -> std::ops::Range<usize> {
    let last = ((to - pad) / step).floor();
    if last < 0.0 || n == 0 {
        return 0..0;
    }
    let first = ((from - pad) / step).floor().max(0.0) as usize;
    first..(last as usize).min(n - 1) + 1
}

impl Geo {
    /// Cell of the item at this position of the view.
    pub fn cell(&self, pos: usize) -> Rect {
        match *self {
            Geo::Rows { top, row_h, left, right } => Rect::new(left, top + pos as f64 * row_h, right - left, row_h),
            Geo::Grid { pad, cell, cols } => Rect::new(pad.0 + (pos % cols) as f64 * cell.0, pad.1 + (pos / cols) as f64 * cell.1, cell.0, cell.1),
            Geo::Columns { pad, col_w, row_h, rows } => Rect::new(pad.0 + (pos / rows) as f64 * col_w, pad.1 + (pos % rows) as f64 * row_h, col_w - 8.0, row_h),
        }
    }

    /// What reacts to the pointer in the cell.
    pub fn item(&self, pos: usize) -> Rect {
        match self {
            Geo::Grid { .. } => self.cell(pos).shrink(3.0),
            _ => self.cell(pos),
        }
    }

    /// Positions of the cells touching `r`, among `n` items.
    pub fn hits(&self, r: Rect, n: usize) -> Vec<usize> {
        let mut v = Vec::new();
        match *self {
            Geo::Rows { top, row_h, left, right } => {
                // Nothing in the free space left and right of the rows.
                if r.x0 <= right && r.x1 >= left {
                    v.extend(cells(r.y0, r.y1, top, row_h, n));
                }
            }
            Geo::Grid { pad, cell, cols } => {
                for row in cells(r.y0, r.y1, pad.1, cell.1, n.div_ceil(cols)) {
                    v.extend(cells(r.x0, r.x1, pad.0, cell.0, cols).map(|col| row * cols + col).filter(|p| *p < n));
                }
            }
            Geo::Columns { pad, col_w, row_h, rows } => {
                for col in cells(r.x0, r.x1, pad.0, col_w, n.div_ceil(rows)) {
                    v.extend(cells(r.y0, r.y1, pad.1, row_h, rows).map(|row| col * rows + row).filter(|p| *p < n));
                }
            }
        }
        v
    }

    /// Position of the item under a point.
    pub fn at(&self, p: (f64, f64), n: usize) -> Option<usize> {
        self.hits(Rect::between(p, p), n).into_iter().find(|pos| self.item(*pos).contains(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows() {
        let g = Geo::Rows { top: 34.0, row_h: 32.0, left: 16.0, right: 700.0 };
        assert_eq!(g.at((20.0, 34.0), 3), Some(0));
        assert_eq!(g.at((20.0, 97.0), 3), Some(1));
        assert_eq!(g.at((20.0, 33.0), 3), None); // header
        assert_eq!(g.at((10.0, 40.0), 3), None); // margin
        assert_eq!(g.at((20.0, 140.0), 3), None); // below
        assert_eq!(g.hits(Rect::between((0.0, 200.0), (300.0, 70.0)), 3), [1, 2]);
        assert!(g.hits(Rect::between((0.0, 200.0), (15.0, 0.0)), 3).is_empty());
        assert!(g.hits(Rect::between((0.0, 0.0), (300.0, 20.0)), 3).is_empty());
        // Far down a huge folder.
        assert_eq!(g.at((20.0, 34.0 + 32.0 * 199_999.0 + 0.5), 200_000), Some(199_999));
    }

    #[test]
    fn grid() {
        let g = Geo::Grid { pad: (16.0, 10.0), cell: (100.0, 50.0), cols: 3 };
        assert_eq!(g.at((130.0, 70.0), 5), Some(4));
        assert_eq!(g.at((230.0, 70.0), 5), None); // no sixth item
        assert_eq!(g.at((117.0, 30.0), 5), None); // between two items
        assert_eq!(g.hits(Rect::between((20.0, 20.0), (130.0, 1000.0)), 5), [0, 1, 3, 4]);
        assert!(g.hits(Rect::between((-50.0, -50.0), (10.0, 5.0)), 5).is_empty());
    }

    #[test]
    fn columns() {
        let g = Geo::Columns { pad: (16.0, 10.0), col_w: 280.0, row_h: 28.0, rows: 4 };
        assert_eq!(g.at((300.0, 40.0), 6), Some(5));
        assert_eq!(g.at((300.0, 70.0), 6), None);
        assert_eq!(g.at((291.0, 15.0), 6), None); // between two columns
        assert_eq!(g.hits(Rect::between((20.0, 0.0), (300.0, 40.0)), 6), [0, 1, 4, 5]);
    }
}
