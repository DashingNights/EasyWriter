//! Paste Options after a paste (stage 2b gap G29, docs/plans/engine/stage2/gaps.md clipboard): the engine keeps the last paste
//! (where it went, what the clipboard held, which option it used), so the Paste Options button can paste it again with another
//! option as one undo step. The paste is current while the caret stays at its end and its text is unchanged: typing, a click
//! or an undo ends it, as Word's button goes away then. A table pasted into a table cell keeps the table as it was before the
//! paste, so its choices (Nest Table, Insert as New Rows, Overwrite Cells, Keep Text Only) start again from that table.

use std::sync::Arc;

use serde_json::{Value, json};
use ew_doc::edit::Fragment;
use ew_doc::{Block, ParaProps, Path, Pos, StoryRef, Table};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session};

/// The last paste: its range, its plain text then, the clipboard data it read and the option it used.
#[derive(Clone, Debug)]
pub struct LastPaste {
    start: Pos,
    end: Pos,
    text: String,
    data: Value,
    option: &'static str,
    /// Table cells pasted into a table (the table choices), list paragraphs pasted (the list choices).
    table: bool,
    list: bool,
    /// Whether the paste kept the formatting its source carried (our own copy, HTML or RTF) and not plain text.
    formatted: bool,
    /// The formatting of the paragraph the paste started in, before it: a paste of whole paragraphs into an empty one gives it
    /// the copy's, and a paste again puts this back first.
    props: ParaProps,
    /// For a table pasted into a cell: the table round the caret before the paste.
    cells: Option<Cells>,
}

/// The table a paste went into: where it is and its block before the paste. The paste is current while the table's text is
/// the text it had after the paste (LastPaste.text).
#[derive(Clone, Debug)]
struct Cells {
    story: StoryRef,
    path: Path,
    before: Arc<Block>,
}

/// Where a paste starts: the selection's start and the table block round it (taken before the paste changes it).
pub(crate) struct Mark {
    start: Pos,
    table: Option<(Path, Arc<Block>)>,
    /// The start paragraph's formatting (`LastPaste::props`).
    props: ParaProps,
}

/// The block at `path` in `story`, shared (not copied).
fn block_arc(s: &Session, story: StoryRef, path: &Path) -> Option<Arc<Block>> {
    s.doc.container(story, path)?.get(path.last()).cloned()
}

/// The text of the table `c` names, as it is now (its cells in order).
fn table_text(s: &Session, c: &Cells) -> Option<String> {
    block_arc(s, c.story, &c.path).map(|b| crate::cmd::tools::compare::block_text(&b))
}

/// Marks where a paste starts, before it runs.
pub(crate) fn mark(s: &Session) -> Mark {
    let start = s.sel.ordered().0;
    let table = s
        .doc
        .cell_of(start.story, &start.path)
        .and_then(|(tp, _, _)| block_arc(s, start.story, &tp).map(|b| (tp, b)));
    let props = s
        .doc
        .para_at(&start)
        .map(|p| p.props.clone())
        .unwrap_or_default();
    Mark {
        start,
        table,
        props,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.pasteOptions", "Paste Options", "Home › Clipboard", |s, _| Ok(state(s).1))
            .when(|s| if current(s).is_some() { None } else { Some("nothing was just pasted") })
            .state(state)
            .pure(),
        CommandSpec::new("edit.repaste", "Paste Options: Paste Again", "Home › Clipboard", repaste)
            .params(r#"{"as": "keepSource"|"merge"|"text"|"nest"|"rows"|"overwrite"|"continueList"|"newList"}"#)
            .when(|s| if current(s).is_some() { None } else { Some("nothing was just pasted") }),
    ]
}

/// What a paste inserted, as the choices after it need to know.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Kinds {
    table: bool,
    list: bool,
    /// Whether the content kept the formatting its source carried: our own copy, or another program's HTML or RTF. The system
    /// clipboard's plain text (from Notepad, say) did not, and Word shows no Paste Options button for it.
    formatted: bool,
}

