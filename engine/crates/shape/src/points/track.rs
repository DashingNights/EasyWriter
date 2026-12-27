use std::collections::BTreeSet;

use ew_doc::shape::{Geometry, LineOrder, MAX_SEGMENTS, MAX_VERTICES, Network, Shape, line_order};

use super::fingerprint::fingerprint;
use super::picked::Picked;
use crate::edit::{self, Applied, Refusal};
use crate::lift;
use crate::network_edit::{Moved, NetworkEdit};

/// What [`apply_all`] gives: the result, and where the parts it was told to keep and the parts it made are in the
/// numbering of `lift(applied.shape)` at the new size.
#[derive(Clone, Debug, PartialEq)]
pub struct Tracked {
    pub applied: Applied,
    /// `keep`'s parts that are left, in the new numbering.
    pub kept: Picked,
    /// The vertices and segments the edits made and did not delete, in the new numbering; never a handle.
    pub made: Picked,
    /// The fingerprint of the result's lift at its new size.
    pub after: u64,
}

/// Changes `shape`, whose own size is `w` × `h` points, by `edits` as one step, or says why it cannot; a refusal of
/// any edit refuses them all.
///
/// The shape is lifted once. Each edit names parts in the numbering the edits before it left and places points in the
/// lift's own space, and the frame is fitted once after the last. `keep` is in the numbering of `lift(shape, w, h)`,
/// and an index past that lift's counts is dropped.
pub fn apply_all(
    shape: &Shape,
    w: f32,
    h: f32,
    edits: &[NetworkEdit],
    keep: &Picked,
) -> Result<Tracked, Refusal> {
    let mut out = shape.clone();
    let mut moved = Vec::new();
    let (frame, lifted) = edit::points(&mut out, w, h, edits, &mut moved)?;
    let Geometry::Network(net) = &out.geometry else {
        unreachable!("a point edit stores a network");
    };
    if net.vertices.len() > MAX_VERTICES || net.segments.len() > MAX_SEGMENTS {
        return Err(Refusal::TooMany);
    }
    let (kept, made) = followed(net, keep, &moved);
    let (kept, made) = match line_order(net) {
        Some(order) => (in_lines(&kept, &order), in_lines(&made, &order)),
        None => (kept, made),
    };
    let [nw, nh] = frame.map_or([w, h], |f| [f.width() as f32, f.height() as f32]);
    let applied = Applied {
        shape: out.sanitized(),
        frame,
        lifted,
    };
    let after = fingerprint(&lift(&applied.shape, nw, nh), [nw, nh]);
    Ok(Tracked {
        applied,
        kept,
        made,
        after,
    })
}

/// `keep` and the made parts through every edit's `Moved`, in the numbering of `net`, the network after the last.
fn followed(net: &Network, keep: &Picked, moved: &[Moved]) -> (Picked, Picked) {
    let counts = |i: usize| {
        moved.get(i).map_or(
            [net.vertices.len() as u32, net.segments.len() as u32],
            |m| m.before,
        )
    };
    let [vertices, segments] = counts(0);
    let mut kept = Picked {
        vertices: keep.vertices.range(..vertices).copied().collect(),
        segments: keep.segments.range(..segments).copied().collect(),
        handle: keep.handle.filter(|(s, _)| *s < segments),
    };
    let mut made = Picked::default();
    for (i, m) in moved.iter().enumerate() {
        kept = through(&kept, m);
        made = through(&made, m);
        let [v_after, s_after] = counts(i + 1);
        made.vertices.extend(m.before[0]..v_after);
        made.segments.extend(m.before[1]..s_after);
    }
    (kept, made)
}

/// `p`'s parts where one edit put them.
fn through(p: &Picked, m: &Moved) -> Picked {
    let index = |list: &[Option<u32>], i: u32| {
        if list.is_empty() {
            Some(i)
        } else {
            list[i as usize]
        }
    };
    let handle = p
        .handle
        .and_then(|end| match m.ends.iter().find(|(from, _)| *from == end) {
            Some((_, to)) => to.and_then(|(s, side)| {
                let s = if s < m.before[1] {
                    index(&m.segments, s)?
                } else {
                    s
                };
                Some((s, side))
            }),
            None => index(&m.segments, end.0).map(|s| (s, end.1)),
        });
    Picked {
        vertices: mapped(&p.vertices, |v| index(&m.vertices, v)),
        segments: mapped(&p.segments, |s| index(&m.segments, s)),
        handle,
    }
}

/// `p`'s parts in the lift of the `Lines` a network is stored as, by `order`; a part the lift has not leaves.
fn in_lines(p: &Picked, order: &LineOrder) -> Picked {
    let segment = |s: u32| order.segments[s as usize];
    Picked {
        vertices: mapped(&p.vertices, |v| Some(order.vertices[v as usize])),
        segments: mapped(&p.segments, segment),
        handle: p.handle.and_then(|(s, side)| segment(s).map(|s| (s, side))),
    }
}

fn mapped(set: &BTreeSet<u32>, to: impl Fn(u32) -> Option<u32>) -> BTreeSet<u32> {
    set.iter().filter_map(|i| to(*i)).collect()
}
