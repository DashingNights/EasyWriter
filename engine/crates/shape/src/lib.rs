//! A shape and its own size as curves (docs/plans/shapes/design.md, "Geometry"): the DrawingML preset engine, Super's
//! generators, the figure of every native kind, corner rounding, line ends, the lift to a vector network, flattening,
//! bounds and distance, and the one pool of edits every product changes a shape through. It draws nothing.
//!
//! Every function takes the shape's own size, never the rectangle a group stretched it into: a reader makes the outline
//! at the own size and maps it into the drawn rectangle with one scale.
//!
//! A shape comes here through `Shape::sanitized`, so its counts, shares and lengths are in range and are not checked
//! again.

mod corner;
mod edit;
mod end;
mod generator;
mod kind;
mod lift;
mod measure;
mod network_edit;
mod outline;
pub mod points;
mod preset;
mod role;
mod subpath;

pub use corner::corner_radius;
pub use edit::{Applied, CornersPatch, Placement, Refusal, ShapeEdit, StrokePatch, apply, placed};
pub use end::head;
pub use kind::{as_generator, as_preset, kind_bleed, kind_path, native_kind};
/// The curve types of [`Outline`]'s paths, for a crate that reads them without depending on kurbo itself.
pub use kurbo;
pub use lift::{lift, region_network};
pub use measure::{bounds, distance, flatten};
pub use network_edit::{Insertion, NetworkEdit, Side};
pub use outline::{End, Outline, Part, PartFill, outline};
pub use preset::{arc_cubics, bezier, is_preset, legacy_freeform};
pub use role::{Role, fits};
