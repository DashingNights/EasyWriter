use super::{
    BTreeMap, BTreeSet, CmdError, CmdResult, Comment, InlineObject, Paragraph, PartKind, Pos,
    Selection, Session, StoryRef, Value, json, now_iso, p, para_block, pos_json, sel_result,
};
use ew_doc::people::{MAX_MENTIONS, MemberId, Mentioned};

pub(super) fn new_comment(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::str(v, "text").unwrap_or("").to_string();
    let (a, b) = s.sel.ordered();
    let (a, b) = if a == b {
        // Comment on the word at the caret.
        match s.doc.para_at(&a) {
            Some(para) if !para.is_empty() => {
                let (x, y) = para.word_at(a.off);
                let y = para
                    .text
                    .get(x..y)
                    .map(|w| x + w.trim_end().len())
                    .unwrap_or(y);
                (
                    Pos {
                        off: x,
                        ..a.clone()
                    },
                    Pos { off: y, ..a },
                )
            }
            _ => (a.clone(), a),
        }
    } else {
        (a, b)
    };
    let part = s
        .doc
        .try_add_part(PartKind::Comment, blocks_of(v, &text)?)?;
    let id = comment_id(s)?;
    let initials = s.user_initials();
    let now = now_iso();
    s.doc.comments.insert(
        id,
        Comment {
            author: s.author.clone(),
            initials,
            date: now.clone(),
            date_utc: Some(now),
            parent: None,
            resolved: false,
            part,
            ..Default::default()
        },
    );
    crate::cmd::insert_marks(
        s,
        (&a, InlineObject::CommentStart { id }),
        (&b, InlineObject::CommentEnd { id }),
    )?;
    s.view.comments_pane = true;
    Ok(said(s, id, json!({"id": id, "story": part})))
}

// ---------- formatted comment text (stage2.md G55) ----------

/// The run formatting a comment card shows and edits: bold, italic, underline and strikethrough.
const MARKS: [&str; 4] = ["b", "i", "u", "s"];

/// A comment's text as `paras` ([[{text, b?, i?, u?, s?, user?}]], one list of runs per paragraph, `user` the id of the member a
/// mention names): what `review.comments` gives and `review.newComment`, `review.reply` and `review.editComment` take, so a card
/// keeps the comment's formatting and its mentions.
fn paras_of(doc: &ew_doc::Document, part: u32) -> Value {
    let story = StoryRef::Part(part);
    let paras: Vec<Value> = doc
        .para_paths(story)
        .iter()
        .filter_map(|path| doc.para(story, path))
        .map(|p| {
            let runs: Vec<Value> = p
                .run_ranges()
                .filter_map(|(r, c)| {
                    let text: String = p
                        .text
                        .get(r)?
                        .chars()
                        .filter(|ch| *ch != '\u{FFFC}')
                        .collect();
                    if text.is_empty() {
                        return None;
                    }
                    let mut run = json!({"text": text});
                    let on = [
                        c.bold == Some(true),
                        c.italic == Some(true),
                        c.underline
                            .is_some_and(|u| u != ew_doc::props::Underline::None),
                        c.strike == Some(true),
                    ];
                    for (k, set) in MARKS.iter().zip(on) {
                        if set {
                            run[*k] = json!(true);
                        }
                    }
                    if let Some(member) = c.mention {
                        run["user"] = json!(member.0.to_string());
                    }
                    Some(run)
                })
                .collect();
            Value::Array(runs)
        })
        .collect();
    Value::Array(paras)
}

