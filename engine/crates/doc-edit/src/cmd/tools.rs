//! Tools and the long tail: Repeat, macros, AutoCorrect, Compare, accessibility checker,
//! document inspector, restrict editing, versions, templates, Quick Parts, and more.

use ew_doc::para::InlineObject;
use ew_doc::props::CharProps;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

use ew_doc::{Block, Document, Paragraph, Pos, RevisionKind, StoryRef, para_block};

use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

mod actions;
mod autocorrect;
pub(crate) mod compare;
mod compare_parts;
pub(crate) mod inspect;
mod local_versions;
mod specs;
mod typing;

pub(crate) use autocorrect::FRACTIONS;
pub use autocorrect::{AUTOCORRECT, AutoCap, AutoCorrectPrefs, lenient_autocorrect};
#[cfg(test)]
use compare::{Op, collapse_noise_matches, lcs_ops};
pub use specs::specs;
pub use typing::{
    INITIAL_CAPS_EXCEPTIONS, autocorrect, autocorrect_word, emphasis_autoformat, has_emphasis,
};
pub(crate) use typing::{
    emphasis_span, is_turkic, link_range, link_target, lower_char, ordinal_suffix, upper_char,
};

#[cfg(test)]
mod tests;
