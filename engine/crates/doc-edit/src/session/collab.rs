//! Hooks for live co-editing (docs/plans/collab/design.md sections 1, 5 and 6). super-collab works on documents; these
//! are the few places it needs the session.
use super::{Document, Selection, Session};
use crate::CmdError;
use ew_doc::{IdNumber, IdSource};

/// What a command that needed more ids than the window holds is refused with (collab design 2.1). The host reads it to tell
/// that refusal from any other when it decides whether to hold an edit for ids.
pub const NO_ROOM: &str = "This change needs more room than this window has. Try again in a moment, or reconnect if you are offline.";

impl Session {
    /// Starts live co-editing on this session: from now on new media get content-hash keys and every new id comes from `ids`
    /// (collab design 2.1). `ids` is made by [`IdSource::local`]; a source that is not live is given nothing and replaced by an
    /// empty live one, so the old rules never number a live document. The ids the document holds now are the session's own.
    pub fn start_live(&mut self, ids: IdSource) {
        // Blocks with no id yet get theirs by the old rules; the source is for what comes after.
        self.note_ids();
        self.live = true;
        self.id_source = if ids.is_live() {
            ids
        } else {
            IdSource::local(Vec::new())
        };
        self.repair_due = false;
        // Steps from before going live hold counted keys: undoing into one would drop the hashed keys.
        self.reset_history();
        self.doc.use_hashed_media_keys();
        self.doc.use_id_source(self.id_source.clone());
        self.ids.know(&self.doc);
    }

    /// Gives the document what a live session needs and a document from elsewhere lacks: hashed media keys and the session's
    /// id source.
    pub(super) fn attach_live(&mut self) {
        if self.live && !self.doc.id_source().is_live() {
            self.doc.use_hashed_media_keys();
            self.doc.use_id_source(self.id_source.clone());
        }
    }

    /// A claim landed: all the ids of `number` are this window's from now on. Ignored when the session is not live.
    pub fn add_number(&mut self, number: IdNumber) {
        self.id_source.add_number(number);
    }

    /// The ids `start..start + len` are this window's from now on (the server's lease). Ignored when the session is not live.
    pub fn add_id_range(&mut self, start: u32, len: u32) {
        self.id_source.add_range(start, len);
    }

    /// How many more ids the window needs before the command it last refused for want of ids can run: what that command needed
    /// minus the ids left now. 0 when it needs none. The link leases until this is 0 (collab design 3.2).
    pub fn ids_wanted(&self) -> u32 {
        self.ids_needed.saturating_sub(self.id_source.left())
    }

    /// A command that needed more ids than the window holds took the rest from the overdraft, which never leaves this window
    /// (collab design 2.1): the refusal it gets, with what it needed noted for [`Session::ids_wanted`]. `ids_before` is the
    /// ids the window held before the command. `Session::run` puts the document back.
    pub(super) fn refusal_for_overdraft(&mut self, ids_before: u32) -> Option<CmdError> {
        if !self.id_source.is_live() {
            return None;
        }
        // The new blocks get their ids now, so the overdraft they drew is counted.
        self.note_ids();
        let overdrawn = self.id_source.overdrawn();
        (overdrawn > 0).then(|| {
            self.ids_needed = ids_before.saturating_add(overdrawn);
            CmdError::Disabled(NO_ROOM.to_string())
        })
    }

    /// After a command was refused and the document put back: the ids it drew from the overdraft went with the document it made,
    /// and no document kept them.
    pub(super) fn forget_overdraft(&mut self) {
        if self.id_source.is_live() {
            self.id_source.forget_overdraft();
            self.note_ids();
        }
    }

    /// Why every mutating command is refused now: the host's refusal, or a remote document shown with an id from the overdraft
    /// (`repair_due`), which no command may derive out of the window.
    pub(super) fn mutation_refusal(&mut self) -> Option<CmdError> {
        if let Some(why) = &self.read_only {
            // Not a refusal for want of ids: a host that reads `ids_wanted` must not hold the command for ids.
            self.ids_needed = 0;
            return Some(CmdError::Disabled(why.clone()));
        }
        // `ids_needed` stays as `apply_remote` set it, so the link leases until the host can show the document again.
        self.repair_due
            .then(|| CmdError::Disabled(NO_ROOM.to_string()))
    }