impl Kinds {
    /// Plain text: no table, no list, no formatting.
    pub(crate) const PLAIN: Kinds = Kinds {
        table: false,
        list: false,
        formatted: false,
    };

    /// The kinds of `frag`, a fragment that kept its source's formatting: whether it holds a table, and whether it holds list
    /// paragraphs.
    pub(crate) fn of_fragment(frag: &Fragment) -> Kinds {
        Kinds {
            table: frag.blocks.iter().any(|b| matches!(b, Block::Table(_))),
            list: frag
                .blocks
                .iter()
                .any(|b| b.as_para().is_some_and(|p| p.props.numbering.is_some())),
            formatted: true,
        }
    }

    /// The kinds of a fragment made from plain text and then merged into the destination's formatting.
    pub(crate) fn of_plain_fragment(frag: &Fragment) -> Kinds {
        Kinds {
            formatted: false,
            ..Kinds::of_fragment(frag)
        }
    }
}

/// Records the paste that just ran from `at` to the caret with clipboard `data` and `option`; `kinds`: what it inserted.
pub(crate) fn record(s: &mut Session, at: Mark, data: &Value, option: &'static str, kinds: Kinds) {
    let Kinds {
        table,
        list,
        formatted,
    } = kinds;
    let Mark {
        start,
        table: before,
        props,
    } = at;
    let end = s.sel.focus.clone();
    // A table pasted into a cell nests there (Word's Nest Table, the button's checked row).
    let cells = before.filter(|_| table).map(|(path, before)| Cells {
        story: start.story,
        path,
        before,
    });
    let (table, option) = match cells {
        Some(_) => (true, if option == "text" { option } else { "nest" }),
        None => (false, option),
    };
    let text = match &cells {
        Some(c) => table_text(s, c).unwrap_or_default(),
        None => s.doc.copy_range(&start, &end).plain_text(),
    };
    // Only what a paste again needs from the clipboard (not a picture's bytes).
    let mut keep = json!({});
    for k in ["text", "html", "rtf"] {
        if let Some(v) = data.get(k).filter(|v| v.is_string()) {
            keep[k] = v.clone();
        }
    }
    s.clip_history.last = Some(LastPaste {
        start,
        end,
        text,
        data: keep,
        option,
        table,
        list,
        formatted,
        props,
        cells,
    });
}

/// The last paste while it is still current.
// ponytail: the check copies the pasted range's text while the caret sits at its end (only right after a paste); a revision
// stamp from the session would make it constant time.
fn current(s: &Session) -> Option<&LastPaste> {
    let lp = s.clip_history.last.as_ref()?;
    if !s.sel.is_collapsed() || s.sel.focus != lp.end {
        return None;
    }
    let same = match &lp.cells {
        Some(c) => table_text(s, c).is_some_and(|t| t == lp.text),
        None => lp.start <= lp.end && s.doc.copy_range(&lp.start, &lp.end).plain_text() == lp.text,
    };
    same.then_some(lp)
}

/// The Paste Options button's state: (whether it shows, {option, table, list, formatted, options, end}).
fn state(s: &Session) -> (Value, Value) {
    match current(s) {
        None => (json!(false), Value::Null),
        Some(lp) => {
            let options: &[&str] = if lp.table {
                &["nest", "rows", "overwrite", "text"]
            } else if lp.list {
                &["keepSource", "merge", "text", "continueList", "newList"]
            } else {
                &["keepSource", "merge", "text"]
            };
            (
                json!(true),
                json!({"option": lp.option, "table": lp.table, "list": lp.list, "formatted": lp.formatted, "options": options, "end": crate::cmd::pos_json(&lp.end)}),
            )
        }
    }
}

/// How `para.continueNumbering` starts its failure when no other list comes before the caret's (para/lists.rs
/// `continue_numbering`); a test below pins it.
const NOTHING_TO_CONTINUE: &str = "no list before this one to continue";