/// The blocks of a comment's text: `paras` when given ([`paras_of`]'s form), else `text`, a paragraph per line.
fn blocks_of(v: &Value, text: &str) -> Result<Vec<std::sync::Arc<ew_doc::Block>>, CmdError> {
    let Some(paras) = v.get("paras") else {
        return Ok(text
            .split('\n')
            .take(10_000)
            .map(|l| {
                para_block(Paragraph::with_text(
                    l.trim_end_matches('\r'),
                    Default::default(),
                ))
            })
            .collect());
    };
    let bad = || {
        CmdError::Params(
            "`paras` is a list of paragraphs, each a list of runs {text, b?, i?, u?, s?, user?}"
                .into(),
        )
    };
    let mut out = Vec::new();
    for runs in paras.as_array().ok_or_else(bad)?.iter().take(10_000) {
        let runs = runs.as_array().ok_or_else(bad)?;
        let text: String = runs
            .iter()
            .filter_map(|r| r.get("text").and_then(Value::as_str))
            .collect::<String>()
            .replace(['\n', '\r'], " ");
        let mut para = Paragraph::with_text(&text, Default::default());
        let mut at = 0;
        for r in runs {
            let t = r.get("text").and_then(Value::as_str).ok_or_else(bad)?;
            let end = at + t.len();
            let on: Vec<bool> = MARKS
                .iter()
                .map(|k| r.get(*k).and_then(Value::as_bool) == Some(true))
                .collect();
            let member = r
                .get("user")
                .and_then(|u| serde_json::from_value::<MemberId>(u.clone()).ok());
            if on.iter().any(|x| *x) || member.is_some() {
                para.format(at, end, &|c| {
                    if on[0] {
                        c.bold = Some(true);
                    }
                    if on[1] {
                        c.italic = Some(true);
                    }
                    if on[2] {
                        c.underline = Some(ew_doc::props::Underline::Single);
                    }
                    if on[3] {
                        c.strike = Some(true);
                    }
                    c.mention = member;
                })
                .map_err(|e| CmdError::Params(e.to_string()))?;
            }
            at = end;
        }
        out.push(para_block(para));
    }
    if out.is_empty() {
        out.push(para_block(Paragraph::with_text("", Default::default())));
    }
    Ok(out)
}

/// An omitted ID permits caret targeting; an explicit malformed value must not.
/// Unlike the general numeric parameter helper, comment IDs never coerce floats.
pub(super) fn validate_comment_id(v: &Value) -> Result<(), CmdError> {
    if v.get("id")
        .is_some_and(|id| id.as_u64().is_none_or(|n| u32::try_from(n).is_err()))
    {
        return Err(CmdError::Params(
            "`id` must be a non-negative 32-bit JSON integer".into(),
        ));
    }
    Ok(())
}

pub(super) fn reply(s: &mut Session, v: &Value) -> CmdResult {
    validate_comment_id(v)?;
    let parent = p::u64(v, "id")
        .map(|x| x as u32)
        .ok_or_else(|| CmdError::Params("`id` required".into()))?;
    if !s.doc.comments.contains_key(&parent) {
        return Err(CmdError::Params("no such comment".into()));
    }
    let text = if v.get("paras").is_some() {
        ""
    } else {
        p::req_str(v, "text")?
    };
    let part = s.doc.try_add_part(PartKind::Comment, blocks_of(v, text)?)?;
    let id = comment_id(s)?;
    let initials = s.user_initials();
    let now = now_iso();
    s.doc.comments.insert(
        id,
        Comment {
            author: s.author.clone(),
            initials,
            date: now.clone(),
            date_utc: Some(now),
            parent: Some(parent),
            resolved: false,
            part,
            ..Default::default()
        },
    );
    Ok(said(s, id, json!({"id": id})))
}

/// A post's `answer` with `mentioned` beside its `id` when comment `id`'s text names anyone.
fn said(s: &Session, id: u32, mut answer: Value) -> Value {
    if let Some(mentioned) = mentioned_of(s, id) {
        answer["mentioned"] = json!(mentioned);
    }
    answer
}

/// Who comment `id`'s text names: its thread's first comment, the comment, and each member a run names, once and in the order the
/// text first names them, `MAX_MENTIONS` at most; None when it names nobody.
fn mentioned_of(s: &Session, id: u32) -> Option<Mentioned> {
    let story = StoryRef::Part(s.doc.comments.get(&id)?.part);
    let mut users: Vec<MemberId> = Vec::new();
    for path in s.doc.para_paths(story) {
        let Some(para) = s.doc.para(story, &path) else {
            continue;
        };
        for member in para.run_ranges().filter_map(|(_, c)| c.mention) {
            if users.len() < MAX_MENTIONS && !users.contains(&member) {
                users.push(member);
            }
        }
    }
    if users.is_empty() {
        return None;
    }
    // The walk up ends at a parent the document lacks or one already passed, so a parent cycle from a hostile file ends.
    let mut thread = id;
    let mut seen = BTreeSet::from([id]);
    while let Some(parent) = s.doc.comments.get(&thread).and_then(|c| c.parent) {
        if !s.doc.comments.contains_key(&parent) || !seen.insert(parent) {
            break;
        }
        thread = parent;
    }
    Some(Mentioned {
        thread: thread.to_string(),
        comment: id.to_string(),
        users,
    })
}

