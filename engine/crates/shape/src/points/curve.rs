use ew_doc::shape::{Network, Segment};
use kurbo::{Point, Rect, Vec2};

pub(super) fn point([x, y]: [f32; 2]) -> Point {
    Point::new(f64::from(x), f64::from(y))
}

pub(super) fn vec([x, y]: [f32; 2]) -> Vec2 {
    Vec2::new(f64::from(x), f64::from(y))
}

/// A segment's cubic: `a`, `a + ta`, `b + tb` and `b`.
pub(super) fn controls(net: &Network, s: &Segment) -> [Point; 4] {
    let (a, b) = (
        point(net.vertices[s.a as usize].at),
        point(net.vertices[s.b as usize].at),
    );
    [a, a + vec(s.ta), b + vec(s.tb), b]
}

/// Both tangents zero, which draws the segment as a line.
pub(super) fn straight(s: &Segment) -> bool {
    s.ta == [0.0, 0.0] && s.tb == [0.0, 0.0]
}

pub(super) fn control_box(&[a, c1, c2, b]: &[Point; 4]) -> Rect {
    Rect::from_points(a, b).union_pt(c1).union_pt(c2)
}