/// Pastes the last paste again with option `as` in its place, as one undo step.
fn repaste(s: &mut Session, v: &Value) -> CmdResult {
    let lp = current(s)
        .cloned()
        .ok_or_else(|| CmdError::Disabled("nothing was just pasted".into()))?;
    let option = crate::p::req_str(v, "as")?;
    match option {
        "continueList" | "newList" if lp.list => {
            // The numbering commands' own functions, run inside this command so the choice stays one undo step.
            let id = if option == "newList" {
                "para.restartNumbering"
            } else {
                "para.continueNumbering"
            };
            let f = s
                .registry
                .get(id)
                .map(|c| c.run)
                .ok_or_else(|| CmdError::Unknown(id.into()))?;
            s.sel = Selection::caret(lp.start.clone());
            let r = f(s, &json!({}));
            s.sel = Selection::caret(lp.end.clone());
            match r {
                // Items copied from the list they land after count on in it already (or no list comes before them): Continue List
                // has nothing to join and leaves them as they are.
                Err(CmdError::Failed(message))
                    if option == "continueList" && message.starts_with(NOTHING_TO_CONTINUE) => {}
                r => {
                    r?;
                }
            }
            s.clip_history.last = Some(LastPaste {
                option: if option == "newList" {
                    "newList"
                } else {
                    "continueList"
                },
                ..lp
            });
            return crate::cmd::sel_result(s);
        }
        "keepSource" | "merge" | "text" | "nest" => {}
        "rows" | "overwrite" if lp.cells.is_some() => {}
        _ => {
            return Err(CmdError::Params(format!(
                "edit.repaste: `{option}` is not a paste option here"
            )));
        }
    }
    if let Some(c) = &lp.cells {
        return repaste_table(s, &lp, c, option);
    }
    // The first paste goes first, so the new one takes the formatting before it (Keep Text Only, Merge Formatting), not the
    // first paste's own.
    s.sel = Selection {
        anchor: lp.start.clone(),
        focus: lp.end.clone(),
    };
    crate::cmd::delete_selection(s)?;
    // The joined paragraph keeps what the first paste gave its start paragraph. Word's second paste meets the paragraph as it was.
    // (Its mark comes back by itself: the join takes the mark of the paragraph the paste ended in, which is the destination's.)
    if let Ok(p) = s.doc.para_mut(lp.start.story, &lp.start.path)
        && p.props != lp.props
    {
        p.props = lp.props.clone();
        p.touch();
    }
    match option {
        "merge" => super::paste_merge(s, &lp.data),
        "text" => super::paste_text(s, &lp.data),
        _ => super::paste(s, &lp.data),
    }?;
    // The paste functions recorded it again; keep the choices the first paste offered (a table pasted as text is still one, and a
    // paste of formatted content keeps its button after Keep Text Only).
    if let Some(now) = s.clip_history.last.as_mut() {
        now.table = lp.table;
        now.list = lp.list;
        now.formatted = lp.formatted;
    }
    crate::cmd::sel_result(s)
}

/// A table pasted into a cell, again with `option`: the table goes back to how it was before the paste, then takes the paste
/// nested (nest), as plain text (text), as new rows above the caret's row (rows) or written over the cells from the caret's
/// cell on (overwrite).
fn repaste_table(s: &mut Session, lp: &LastPaste, c: &Cells, option: &str) -> CmdResult {
    let gone = || CmdError::Failed("edit.repaste: the table is gone".into());
    *s.doc
        .container_mut(c.story, &c.path)?
        .get_mut(c.path.last())
        .ok_or_else(gone)? = c.before.clone();
    s.sel = Selection::caret(lp.start.clone());
    let option = match option {
        "text" => {
            super::paste_text(s, &lp.data)?;
            "text"
        }
        "rows" | "overwrite" => {
            cells_paste(s, lp, c, option == "rows")?;
            if option == "rows" {
                "rows"
            } else {
                "overwrite"
            }
        }
        _ => {
            super::paste(s, &lp.data)?;
            "nest"
        }
    };
    // The paste functions recorded it again from the table as it is now: keep the table from before the first paste.
    let text = table_text(s, c).ok_or_else(gone)?;
    s.clip_history.last = Some(LastPaste {
        end: s.sel.focus.clone(),
        option,
        text,
        cells: Some(c.clone()),
        ..lp.clone()
    });
    crate::cmd::sel_result(s)
}