/// An id no comment has: the next leased one in a live session, else one past the largest, or the lowest free one once a file
/// used `u32::MAX`.
fn comment_id(s: &Session) -> Result<u32, CmdError> {
    let ids = &s.doc.comments;
    // A live session takes the next leased number, skipping any a remote edit already used.
    if let Some(id) = s.doc.id_source().take_free(|n| ids.contains_key(&n)) {
        return Ok(id);
    }
    ew_doc::free_id(ids.keys().next_back().copied(), ids.keys().copied(), 0)
        .ok_or_else(|| CmdError::Failed("no free comment id".into()))
}

/// Comments can't be written or edited in a document protected as read only or for filling in
/// forms (the comment fields are read-only there, #1348).
pub(super) fn comments_change(s: &Session) -> Option<&'static str> {
    match s.doc.settings.protection.as_deref() {
        Some("readOnly" | "forms") => Some("the document is protected"),
        _ => None,
    }
}

/// Replace a comment's (or reply's) text; each line becomes a paragraph.
pub(super) fn edit_comment(s: &mut Session, v: &Value) -> CmdResult {
    validate_comment_id(v)?;
    let id = p::u64(v, "id")
        .and_then(|x| u32::try_from(x).ok())
        .ok_or_else(|| CmdError::Params("`id` required".into()))?;
    let text = if v.get("paras").is_some() {
        ""
    } else {
        p::req_str(v, "text")?
    };
    let part = s
        .doc
        .comments
        .get(&id)
        .map(|c| c.part)
        .ok_or_else(|| CmdError::Params("no such comment".into()))?;
    s.doc.set_story(StoryRef::Part(part), blocks_of(v, text)?)?;
    Ok(said(s, id, json!({"id": id})))
}

/// The innermost comment whose range holds the caret.
pub fn comment_range_at_caret(s: &Session) -> Option<u32> {
    let f = &s.sel.focus;
    let p = s.doc.para_at(f)?;
    let mut open: Vec<u32> = Vec::new();
    for off in p.object_offsets() {
        if off > f.off {
            break;
        }
        match p.object_at(off) {
            Some(InlineObject::CommentStart { id }) => open.push(*id),
            Some(InlineObject::CommentEnd { id }) => open.retain(|x| x != id),
            _ => {}
        }
    }
    open.last().copied()
}

/// Comment anchored around the caret, else the first one in its paragraph.
pub(super) fn comment_at_caret(s: &Session) -> Option<u32> {
    let f = &s.sel.focus;
    let p = s.doc.para_at(f)?;
    comment_range_at_caret(s).or_else(|| {
        p.object_offsets()
            .into_iter()
            .find_map(|o| match p.object_at(o) {
                Some(InlineObject::CommentStart { id }) | Some(InlineObject::CommentEnd { id }) => {
                    Some(*id)
                }
                _ => None,
            })
    })
}

/// Removes the comments' anchors from every story: the body, headers, footers, notes and text
/// boxes (#1345).
fn remove_anchors(s: &mut Session, ids: &BTreeSet<u32>) -> Result<(), CmdError> {
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body)
        .chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k)))
        .collect();
    for story in stories {
        for path in s.doc.para_paths(story) {
            let offs: Vec<usize> = s
                .doc
                .para(story, &path)
                .map(|p| {
                    p.object_offsets()
                        .into_iter()
                        .filter(|o| matches!(p.object_at(*o), Some(InlineObject::CommentStart { id }) | Some(InlineObject::CommentEnd { id }) if ids.contains(id)))
                        .collect()
                })
                .unwrap_or_default();
            if offs.is_empty() {
                continue;
            }
            crate::cmd::delete_marks(s, story, &path, &offs)?;
        }
    }
    s.clamp_selection();
    Ok(())
}

