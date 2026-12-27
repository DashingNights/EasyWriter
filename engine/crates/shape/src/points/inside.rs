use std::collections::BTreeSet;

use ew_doc::shape::Network;

use super::picked::Picked;

/// The vertices inside the closed polygon `area` (a box as its four corners, or a lasso loop) by the even-odd rule, and
/// the segments whose two ends are both inside; no handle. A point on the boundary is inside or not as the crossing
/// test gives it, and an area of fewer than three points picks nothing.
pub fn inside(net: &Network, area: &[[f32; 2]]) -> Picked {
    if area.len() < 3 {
        return Picked::default();
    }
    let within = |[x, y]: [f32; 2]| {
        let (x, y) = (f64::from(x), f64::from(y));
        let mut odd = false;
        for (i, p) in area.iter().enumerate() {
            let q = area[(i + 1) % area.len()];
            let ([px, py], [qx, qy]) = (p.map(f64::from), q.map(f64::from));
            if (py > y) != (qy > y) && x < (qx - px) * (y - py) / (qy - py) + px {
                odd = !odd;
            }
        }
        odd
    };
    let vertices: BTreeSet<u32> = (0u32..)
        .zip(&net.vertices)
        .filter(|(_, v)| within(v.at))
        .map(|(i, _)| i)
        .collect();
    let segments = (0u32..)
        .zip(&net.segments)
        .filter(|(_, s)| vertices.contains(&s.a) && vertices.contains(&s.b))
        .map(|(i, _)| i)
        .collect();
    Picked {
        vertices,
        segments,
        handle: None,
    }
}
