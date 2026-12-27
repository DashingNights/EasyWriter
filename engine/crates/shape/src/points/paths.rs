use std::collections::BTreeMap;

use ew_doc::shape::Network;

use super::picked::Picked;

/// The connected parts of `net`, each the vertices that segments join and those segments, a vertex no segment touches
/// being a part of its own, in the order of each part's lowest vertex. This is what Split into paths makes one item of
/// each, and what its menu row counts.
pub fn paths(net: &Network) -> Vec<Picked> {
    // Each vertex's parent towards its part's root, which is the part's lowest vertex.
    let mut parent: Vec<u32> = (0..net.vertices.len() as u32).collect();
    for s in &net.segments {
        let (a, b) = (root(&mut parent, s.a), root(&mut parent, s.b));
        parent[a.max(b) as usize] = a.min(b);
    }
    let mut parts: BTreeMap<u32, Picked> = BTreeMap::new();
    for v in 0..net.vertices.len() as u32 {
        let r = root(&mut parent, v);
        parts.entry(r).or_default().vertices.insert(v);
    }
    for (i, s) in (0u32..).zip(&net.segments) {
        let r = root(&mut parent, s.a);
        parts.entry(r).or_default().segments.insert(i);
    }
    parts.into_values().collect()
}

fn root(parent: &mut [u32], mut v: u32) -> u32 {
    while parent[v as usize] != v {
        let up = parent[parent[v as usize] as usize];
        parent[v as usize] = up;
        v = up;
    }
    v
}
