//! The engine half of editing a network's points: the point selection, a fingerprint of a network, a batch of network
//! edits that says where every kept and every new part ends up, the hit test, the box and lasso pick, the outline's
//! straight pieces for the marks, and the paths of a network. It takes a network, a place and a target size, and names
//! no product's types.

mod chords;
mod curve;
mod fingerprint;
mod hit;
mod inside;
mod paths;
mod picked;
mod track;

pub use chords::{Chord, chords};
pub use fingerprint::fingerprint;
pub use hit::{HitWork, PointHit, hit, hit_measured};
pub use inside::inside;
pub use paths::paths;
pub use picked::Picked;
pub use track::{Tracked, apply_all};
