//! What holds a shape's stroke, and which edits that holder can use. A product names the role; the role never names the
//! product.

use crate::edit::{Refusal, ShapeEdit, StrokePatch};

/// What holds the stroke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A shape: it takes every edit.
    Shape,
    /// A line whose outline its route makes: it takes its stroke's paints and width, dash, cap, join and mitre.
    Routed,
    /// A picture's outline: it takes one opaque colour, a width and a dash.
    PictureFrame,
}

/// Whether `role`'s holder can use `edit`.
pub fn fits(role: Role, edit: &ShapeEdit) -> Result<(), Refusal> {
    let refusal = match role {
        Role::Shape => return Ok(()),
        Role::Routed => Refusal::Routed,
        Role::PictureFrame => Refusal::PictureFrame,
    };
    let picture = role == Role::PictureFrame;
    let takes = match edit {
        ShapeEdit::Geometry(_)
        | ShapeEdit::Adjust { .. }
        | ShapeEdit::Corners(_)
        | ShapeEdit::SetFills(_)
        | ShapeEdit::Fill { .. }
        | ShapeEdit::MoveFill { .. }
        | ShapeEdit::FillColour { .. }
        | ShapeEdit::Effects(_)
        | ShapeEdit::Network(_) => false,
        ShapeEdit::SetStrokePaints(_)
        | ShapeEdit::StrokePaint { .. }
        | ShapeEdit::MoveStrokePaint { .. } => !picture,
        ShapeEdit::StrokeColour { transparency, .. } => !picture || transparency.is_none(),
        ShapeEdit::StrokeStyle(StrokePatch {
            width: _,
            position,
            join,
            miter,
            cap,
            dash: _,
            start,
            end,
        }) => {
            let routed = position.is_none() && start.is_none() && end.is_none();
            routed && (!picture || (join.is_none() && miter.is_none() && cap.is_none()))
        }
    };
    if takes { Ok(()) } else { Err(refusal) }
}
