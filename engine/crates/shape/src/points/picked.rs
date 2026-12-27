use std::collections::BTreeSet;

use crate::network_edit::Side;

/// Parts of a network picked by index: vertices, segments and at most one handle. The indexes hold for one state of the
/// network only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    pub vertices: BTreeSet<u32>,
    pub segments: BTreeSet<u32>,
    /// A segment and the end whose tangent is the handle: `Side::A` is `ta`, at the segment's `a`.
    pub handle: Option<(u32, Side)>,
}