    /// How many ids the window holds; 0 when the session is not live.
    pub fn ids_left(&self) -> u32 {
        self.id_source.left()
    }

    pub fn is_live(&self) -> bool {
        self.live
    }

    /// Refuses every mutating command with `why` (collab design 6), or lets them run again with None. The text is the host's:
    /// "You can view this file but not edit it." for a Viewer, the banner's for a file that is offline.
    pub fn set_read_only(&mut self, why: Option<&str>) {
        self.read_only = why.map(str::to_string);
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only.is_some()
    }

    /// The refusal of a step back or forward while the host holds the document read only. Undo and Redo change the file but are no
    /// mutating command, so `run` does not meet them with [`Session::set_read_only`]'s reason as it meets the others (and
    /// [`Session::undo`] and [`Session::redo`] only return false), so their commands ask for it here.
    pub fn history_refusal(&self) -> Result<(), CmdError> {
        match &self.read_only {
            Some(why) => Err(CmdError::Disabled(why.clone())),
            None => Ok(()),
        }
    }

    /// [`Session::apply_remote`] could not give the document an id it needed from the window's ids; mutating commands are
    /// refused until the host shows the document again after more ids arrive ([`Session::ids_wanted`] is 0).
    pub fn repair_due(&self) -> bool {
        self.repair_due
    }