/// The comment and every reply below it, replies to replies included (#1345). A parent cycle
/// from a hostile file ends the walk instead of looping.
fn thread_of(s: &Session, id: u32) -> Vec<u32> {
    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (k, c) in &s.doc.comments {
        if let Some(parent) = c.parent {
            children.entry(parent).or_default().push(*k);
        }
    }
    let mut seen = BTreeSet::from([id]);
    let mut ids = vec![id];
    let mut i = 0;
    while let Some(&at) = ids.get(i) {
        for k in children.get(&at).into_iter().flatten() {
            if seen.insert(*k) {
                ids.push(*k);
            }
        }
        i += 1;
    }
    ids
}

pub(super) fn delete_comment(s: &mut Session, v: &Value) -> CmdResult {
    validate_comment_id(v)?;
    let ids: Vec<u32> = if p::bool(v, "all").unwrap_or(false) {
        s.doc.comments.keys().copied().collect()
    } else {
        let id = p::u64(v, "id")
            .map(|x| x as u32)
            .or_else(|| comment_at_caret(s))
            .ok_or_else(|| CmdError::Params("no comment here".into()))?;
        thread_of(s, id)
    };
    remove_anchors(s, &ids.iter().copied().collect())?;
    for id in &ids {
        if let Some(c) = s.doc.comments.remove(id) {
            s.doc.parts.remove(&c.part);
        }
    }
    s.clamp_selection();
    Ok(json!({"deleted": ids}))
}

/// Comments in reading order with their anchors: every story the reader sees, in
/// `Document::shown_stories` order (#2289). A comment anchored only in a story nothing shows
/// (a removed header) has no anchor.
pub fn comment_list(s: &Session) -> Vec<(u32, Option<Pos>)> {
    let mut found: Vec<(u32, Option<Pos>)> = Vec::new();
    // The balloons ask every frame; most documents have no comments.
    if s.doc.comments.is_empty() {
        return found;
    }
    for story in s.doc.shown_stories() {
        for path in s.doc.para_paths(story) {
            let Some(p) = s.doc.para(story, &path) else {
                continue;
            };
            for o in p.object_offsets() {
                if let Some(InlineObject::CommentStart { id }) = p.object_at(o) {
                    found.push((
                        *id,
                        Some(Pos {
                            story,
                            path: path.clone(),
                            off: o,
                        }),
                    ));
                }
            }
        }
    }
    for id in s.doc.comments.keys() {
        if !found.iter().any(|(x, _)| x == id) {
            found.push((*id, None));
        }
    }
    found
}

pub(super) fn list_comments(s: &mut Session, _: &Value) -> CmdResult {
    let list = comment_list(s);
    Ok(Value::Array(
        list.iter()
            .filter_map(|(id, pos)| {
                let c = s.doc.comments.get(id)?;
                Some(json!({
                    "id": id, "author": c.author, "date": c.date, "dateUtc": c.date_utc, "resolved": c.resolved, "parent": c.parent,
                    "text": s.doc.plain_text(StoryRef::Part(c.part)),
                    "paras": paras_of(&s.doc, c.part),
                    "anchor": pos.as_ref().map(pos_json),
                }))
            })
            .collect(),
    ))
}

pub(super) fn nav_comment(s: &mut Session, dir: i32) -> CmdResult {
    let list: Vec<Pos> = comment_list(s).into_iter().filter_map(|(_, p)| p).collect();
    // Reading order: the story's place in `shown_stories`, then the place in the story. Part ids
    // follow creation, not reading, so `Pos` order won't do across stories.
    let rank: BTreeMap<StoryRef, usize> = s
        .doc
        .shown_stories()
        .into_iter()
        .enumerate()
        .map(|(i, st)| (st, i))
        .collect();
    let key = |p: &Pos| rank.get(&p.story).map(|i| (*i, p.path.clone(), p.off));
    let caret = key(&s.sel.focus);
    let t = if dir > 0 {
        list.iter()
            .find(|p| caret.is_some() && key(p) > caret)
            .or(list.first())
    } else {
        list.iter()
            .rev()
            .find(|p| caret.is_some() && key(p) < caret)
            .or(list.last())
    };
    if let Some(p) = t {
        s.sel = Selection::caret(p.clone());
    }
    sel_result(s)
}
