//! The count of tracked-change marks a session keeps, so Accept and Reject's state, which the app reads on every ask, needs no walk
//! of the stories: each command moves it by the blocks it changed, and an ask that finds it kept for another document or revision
//! counts afresh.

use std::sync::PoisonError;

use ew_doc::Document;

use super::Session;
use super::edit_path::Light;

/// The count and the document id and revision it was made for, and how many times the stories were counted whole.
#[derive(Debug, Default)]
pub(crate) struct LiveChanges {
    at: Option<((u64, u64), usize)>,
    walks: u64,
}

impl LiveChanges {
    /// Drops a count kept at another revision than `rev`: the revision a failed or empty command touched comes round again with
    /// the next edit, for another document.
    pub(super) fn forget_unless(&mut self, rev: u64) {
        if self.at.is_some_and(|((_, r), _)| r != rev) {
            self.at = None;
        }
    }
}

impl Session {
    /// Whether some story holds a tracked change: [`Document::has_tracked_change`], from the count the session keeps.
    pub fn has_live_change(&self) -> bool {
        if self.doc.revisions.is_empty() {
            return false;
        }
        let key = (self.document_id, self.rev);
        let mut kept = self
            .live_changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let n = match kept.at {
            Some((at, n)) if at == key => n,
            _ => {
                let n = self.doc.tracked_marks();
                kept.walks += 1;
                kept.at = Some((key, n));
                n
            }
        };
        n > 0
    }

    /// How many times the stories were counted whole.
    #[doc(hidden)]
    pub fn live_change_walks(&self) -> u64 {
        self.live_changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .walks
    }

    /// After a command that may edit: the count kept for the document and revision the command started from (`from`) moves by the
    /// blocks the command changed, compared with the copy it kept (`before`) or with the range a bounded edit kept (`light`). A count
    /// kept for anything else is left to the next ask.
    pub(super) fn recount_live_changes(
        &mut self,
        from: (u64, u64),
        before: Option<&Document>,
        light: Option<&Light>,
    ) {
        let key = (self.document_id, self.rev);
        let kept = self
            .live_changes
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        let Some((at, n)) = kept.at else { return };
        if at == key {
            return;
        }
        let moved = match (before, light) {
            (Some(before), _) if at == from => self.doc.tracked_marks_since(before, n),
            (None, Some(light)) if at == from => light_marks(&self.doc, light, n),
            _ => None,
        };
        kept.at = moved.map(|n| (key, n));
    }
}

/// `n` moved from the range a bounded edit kept to the blocks the range holds now: nothing else in the document changed.
fn light_marks(doc: &Document, light: &Light, n: usize) -> Option<usize> {
    let blocks = doc.container(light.story, &light.path)?;
    let first = light.path.last();
    let now = (blocks.len() + light.blocks.len()).checked_sub(light.len)?;
    let came = Document::tracked_marks_in(blocks.get(first..first + now)?);
    (n + came).checked_sub(Document::tracked_marks_in(&light.blocks))
}