    /// Replaces the document with `doc` and the selection with `sel`, for remote edits and for a live undo or redo. The
    /// document keeps its identity (`document_id`, path, file name, password, view, saved versions): this is an edit of
    /// the same document, made elsewhere. doc-edit's own undo and redo stacks are emptied, because restoring one of their
    /// snapshots would take back another person's edits (collab design 5); the replica in super-collab keeps the history.
    ///
    /// `ensure_nonempty` can add a paragraph to a remote document (a story that ends in a table), and the paragraph needs an
    /// id. It takes one from the window's source. A window without one would draw it from the overdraft, outside any command
    /// that `run` refuses, and the next derive would send it. So the overdraft that an earlier call drew is handed back first,
    /// and one drawn by this call sets `repair_due`: commands are refused (with [`NO_ROOM`]) until the host calls this again
    /// with the same document once [`Session::ids_wanted`] is 0.
    pub fn apply_remote(&mut self, doc: Document, sel: Selection) {
        // The source's own method: the session's would count the ids again.
        self.id_source.forget_overdraft();
        self.typing_open = false;
        self.join_next = false;
        self.equation_join_next = false;
        self.ime_text_join = None;
        self.join_anchor = false;
        self.history.clear();
        self.redo.clear();
        self.doc = doc;
        self.attach_live();
        self.doc.ensure_nonempty();
        self.sel = sel;
        self.column = None;
        self.multi = None;
        self.also_selected.clear();
        self.pending_move = None;
        self.clip_history.last = None;
        // The body was swapped, as Undo swaps it (history.rs): a composition belongs to the text it showed.
        self.note_body_replaced();
        self.refresh_math_session();
        // The ids of a remote document are the log's: they stay, and the session has seen them now.
        let held = self.id_source.left();
        let changes = self.ids.adopt(&mut self.doc);
        self.id_changes.then(changes);
        let overdrawn = self.id_source.overdrawn();
        self.repair_due = overdrawn > 0;
        if self.repair_due {
            // A want already standing (an edit waits for more ids than this) stays.
            self.ids_needed = self.ids_needed.max(held.saturating_add(overdrawn));
        }
        self.touch();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use ew_doc::{Block, Id, Paragraph, Pos, Run};

    use super::*;
    use crate::{CommandSpec, Registry};

    const VIEW_ONLY: &str = "You can view this file but not edit it.";
    const OFFLINE: &str =
        "You are offline. Your changes are kept and will be sent when you reconnect.";

    fn session() -> Session {
        Session::new(super::super::blank_document(&ew_geom::Region::default()))
    }

    fn first_para_text(s: &Session) -> &str {
        match &*s.doc.body[0] {
            Block::Para(p) => &p.text,
            _ => panic!("the body starts with a paragraph"),
        }
    }

    fn para_mut(doc: &mut Document) -> &mut Paragraph {
        match Arc::make_mut(&mut doc.body[0]) {
            Block::Para(p) => p,
            _ => panic!("the body starts with a paragraph"),
        }
    }

    /// `s.doc` with its first paragraph retyped as `text`.
    fn retyped(s: &Session, text: &str) -> Document {
        let mut doc = s.doc.clone();
        let p = para_mut(&mut doc);
        let props = p.runs.first().map(|r| r.props.clone()).unwrap_or_default();
        p.text = text.to_string();
        p.runs = vec![Run {
            len: text.len(),
            props,
        }];
        doc
    }

    #[test]
    fn apply_remote_keeps_identity() {
        let mut s = session();
        s.run("text.insert", &json!({ "text": "one" })).unwrap();
        let id = s.document_id();
        assert!(s.can_undo());
        let rev = s.rev();

        s.apply_remote(retyped(&s, "two"), Selection::caret(Pos::body(0, 3)));

        assert_eq!(first_para_text(&s), "two");
        assert_eq!(s.document_id(), id);
        assert!(!s.can_undo());
        assert!(!s.can_redo());
        assert!(s.dirty);
        assert!(s.rev() > rev);
    }

    #[test]
    fn remote_ids_survive() {
        let mut s = session();
        s.run("text.insert", &json!({ "text": "one" })).unwrap();
        let mut doc2 = retyped(&s, "two");
        let mut added = Paragraph {
            text: "new".into(),
            ..Paragraph::new()
        };
        added.id = Id(41);
        doc2.body.push(Arc::new(Block::Para(added)));

        s.apply_remote(doc2, Selection::caret(Pos::body(0, 3)));

        match &*s.doc.body[1] {
            Block::Para(p) => assert_eq!(p.id.0, 41),
            _ => panic!("the appended block is a paragraph"),
        }
        assert!(
            s.take_id_changes()
                .of(ew_doc::Change::Inserted)
                .contains(&41)
        );
    }

    #[test]
    fn typing_after_a_remote_edit_starts_a_new_undo_step() {
        let mut s = session();
        s.run("text.insert", &json!({ "text": "a" })).unwrap();
        let before = s.top_step_ids().0;

        s.apply_remote(s.doc.clone(), s.sel.clone());
        s.run("text.insert", &json!({ "text": "b" })).unwrap();

        assert_eq!(s.undo_depth(), 1);
        let after = s.top_step_ids().0;
        assert!(after.is_some() && after != before);
    }

    #[test]
    fn read_only_refuses_edits() {
        let mut s = session();
        s.set_read_only(Some(VIEW_ONLY));
        let err = s.run("text.insert", &json!({ "text": "x" })).unwrap_err();
        assert_eq!(err, crate::CmdError::Disabled(VIEW_ONLY.to_string()));
        assert_eq!(first_para_text(&s), "");
        s.run("caret.docEnd", &json!({})).unwrap();

        s.set_read_only(None);
        s.run("text.insert", &json!({ "text": "x" })).unwrap();
    }

    #[test]
    fn start_live_hashes_media() {
        let mut s = session();
        s.start_live(IdSource::local(Vec::new()));
        assert!(s.is_live());
        assert_eq!(
            s.doc.add_media(vec![1, 2, 3], "png"),
            "m039058c6f2c0cb49.png"
        );
        assert_eq!(
            s.doc.add_media(vec![1, 2, 3], "png"),
            "m039058c6f2c0cb49.png"
        );
        let other = s.doc.add_media(vec![4], "png");
        assert!(other.starts_with('m') && other.ends_with(".png"), "{other}");
        assert_ne!(other, "m039058c6f2c0cb49.png");
    }

    #[test]
    fn apply_remote_on_a_live_session_keeps_hashing() {
        let mut s = session();
        s.start_live(IdSource::local(Vec::new()));
        s.apply_remote(Document::default(), Selection::caret(Pos::body(0, 0)));
        assert_eq!(
            s.doc.add_media(vec![1, 2, 3], "png"),
            "m039058c6f2c0cb49.png"
        );
    }

    #[test]
    fn start_live_drops_undo_steps_from_before_it() {
        let mut s = session();
        s.run("text.insert", &json!({ "text": "one" })).unwrap();
        s.start_live(IdSource::local(Vec::new()));

        assert!(!s.undo());
        assert_eq!(first_para_text(&s), "one");
        assert_eq!(
            s.doc.add_media(vec![1, 2, 3], "png"),
            "m039058c6f2c0cb49.png"
        );
    }

    #[test]
    fn start_live_closes_the_typing_group() {
        let mut s = session();
        s.run("text.insert", &json!({ "text": "one" })).unwrap();
        s.start_live(IdSource::local(Vec::new()));
        s.add_id_range(100, 4096);
        s.run("text.insert", &json!({ "text": "b" })).unwrap();
        assert_eq!(s.undo_depth(), 1);
    }

    #[test]
    fn set_document_on_a_live_session_keeps_hashing() {
        let mut s = session();
        s.start_live(IdSource::local(Vec::new()));
        s.set_document(Document::default());
        assert_eq!(
            s.doc.add_media(vec![1, 2, 3], "png"),
            "m039058c6f2c0cb49.png"
        );
    }

    fn live_session() -> Session {
        let mut s = session();
        s.start_live(IdSource::local(Vec::new()));
        s.add_id_range(100, 4096);
        s
    }

    fn id_of(out: &serde_json::Value) -> u64 {
        out["id"]
            .as_u64()
            .expect("the command answers with the id it made")
    }

    /// Collab 2.1: comments, editable ranges and notes number themselves from the session's ranges.
    #[test]
    fn comments_exceptions_and_notes_take_their_ids_from_the_lease() {
        let mut s = live_session();
        s.run("text.insert", &json!({ "text": "hello world" }))
            .unwrap();
        let at = |off: usize| json!({ "block": 0, "off": off });
        s.run("select.range", &json!({ "anchor": at(0), "focus": at(5) }))
            .unwrap();
        let comment = id_of(&s.run("review.newComment", &json!({ "text": "c" })).unwrap());
        assert!((100..4196).contains(&comment), "{comment}");

        s.run("select.range", &json!({ "anchor": at(6), "focus": at(11) }))
            .unwrap();
        s.run("review.restrict", &json!({ "exception": "add" }))
            .unwrap();
        let ranges = s.doc.perm_ranges();
        assert_eq!(ranges.len(), 1);
        assert!((100..4196).contains(&ranges[0].id), "{}", ranges[0].id);

        s.run("caret.set", &json!({ "pos": at(2) })).unwrap();
        let note = id_of(
            &s.run("references.footnote", &json!({ "text": "n" }))
                .unwrap(),
        );
        assert!((100..4196).contains(&note), "{note}");
        let numbers = [u64::from(ranges[0].id), comment, note];
        assert!(
            numbers
                .iter()
                .enumerate()
                .all(|(i, a)| numbers[i + 1..].iter().all(|b| a != b)),
            "three different numbers: {numbers:?}"
        );
    }

    #[test]
    fn a_remote_edit_keeps_the_ids_it_carries() {
        let mut s = live_session();
        s.run("text.insert", &json!({ "text": "one" })).unwrap();
        s.note_ids();
        let mut doc2 = retyped(&s, "two");
        let mut added = Paragraph {
            text: "new".into(),
            ..Paragraph::new()
        };
        added.id = Id(5000);
        doc2.body.push(Arc::new(Block::Para(added)));
        let _ = s.take_id_changes();

        s.apply_remote(doc2, Selection::caret(Pos::body(0, 3)));

        match &*s.doc.body[1] {
            Block::Para(p) => assert_eq!(p.id.0, 5000),
            _ => panic!("the appended block is a paragraph"),
        }
        assert_eq!(s.take_id_changes().of(ew_doc::Change::Inserted), [5000]);
        assert!(
            s.doc.id_source().is_live(),
            "the new document takes the session's ranges"
        );
    }

    /// H13: there is no floor. A window with no ids takes typing, which needs none; with a few it takes the
    /// command that needs one, and the id comes from its range.
    #[test]
    fn a_window_with_no_ids_types_and_a_few_ids_make_a_paragraph() {
        let mut s = session();
        s.start_live(IdSource::local(Vec::new()));
        assert_eq!(s.ids_left(), 0);
        s.run("text.insert", &json!({ "text": "x" })).unwrap();
        assert_eq!(first_para_text(&s), "x");

        s.add_id_range(100, 10);
        s.run("text.newParagraph", &json!({})).unwrap();
        let id = match &*s.doc.body[1] {
            Block::Para(p) => p.id.0,
            _ => panic!("the second block is a paragraph"),
        };
        assert!((100..110).contains(&id), "{id}");
    }

    /// H12: `apply_remote` of a document that ends in a table adds a paragraph, which needs an id. With no number
    /// it is drawn from the overdraft, so every command is refused until a number arrives and the document is shown again.
    #[test]
    fn the_repair_of_a_remote_document_waits_for_ids() {
        let mut doc = Document::from_text("a");
        doc.body
            .push(Arc::new(Block::Table(ew_doc::Table::new(1, 1, 200.0))));
        ew_doc::Ids::fill(&mut doc);
        let mut s = session();
        s.start_live(IdSource::local(Vec::new()));
        s.apply_remote(doc.clone(), Selection::caret(Pos::body(0, 1)));
        assert_eq!(s.doc.body.len(), 3, "a paragraph was added after the table");

        let err = s.run("text.insert", &json!({ "text": "x" })).unwrap_err();
        assert_eq!(err, crate::CmdError::Disabled(NO_ROOM.to_string()));
        assert_eq!(s.ids_wanted(), 1);
        assert!(s.repair_due());

        s.add_number(IdNumber::new(1).expect("number 1"));
        assert_eq!(
            s.ids_wanted(),
            0,
            "the ids are here; the document is shown again"
        );
        s.apply_remote(doc, Selection::caret(Pos::body(0, 1)));
        match &*s.doc.body[2] {
            Block::Para(p) => assert_eq!(
                p.id.0, 262_144,
                "the paragraph after the table has the first id of number 1"
            ),
            _ => panic!("the block after the table is a paragraph"),
        }
        assert!(!s.repair_due());
        s.run("text.insert", &json!({ "text": "x" })).unwrap();
    }

    /// The file's refusal wins over a repair that waits for ids, and it is not a refusal for want of ids.
    #[test]
    fn a_read_only_refusal_is_not_a_refusal_for_ids() {
        let mut doc = Document::from_text("a");
        doc.body
            .push(Arc::new(Block::Table(ew_doc::Table::new(1, 1, 200.0))));
        ew_doc::Ids::fill(&mut doc);
        let mut s = session();
        s.start_live(IdSource::local(Vec::new()));
        s.apply_remote(doc, Selection::caret(Pos::body(0, 0)));
        assert!(s.repair_due());
        assert_eq!(s.ids_wanted(), 1);
        s.set_read_only(Some(OFFLINE));
        let err = s.run("text.insert", &json!({ "text": "x" })).unwrap_err();
        assert_eq!(err, crate::CmdError::Disabled(OFFLINE.to_string()));
        assert_eq!(
            s.ids_wanted(),
            0,
            "a host that reads `ids_wanted` must not hold the edit for ids"
        );
    }

    /// H14: the refusal is the host's text, whatever it is.
    #[test]
    fn the_refusal_says_what_the_host_said() {
        let mut s = session();
        s.run("text.insert", &json!({ "text": "one" })).unwrap();
        s.set_read_only(Some(OFFLINE));
        assert!(s.is_read_only());
        let err = s.run("text.insert", &json!({ "text": "x" })).unwrap_err();
        assert_eq!(err, crate::CmdError::Disabled(OFFLINE.to_string()));

        s.set_read_only(None);
        assert!(!s.is_read_only());
        s.run("text.insert", &json!({ "text": "x" })).unwrap();

        s.set_read_only(Some(VIEW_ONLY));
        let err = s.run("text.insert", &json!({ "text": "y" })).unwrap_err();
        assert_eq!(err, crate::CmdError::Disabled(VIEW_ONLY.to_string()));
        assert!(!s.undo(), "a read only window undoes nothing");
        assert_eq!(first_para_text(&s), "onex");
    }

    /// A block keeps its id through an edit after the session goes live: the ids the document held are the session's own.
    #[test]
    fn going_live_keeps_the_ids_the_document_holds() {
        let mut s = session();
        s.run("text.insert", &json!({ "text": "one" })).unwrap();
        s.note_ids();
        let id = |s: &Session| match &*s.doc.body[0] {
            Block::Para(p) => p.id.0,
            _ => panic!("the body starts with a paragraph"),
        };
        let held = id(&s);
        assert_ne!(held, 0);
        s.start_live(IdSource::local(Vec::new()));
        s.add_id_range(100, 4096);
        s.run("text.insert", &json!({ "text": "!" })).unwrap();
        s.note_ids();
        assert_eq!(id(&s), held);
        assert!(first_para_text(&s).ends_with('!'), "the edit applied");
    }

    #[test]
    fn a_session_that_is_not_live_never_runs_short_of_ids() {
        let mut s = session();
        assert_eq!(s.ids_left(), 0);
        s.run("text.insert", &json!({ "text": "x" })).unwrap();
    }

    fn first_paragraph_id(s: &Session) -> u32 {
        match &*s.doc.body[0] {
            Block::Para(p) => p.id.0,
            _ => panic!("the first block is a paragraph"),
        }
    }

    fn second_paragraph_id(s: &Session) -> u32 {
        match &*s.doc.body[1] {
            Block::Para(p) => p.id.0,
            _ => panic!("the second block is a paragraph"),
        }
    }

    /// Collab 2.1: an Enter takes the first id of the number the copy holds, and a copy that starts from the spans the queue file
    /// kept goes on after the ids it made.
    #[test]
    fn a_paragraph_takes_the_next_id_of_the_number_the_copy_holds() {
        let mut s = session();
        s.start_live(IdSource::local(Vec::new()));
        s.add_number(IdNumber::new(1).expect("number 1"));
        s.run("text.newParagraph", &json!({})).unwrap();
        assert_eq!(second_paragraph_id(&s), 262_144);

        let mut restored = session();
        restored.start_live(IdSource::local(s.id_source.state()));
        restored.run("text.newParagraph", &json!({})).unwrap();
        assert_eq!(second_paragraph_id(&restored), 262_145);
    }

    /// An off source would number a live document by the old rules, so `start_live` makes it an empty live one.
    #[test]
    fn start_live_makes_a_source_that_is_not_live_live() {
        let mut s = session();
        s.start_live(IdSource::default());
        assert!(s.is_live() && s.doc.id_source().is_live());
        s.add_number(IdNumber::new(1).expect("number 1"));
        assert_eq!(s.ids_left(), 262_144);
    }

    /// A live session whose commands `test.elsewhere` and `test.elsewhere_fails` take an id from the document's source and open
    /// another document, as a command that replaces the document does (`Session::run` ends such a command in `finish_elsewhere`).
    fn elsewhere_session(ids: IdSource) -> Session {
        let mut specs = crate::cmd::registry().all().to_vec();
        specs.push(CommandSpec::new(
            "test.elsewhere",
            "Elsewhere",
            "Test",
            |s, _| {
                let id = s.doc.id_source().take();
                s.add_document(Document::from_text("other"));
                Ok(json!({ "id": id }))
            },
        ));
        specs.push(CommandSpec::new(
            "test.elsewhere_fails",
            "Elsewhere, then fails",
            "Test",
            |s, _| {
                s.doc.id_source().take();
                s.add_document(Document::from_text("other"));
                Err(CmdError::Failed("test.elsewhere_fails: it failed".into()))
            },
        ));
        let mut s =
            Session::with_registry(Document::from_text("home"), Arc::new(Registry::new(specs)));
        s.start_live(ids);
        s
    }

    /// Known-bugs.md, the `finish_elsewhere` entry: a command that opens another document and needs more ids than the window
    /// holds is refused as any other is. The document it started in is back, the other one is closed and the overdraft is
    /// handed back, so the refusal says how many ids it needed.
    #[test]
    fn a_command_that_opens_another_document_is_refused_for_want_of_ids() {
        let mut s = elsewhere_session(IdSource::local(Vec::new()));
        let home = s.document_id();
        let home_paragraph = first_paragraph_id(&s);
        let err = s.run("test.elsewhere", &json!({})).unwrap_err();
        assert_eq!(err, CmdError::Disabled(NO_ROOM.to_string()));
        assert_eq!(s.document_id(), home, "the first document is active again");
        assert_eq!(
            first_paragraph_id(&s),
            home_paragraph,
            "with its ids as they were"
        );
        assert_eq!(
            s.documents().len(),
            1,
            "the one the command opened is closed"
        );
        assert_eq!(first_para_text(&s), "home");
        assert_eq!(s.id_source.overdrawn(), 0, "the overdraft went back");
        // The id the command took, and one for the paragraph of the document it opened.
        assert_eq!(s.ids_wanted(), 2, "the refusal says what it needed");
    }

    /// The same through a command of the app: Envelopes opens a new document, and its paragraphs get their ids when the session
    /// notes them after the command, not from a command's own `take`.
    #[test]
    fn envelopes_opened_in_a_new_document_are_refused_for_want_of_ids_then_run_after_a_lease() {
        let mut s = elsewhere_session(IdSource::local(Vec::new()));
        let home = s.document_id();
        let home_paragraph = first_paragraph_id(&s);
        let params = json!({ "delivery": "Jo Doe
1 Main St" });
        let err = s.run("mailings.envelopes", &params).unwrap_err();
        assert_eq!(err, CmdError::Disabled(NO_ROOM.to_string()));
        assert_eq!(s.document_id(), home);
        assert_eq!(s.documents().len(), 1, "the envelope's document is closed");
        assert_eq!(first_paragraph_id(&s), home_paragraph);
        assert_eq!(s.id_source.overdrawn(), 0);
        assert_eq!(s.ids_wanted(), 2, "one id for each address line");

        s.add_id_range(100, 10);
        s.run("mailings.envelopes", &params).unwrap();
        assert_ne!(s.document_id(), home);
        assert_eq!(s.documents().len(), 2);
        assert_eq!(first_paragraph_id(&s), 100);
        assert_eq!(s.ids_wanted(), 0);
    }

    #[test]
    fn a_command_that_opens_another_document_runs_when_the_ids_are_there() {
        let mut s = elsewhere_session(IdSource::local(Vec::new()));
        s.add_id_range(100, 10);
        let home = s.document_id();
        let out = s.run("test.elsewhere", &json!({})).unwrap();
        assert_eq!(id_of(&out), 100, "the id came from the window's range");
        assert_ne!(s.document_id(), home, "the new document is active");
        assert_eq!(s.documents().len(), 2);
        assert_eq!(s.ids_wanted(), 0);
    }

    /// The failed command's overdraft goes back too, so no window runs its overdraft dry by failing commands.
    #[test]
    fn a_command_that_opens_another_document_and_fails_hands_its_overdraft_back() {
        let mut s = elsewhere_session(IdSource::local(Vec::new()));
        let err = s.run("test.elsewhere_fails", &json!({})).unwrap_err();
        assert_eq!(
            err,
            CmdError::Failed("test.elsewhere_fails: it failed".into())
        );
        assert_eq!(s.documents().len(), 1);
        assert_eq!(s.id_source.overdrawn(), 0);
    }

    #[test]
    fn read_only_refuses_undo() {
        let mut s = session();
        s.run("text.insert", &json!({ "text": "one" })).unwrap();
        s.set_read_only(Some(VIEW_ONLY));

        assert!(!s.undo());
        assert_eq!(s.undo_steps(1), 0);
        assert_eq!(first_para_text(&s), "one");
    }
}