/// Insert as New Rows (`rows`: the pasted table's rows above the caret's row, each cut or padded to its cells) or Overwrite
/// Cells (the pasted cells written over the cells from the caret's cell on; those past the table's edge are dropped).
// ponytail: cells are matched by their index in the row, not by grid column, so merged cells in either table shift what
// lands where; walk the grid (Table::grid_col) if that shows.
fn cells_paste(s: &mut Session, lp: &LastPaste, c: &Cells, rows: bool) -> Result<(), CmdError> {
    if s.doc.settings.track_changes {
        return Err(CmdError::Disabled(
            "with Track Changes on, paste a table into cells with Nest Table or Keep Text Only"
                .into(),
        ));
    }
    let frag = crate::cmd::paste::paste_fragment(s, &lp.data)?;
    let src: Table = match frag.blocks.iter().find_map(|b| b.as_table()) {
        Some(t) if frag.parts.is_empty() => t.clone(),
        _ => {
            return Err(CmdError::Failed(
                "edit.repaste: the paste holds no table to put in cells".into(),
            ));
        }
    };
    let (tp, r, col) = s
        .doc
        .cell_of(lp.start.story, &lp.start.path)
        .ok_or_else(|| CmdError::Failed("edit.repaste: the paste was not in a table".into()))?;
    crate::cmd::controls::prepare_edit(s)?;
    let t = s.doc.table_mut(c.story, &tp)?;
    for (i, row) in src.rows.iter().enumerate() {
        if rows {
            // Like the caret's row, which the rows inserted so far moved down to r + i; none past the row limit.
            let n = t.rows.len();
            t.insert_row(r + i, r + i);
            if t.rows.len() == n {
                break;
            }
        }
        let Some(to) = t.rows.get_mut(r + i) else {
            break;
        };
        for (cell, from) in to
            .cells
            .iter_mut()
            .skip(if rows { 0 } else { col })
            .zip(&row.cells)
        {
            cell.blocks = from.blocks.clone();
        }
    }
    crate::cmd::table::touch_cells(s, &tp)?;
    // The caret stays in its cell: below the new rows, or at the start of the first cell written over.
    let row = if rows { r + src.rows.len() } else { r };
    let mut path = tp.0.clone();
    path.extend([row as u32, col as u32, lp.start.path.last() as u32]);
    let at = Pos {
        story: c.story,
        path: Path(path),
        off: if rows { lp.start.off } else { 0 },
    };
    s.sel = Selection::caret(s.doc.clamp(&at));
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use ew_doc::{Pos, StoryRef};

    use crate::{CmdError, Selection, Session};

    #[test]
    fn paste_options_paste_again_as_text_in_one_undo_step_and_end_with_typing() {
        let mut s = Session::new(ew_doc::Document::new());
        s.run("document.setText", &json!({"text": "Start "}))
            .unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        let html = "<p><b>Bold</b> words</p>";
        s.run("edit.paste", &json!({"html": html, "text": "Bold words"}))
            .unwrap();
        let st = s.registry.get("edit.pasteOptions").unwrap().state.unwrap()(&s);
        assert_eq!(st.0, json!(true));
        assert_eq!(st.1["option"], "keepSource");
        let bold_before = s
            .doc
            .para_at(&ew_doc::Pos::body(0, 7))
            .map(|p| p.props_of_char(7).bold);
        assert_eq!(bold_before, Some(Some(true)));
        s.run("edit.repaste", &json!({"as": "text"})).unwrap();
        assert_eq!(
            s.doc.plain_text(StoryRef::Body).trim_end(),
            "Start Bold words"
        );
        let bold_after = s
            .doc
            .para_at(&ew_doc::Pos::body(0, 7))
            .map(|p| p.props_of_char(7).bold.unwrap_or(false));
        assert_eq!(bold_after, Some(false));
        assert_eq!(
            s.registry.get("edit.pasteOptions").unwrap().state.unwrap()(&s).1["option"],
            "text"
        );
        // One undo takes the paste again away, a second the first paste.
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(
            s.doc
                .para_at(&ew_doc::Pos::body(0, 7))
                .map(|p| p.props_of_char(7).bold),
            Some(Some(true))
        );
        // The caret and the text are as after the repaste, but the formatting is the first paste's: the button goes.
        assert_eq!(
            s.registry.get("edit.pasteOptions").unwrap().state.unwrap()(&s).0,
            json!(false)
        );
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "x"})).unwrap();
        assert!(s.run("edit.repaste", &json!({"as": "merge"})).is_err());
        assert_eq!(
            s.registry.get("edit.pasteOptions").unwrap().state.unwrap()(&s).0,
            json!(false)
        );
    }

    #[test]
    fn the_state_says_whether_the_paste_held_formatting() {
        let mut s = Session::new(ew_doc::Document::new());
        let state = |s: &Session| s.registry.get("edit.pasteOptions").unwrap().state.unwrap()(s).1;
        let html = "<p><b>Bold paste</b></p>";
        s.run("edit.paste", &json!({"html": html, "text": "Bold paste"}))
            .unwrap();
        assert_eq!(state(&s)["formatted"], json!(true));
        s.run("edit.undo", &json!({})).unwrap();
        // Plain text from another program (Notepad) holds no HTML or RTF: Word shows no button.
        s.run("edit.pasteText", &json!({"text": "plain"})).unwrap();
        assert_eq!(state(&s)["formatted"], json!(false));
        s.run("edit.undo", &json!({})).unwrap();
        s.run("edit.paste", &json!({"text": "plain"})).unwrap();
        assert_eq!(state(&s)["formatted"], json!(false));
        // RTF counts as formatting.
        s.run("edit.undo", &json!({})).unwrap();
        s.run(
            "edit.paste",
            &json!({"rtf": r"{\rtf1 {\b Bold}}", "text": "Bold"}),
        )
        .unwrap();
        assert_eq!(state(&s)["formatted"], json!(true));
    }

    // The window's own copy and paste: the host pastes a copy of this session with no data (`edit.paste {}`), so the paste kept the
    // formatting the copy carried although the clipboard params hold no HTML. It stays formatted through Keep Text Only, which is
    // the button's reason to stay.
    #[test]
    fn a_paste_of_the_sessions_own_copy_is_formatted_and_stays_so_after_keep_text_only() {
        let mut s = Session::new(ew_doc::Document::new());
        let state = |s: &Session| s.registry.get("edit.pasteOptions").unwrap().state.unwrap()(s).1;
        s.run("document.setText", &json!({"text": "Bold paste"}))
            .unwrap();
        s.run("select.all", &json!({})).unwrap();
        s.run("format.bold", &json!({})).unwrap();
        s.run("edit.copy", &json!({})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("edit.paste", &json!({})).unwrap();
        assert_eq!(state(&s)["formatted"], json!(true));
        s.run("edit.repaste", &json!({"as": "text"})).unwrap();
        let after = state(&s);
        assert_eq!(after["option"], "text");
        assert_eq!(
            after["formatted"],
            json!(true),
            "a paste of formatted content keeps its button after Keep Text Only"
        );
    }

    // A whole paragraph (with its mark) pasted onto an empty plain paragraph gives that paragraph the copy's paragraph formatting,
    // as Word does. Paste again as Keep Text Only (or Merge Formatting) starts from the paragraph as it was: plain, not the copy's.
    #[test]
    fn paste_again_as_text_or_merge_on_an_empty_paragraph_starts_from_the_plain_paragraph() {
        for option in ["text", "merge"] {
            let mut s = Session::new(ew_doc::Document::from_text("Title text\n"));
            s.sel = Selection::caret(Pos::body(0, 0));
            s.run("para.style", &json!({"style": "Heading1"})).unwrap();
            s.sel = Selection {
                anchor: Pos::body(0, 0),
                focus: Pos::body(0, 10),
            };
            s.run("format.bold", &json!({})).unwrap();
            // The whole first paragraph and its mark.
            s.sel = Selection {
                anchor: Pos::body(0, 0),
                focus: Pos::body(1, 0),
            };
            s.run("edit.copy", &json!({})).unwrap();
            s.sel = Selection::caret(Pos::body(1, 0));
            let plain = s.doc.para_at(&Pos::body(1, 0)).unwrap().props.clone();
            let plain_mark = s.doc.para_at(&Pos::body(1, 0)).unwrap().mark.clone();
            s.run("edit.paste", &json!({})).unwrap();
            assert_ne!(
                s.doc.para_at(&Pos::body(1, 0)).unwrap().props,
                plain,
                "the paste gave the empty paragraph the copy's style"
            );
            s.run("edit.repaste", &json!({"as": option})).unwrap();
            assert_eq!(
                s.doc.para_at(&Pos::body(1, 0)).unwrap().props,
                plain,
                "{option}: the paragraph is plain again"
            );
            if option == "text" {
                // Keep Text Only leaves the mark alone. Merge Formatting pastes the copy's paragraphs, whose first mark ends the
                // pasted line, as the first paste did.
                assert_eq!(
                    s.doc.para_at(&Pos::body(1, 0)).unwrap().mark,
                    plain_mark,
                    "text: and so is its mark"
                );
            }
            s.sel = Selection {
                anchor: Pos::body(1, 0),
                focus: Pos::body(1, 10),
            };
            let f = s.run("format.state", &json!({})).unwrap();
            // Merge Formatting keeps the copy's emphasis (bold) but not its paragraph formatting.
            assert_eq!(f["bold"], json!(option == "merge"), "{option}: {f}");
        }
    }

    /// The numbering labels of the paragraphs, in order.
    fn labels(s: &mut Session) -> Vec<String> {
        use ew_doc_layout::Placed;
        let layout = s.layout();
        layout
            .pages
            .iter()
            .flat_map(|page| &page.items)
            .filter_map(|item| match item {
                Placed::Lines { para, l0: 0, .. } => para.label.as_ref().map(|l| l.text.clone()),
                _ => None,
            })
            .collect()
    }

    // EasyWriter's smoke case (lists.js): list items pasted into the list they came from count on in it (3 and 4), Continue List
    // leaves them so, New List starts them again at 1 and 2, and Continue List joins them back.
    #[test]
    fn list_items_pasted_after_a_list_continue_it_start_a_new_one_and_continue_again() {
        let mut s = Session::new(ew_doc::Document::new());
        let state = |s: &Session| s.registry.get("edit.pasteOptions").unwrap().state.unwrap()(s).1;
        s.run("document.setText", &json!({"text": "one"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "two"})).unwrap();
        s.run("select.all", &json!({})).unwrap();
        s.run("para.numbering", &json!({})).unwrap();
        s.run("edit.copy", &json!({})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("edit.paste", &json!({})).unwrap();
        assert_eq!(labels(&mut s), ["1.", "2.", "3.", "4."]);
        let offered = state(&s);
        assert_eq!(offered["list"], json!(true));
        assert_eq!(
            offered["options"],
            json!(["keepSource", "merge", "text", "continueList", "newList"])
        );

        s.run("edit.repaste", &json!({"as": "continueList"}))
            .unwrap();
        assert_eq!(
            labels(&mut s),
            ["1.", "2.", "3.", "4."],
            "already counting on"
        );
        assert_eq!(state(&s)["option"], "continueList");

        s.run("edit.repaste", &json!({"as": "newList"})).unwrap();
        assert_eq!(labels(&mut s), ["1.", "2.", "1.", "2."]);
        assert_eq!(state(&s)["option"], "newList");

        s.run("edit.repaste", &json!({"as": "continueList"}))
            .unwrap();
        assert_eq!(labels(&mut s), ["1.", "2.", "3.", "4."]);

        // One undo takes the last choice away.
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(labels(&mut s), ["1.", "2.", "1.", "2."]);
    }

    // repaste treats one failure of Continue Numbering as "nothing to join": the words it matches are the engine's own.
    #[test]
    fn continue_numbering_words_its_nothing_to_join_failure_as_repaste_expects() {
        let mut s = Session::new(ew_doc::Document::new());
        s.run("document.setText", &json!({"text": "one"})).unwrap();
        s.run("select.all", &json!({})).unwrap();
        s.run("para.numbering", &json!({})).unwrap();
        let refusal = s
            .registry
            .get("para.continueNumbering")
            .map(|c| c.run)
            .unwrap()(&mut s, &json!({}));
        assert!(
            matches!(&refusal, Err(CmdError::Failed(m)) if m.starts_with(super::NOTHING_TO_CONTINUE)),
            "{refusal:?}"
        );
    }

    /// The cells' texts of the table at `tp`, row by row.
    fn texts(s: &Session, tp: &ew_doc::Path) -> Vec<Vec<String>> {
        let t = s.doc.table(StoryRef::Body, tp).unwrap();
        t.rows
            .iter()
            .map(|r| r.cells.iter().map(crate::cmd::table::cell_text).collect())
            .collect()
    }

    #[test]
    fn a_table_pasted_into_a_cell_nests_then_goes_in_as_new_rows_or_over_the_cells() {
        let mut s = Session::new(ew_doc::Document::from_text("before"));
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("insert.table", &json!({"rows": 2, "cols": 2}))
            .unwrap();
        let (tp, _, _) = s.sel.focus.path.step().unwrap();
        s.run("text.insert", &json!({"text": "x"})).unwrap();
        let first = texts(&s, &tp);
        let html = "<table><tr><td>A</td><td>B</td></tr></table>";
        s.run("edit.paste", &json!({"html": html, "text": "A\tB"}))
            .unwrap();
        let st = s.registry.get("edit.pasteOptions").unwrap().state.unwrap()(&s).1;
        assert_eq!(st["option"], "nest");
        assert_eq!(st["options"], json!(["nest", "rows", "overwrite", "text"]));
        assert_eq!(
            texts(&s, &tp).len(),
            2,
            "nested: the outer table keeps its rows"
        );
        s.run("edit.repaste", &json!({"as": "rows"})).unwrap();
        assert_eq!(
            texts(&s, &tp),
            vec![
                vec!["A".to_string(), "B".into()],
                first[0].clone(),
                first[1].clone()
            ]
        );
        assert_eq!(
            s.registry.get("edit.pasteOptions").unwrap().state.unwrap()(&s).1["option"],
            "rows"
        );
        s.run("edit.repaste", &json!({"as": "overwrite"})).unwrap();
        assert_eq!(
            texts(&s, &tp),
            vec![vec!["A".to_string(), "B".into()], first[1].clone()]
        );
        s.run("edit.repaste", &json!({"as": "text"})).unwrap();
        assert_eq!(texts(&s, &tp)[0][0], "xA\tB");
        // One undo takes the last choice away and leaves the overwrite.
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(
            texts(&s, &tp),
            vec![vec!["A".to_string(), "B".into()], first[1].clone()]
        );
    }
}
