use super::{CmdResult, Pos, Selection, Session, StoryRef, Value, json, p, pos_json};

pub(super) fn word_count(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(b) = p::bool(v, "includeTextBoxes") {
        s.prefs.count_notes = b;
    }
    let stories = if s.prefs.count_notes {
        s.doc.counted_stories()
    } else {
        vec![StoryRef::Body]
    };
    // A selected picture, shape or text box isn't a text selection: count the document.
    let text = if s.sel.is_collapsed() || crate::cmd::objects::object_selection(s).is_some() {
        stories
            .iter()
            .map(|st| s.doc.plain_text(*st))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        s.selected_text()
    };
    let words = if s.sel.is_collapsed() || crate::cmd::objects::object_selection(s).is_some() {
        stories.iter().map(|st| s.doc.story_word_count(*st)).sum()
    } else {
        ew_doc::count_words(&text)
    };
    let chars = text.chars().filter(|c| *c != '\n' && *c != '\r').count();
    let chars_no_spaces = text.chars().filter(|c| !c.is_whitespace()).count();
    let paragraphs = text.split('\n').filter(|l| !l.trim().is_empty()).count();
    let lines: usize = {
        let l = s.layout();
        l.pages
            .iter()
            .flat_map(|p| p.items.iter())
            .map(|it| {
                if let ew_doc_layout::Placed::Lines { l0, l1, story, .. } = it
                    && stories.contains(story)
                {
                    l1 - l0
                } else {
                    0
                }
            })
            .sum()
    };
    let pages = s.layout().pages.len();
    Ok(json!({
        "pages": pages, "words": words, "characters": chars_no_spaces, "charactersWithSpaces": chars, "paragraphs": paragraphs, "lines": lines,
        "includeTextBoxes": s.prefs.count_notes,
    }))
}

/// Issues (spelling + grammar) in one paragraph as positions, each in its run's language and
/// skipping text left unchecked — the same issues the layout underlines.
fn para_issues(
    s: &Session,
    story: StoryRef,
    path: &ew_doc::Path,
) -> Vec<(Pos, Pos, ew_proof::Issue)> {
    let Some(p) = s.doc.para(story, path) else {
        return Vec::new();
    };
    let runs = ew_doc_layout::para::proof_runs(&s.doc, p, None);
    ew_doc_layout::para::paragraph_issues(
        p,
        &runs,
        &s.prefs.spelling(),
        true,
        ew_doc_layout::para::is_list_item(&s.doc, p),
    )
    .into_iter()
    .map(|i| {
        (
            Pos {
                story,
                path: path.clone(),
                off: i.start,
            },
            Pos {
                story,
                path: path.clone(),
                off: i.end,
            },
            i,
        )
    })
    .collect()
}

/// The issue under a position.
pub(super) fn issue_at(s: &Session, at: &Pos) -> Option<(Pos, Pos, ew_proof::Issue)> {
    para_issues(s, at.story, &at.path)
        .into_iter()
        .find(|(a, b, _)| a.off <= at.off && at.off <= b.off)
}

fn issue_json(s: &Session, a: &Pos, b: &Pos, i: &ew_proof::Issue) -> Value {
    let word = s
        .doc
        .para_at(a)
        .and_then(|p| p.text.get(a.off..b.off))
        .unwrap_or("")
        .to_string();
    let sugg = if i.kind == ew_proof::IssueKind::Spelling {
        ew_proof::suggest_in(&word, 6, i.lang)
    } else {
        i.suggestions.clone()
    };
    json!({
        "start": pos_json(a), "end": pos_json(b), "text": word,
        "kind": if i.kind == ew_proof::IssueKind::Spelling { "spelling" } else { "grammar" },
        "message": i.message, "suggestions": sugg, "lang": i.lang.code(),
    })
}

/// F7: select the next issue after the caret and return it with suggestions. The search runs from the caret to the end of
/// the story, wraps to its start and stops at the caret, as Word's Editor does. `{"kind": "spelling"}` skips grammar
/// issues, as the Spelling item does. `{"wrap": false}` stops at the story's end, where the selection collapses to its
/// end.
pub(super) fn next_issue(s: &mut Session, v: &Value) -> CmdResult {
    let spelling_only = p::str(v, "kind") == Some("spelling");
    let wraps = p::bool(v, "wrap") != Some(false);
    let (selection_start, caret) = s.sel.ordered();
    let story = caret.story;
    let paths = s.doc.para_paths(story);
    let start = paths.iter().position(|p| *p == caret.path).unwrap_or(0);
    // One step past the paragraph count comes back to the caret's paragraph for the part before the caret.
    for k in 0..=paths.len() {
        if !wraps && start + k >= paths.len() {
            s.sel = Selection::caret(caret);
            return Ok(json!({"done": true}));
        }
        let Some(path) = paths.get((start + k) % paths.len().max(1)) else {
            break;
        };
        let wrapped = k == paths.len();
        for (a, b, i) in para_issues(s, story, path) {
            if spelling_only && i.kind == ew_proof::IssueKind::Grammar {
                continue;
            }
            if k == 0 && a.off < caret.off {
                continue;
            }
            // The issue already selected (F7 pressed again) is not found again after the wrap.
            if wrapped && (a.off >= caret.off || (a == selection_start && b == caret)) {
                continue;
            }
            let r = issue_json(s, &a, &b, &i);
            s.sel = Selection {
                anchor: a,
                focus: b,
            };
            return Ok(r);
        }
    }
    s.status = "The spelling and grammar check is complete.".into();
    Ok(json!({"done": true}))
}

pub(super) fn all_issues(s: &mut Session, v: &Value) -> CmdResult {
    let grammar = p::str(v, "kind") == Some("grammar");
    let mut out = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        for (a, b, i) in para_issues(s, StoryRef::Body, &path) {
            if grammar && i.kind != ew_proof::IssueKind::Grammar {
                continue;
            }
            out.push(issue_json(s, &a, &b, &i));
            if out.len() >= 500 {
                return Ok(Value::Array(out));
            }
        }
    }
    Ok(Value::Array(out))
}

/// The issue under `pos`, else under the selection's focus, with its suggestions; null for none. `{"selected": true}` answers
/// only the issue that is the selection itself.
pub(super) fn suggestions(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "selected") == Some(true) {
        let (a, b) = s.sel.ordered();
        let selected = para_issues(s, a.story, &a.path)
            .into_iter()
            .find(|(start, end, _)| *start == a && *end == b);
        return Ok(selected.map_or(Value::Null, |(start, end, i)| {
            issue_json(s, &start, &end, &i)
        }));
    }
    let at = v
        .get("pos")
        .and_then(crate::cmd::parse_pos)
        .unwrap_or_else(|| s.sel.focus.clone());
    match issue_at(s, &at) {
        Some((a, b, i)) => Ok(issue_json(s, &a, &b, &i)),
        None => Ok(Value::Null),
    }
}
