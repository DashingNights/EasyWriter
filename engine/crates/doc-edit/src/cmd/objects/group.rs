use super::arrange::{MAX_OFFSET, move_object, unalign};
use super::select::{
    INK_GROUP, can_picture_layout, holds_ink, min_size, movable_story, object_ref,
    object_selection, picked_objects, selected, shown_members,
};
use super::{
    CmdError, CmdResult, Float, InlineObject, Pos, Selection, Session, Spin, Value, Wrap, json, p,
    sel_result,
};

/// Add objects to the selection (Shift+click): the first one is selected if no object is yet;
/// one already selected is taken out again.
pub(super) fn add_object(s: &mut Session, v: &Value) -> CmdResult {
    let mut items: Vec<Value> = match v.get("objects").and_then(Value::as_array) {
        Some(a) => a.iter().take(1000).cloned().collect(),
        None => Vec::new(),
    };
    if let Some(p) = v.get("pos") {
        items.push(p.clone());
    }
    if let Some(i) = v.get("index") {
        items.push(i.clone());
    }
    if items.is_empty() {
        return Err(CmdError::Params(
            "`pos`, `index` or `objects` required".into(),
        ));
    }
    for it in &items {
        let pos = object_ref(s, it)?;
        match object_selection(s).map(|(p, _)| p) {
            None => {
                s.also_selected.clear();
                s.sel = Selection {
                    anchor: pos.clone(),
                    focus: Pos {
                        off: pos.off + ew_doc::para::OBJ.len_utf8(),
                        ..pos
                    },
                };
            }
            Some(first) if first == pos => {}
            Some(_) => {
                if let Some(i) = s.also_selected.iter().position(|p| *p == pos) {
                    s.also_selected.remove(i);
                } else {
                    s.also_selected.push(pos);
                }
            }
        }
    }
    Ok(json!({"selected": picked_objects(s).iter().map(crate::cmd::pos_json).collect::<Vec<_>>()}))
}

/// Group the selected objects (Layout › Arrange › Group): one floating group object, anchored
/// where the first of them was, in the box around them all; they keep their places and sizes.
/// A group among them is merged in (its members join the new group).
pub(super) fn group(s: &mut Session, _: &Value) -> CmdResult {
    use ew_doc::para::GroupChild;
    let mut picks = picked_objects(s);
    if picks.len() < 2 {
        return Err(CmdError::Disabled(
            "select two or more pictures or shapes first".into(),
        ));
    }
    picks.sort();
    let layout = s.layout();
    let mut found = Vec::new();
    let story = picks
        .first()
        .cloned()
        .map(|p| p.story)
        .ok_or_else(|| CmdError::Failed("nothing to group".into()))?;
    if picks.iter().any(|p| p.story != story) {
        return Err(CmdError::Disabled(
            "objects in different stories (body, header, footer) can't be grouped".into(),
        ));
    }
    for pos in &picks {
        if pos.path.depth() > 0 || !movable_story(s, pos.story) {
            return Err(CmdError::Disabled(
                "only objects in the body text, headers and footers (not in tables) can be grouped"
                    .into(),
            ));
        }
        let obj = s
            .doc
            .para_at(pos)
            .and_then(|p| p.object_at(pos.off))
            .cloned()
            .ok_or_else(|| CmdError::Failed("object vanished".into()))?;
        if matches!(obj, InlineObject::Graphic { .. }) {
            return Err(CmdError::Disabled(
                "charts and diagrams can't be grouped".into(),
            ));
        }
        if obj.is_canvas() {
            return Err(CmdError::Disabled(
                "a drawing canvas can't be grouped".into(),
            ));
        }
        if !obj.is_floating() {
            return Err(CmdError::Disabled(
                "objects in line with text can't be grouped: choose a text wrapping for them first"
                    .into(),
            ));
        }
        let hit = layout
            .object(pos, s.page_hint)
            .ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?;
        found.push((obj, hit));
    }
    let page = found.first().map(|(_, h)| h.page).unwrap_or(0);
    if found.iter().any(|(_, h)| h.page != page) {
        return Err(CmdError::Disabled(
            "objects on different pages can't be grouped".into(),
        ));
    }
    // The members as they show on the page: each one's unturned frame and turn (a group among
    // them gives its members, its turn taken into theirs).
    let mut shown: Vec<([f32; 4], Spin, &InlineObject)> = Vec::new();
    for (obj, hit) in &found {
        let r = hit.rect;
        match obj {
            InlineObject::Group { .. } => shown.extend(shown_members(obj, [r.x, r.y, r.w, r.h])),
            _ => shown.push(([r.x, r.y, r.w, r.h], hit.spin, obj)),
        }
    }
    // The group's box takes in what they cover, turned.
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for ([x, y, w, h], spin, _) in &shown {
        let b = spin.bounds(ew_geom::Rect::new(*x, *y, *w, *h));
        (x0, y0) = (x0.min(b.x), y0.min(b.y));
        (x1, y1) = (x1.max(b.right()), y1.max(b.bottom()));
    }
    if shown.is_empty() {
        return Err(CmdError::Failed("nothing to group".into()));
    }
    // `shown` already has the members of any picked group merged in, so this counts the
    // flattened members. Readers stop at the cap and would drop the rest.
    if shown.len() > ew_doc::para::MAX_GROUP_CHILDREN {
        return Err(CmdError::Disabled(format!(
            "too many objects to group (at most {})",
            ew_doc::para::MAX_GROUP_CHILDREN
        )));
    }
    let (w, h) = (
        (x1 - x0).clamp(1.0, MAX_OFFSET),
        (y1 - y0).clamp(1.0, MAX_OFFSET),
    );
    // Each member keeps its turn: the group itself starts unturned.
    let children: Vec<GroupChild> = shown
        .into_iter()
        .map(|([x, y, cw, ch], spin, obj)| {
            let mut obj = obj.clone();
            obj.set_size(cw, ch);
            if let Some(f) = obj.float_mut() {
                *f = placed(f, Float::default());
                f.set_spin(spin);
            }
            GroupChild {
                x: x - x0,
                y: y - y0,
                obj,
            }
        })
        .collect();
    let float = found
        .first()
        .and_then(|(o, _)| o.frame())
        .map(|(_, _, f)| Float {
            regroup: 0,
            ..placed(&Float::default(), f.clone())
        })
        .unwrap_or_default();
    let grouped = InlineObject::Group {
        w,
        h,
        float,
        ch_w: w,
        ch_h: h,
        children,
        canvas: None,
    };
    // Take the members out, last first so the earlier positions hold, and put the group where
    // the first one was.
    let len = ew_doc::para::OBJ.len_utf8();
    for pos in picks.iter().rev() {
        s.doc.delete_range(
            pos,
            &Pos {
                off: pos.off + len,
                ..pos.clone()
            },
        )?;
    }
    let first = picks
        .first()
        .cloned()
        .ok_or_else(|| CmdError::Failed("nothing to group".into()))?;
    let at = s.doc.clamp(&first);
    s.doc
        .insert_object(&at, grouped, &ew_doc::CharProps::default())?;
    s.touch();
    let pos = move_object(s, at, Some(page as u64), x0, y0, (w, h))?;
    s.also_selected.clear();
    s.sel = Selection {
        anchor: pos.clone(),
        focus: Pos {
            off: pos.off + len,
            ..pos.clone()
        },
    };
    let o = s
        .doc
        .para_at(&pos)
        .and_then(|p| p.object_at(pos.off))
        .cloned();
    Ok(
        json!({"object": serde_json::to_value(o).unwrap_or(Value::Null), "pos": crate::cmd::pos_json(&pos)}),
    )
}

/// Turn the selected pictures into one diagram of a picture layout (Picture Format › Picture Layout): an item per picture in
/// the order they were picked, holding its bytes with its alt text as the item's text. The diagram fills the box around them
/// all, where the first of them in the text stood, floating as that one floated, and is selected.
pub(super) fn picture_layout(s: &mut Session, v: &Value) -> CmdResult {
    use ew_doc::smart_art::{SmartArtItem, SmartArtLayout, SmartArtSpec};
    let layout = p::str(v, "layout")
        .and_then(SmartArtLayout::from_id)
        .filter(|l| l.holds_pictures())
        .ok_or_else(|| CmdError::Params("`layout`: a picture layout".into()))?;
    if let Some(why) = can_picture_layout(s) {
        return Err(CmdError::Disabled(why.into()));
    }
    let order = picked_objects(s);
    let mut picks = order.clone();
    picks.sort();
    let first = picks[0].clone();
    if picks.iter().any(|p| p.story != first.story) {
        return Err(CmdError::Disabled(
            "pictures in different stories (body, header, footer) can't become one diagram".into(),
        ));
    }
    let layout_now = s.layout();
    let mut items = Vec::with_capacity(order.len());
    let mut hits = Vec::with_capacity(order.len());
    for pos in &order {
        let Some(InlineObject::Image { media, alt, .. }) =
            s.doc.para_at(pos).and_then(|q| q.object_at(pos.off))
        else {
            return Err(CmdError::Failed("object vanished".into()));
        };
        items.push(SmartArtItem {
            picture: Some(media.as_str().to_owned()),
            ..SmartArtItem::new(alt.as_str(), 0)
        });
        hits.push(
            layout_now
                .object(pos, s.page_hint)
                .ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?,
        );
    }
    let page = hits.first().map_or(0, |h| h.page);
    if hits.iter().any(|h| h.page != page) {
        return Err(CmdError::Disabled(
            "pictures on different pages can't become one diagram".into(),
        ));
    }
    let float = match s.doc.para_at(&first).and_then(|q| q.object_at(first.off)) {
        Some(o) if o.is_floating() => {
            if first.path.depth() > 0 || !movable_story(s, first.story) {
                return Err(CmdError::Disabled(
                    "only pictures in the body text, headers and footers (not in tables) can become a floating diagram"
                        .into(),
                ));
            }
            o.frame().map(|(_, _, f)| {
                let mut f = Float {
                    alt: Default::default(),
                    hyperlink: None,
                    regroup: 0,
                    ..f.clone()
                };
                f.set_spin(Spin::default());
                f
            })
        }
        _ => None,
    };
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for hit in &hits {
        let r = hit.spin.bounds(hit.rect);
        (x0, y0) = (x0.min(r.x), y0.min(r.y));
        (x1, y1) = (x1.max(r.right()), y1.max(r.bottom()));
    }
    let (w, h) = crate::cmd::smart_art::fitted(s, x1 - x0, y1 - y0);
    let spec = SmartArtSpec {
        items,
        ..SmartArtSpec::sample(layout)
    };
    let graphic = crate::cmd::smart_art::smart_art_graphic(
        spec,
        &s.doc.settings.theme_colors,
        &s.doc.media,
        w,
        h,
    );
    let out = graphic.smart_art.clone();
    let len = ew_doc::para::OBJ.len_utf8();
    for pos in picks.iter().rev() {
        s.doc.delete_range(
            pos,
            &Pos {
                off: pos.off + len,
                ..pos.clone()
            },
        )?;
    }
    let at = s.doc.clamp(&first);
    let diagram = InlineObject::Graphic {
        w,
        h,
        alt: String::new(),
        float: float.clone().unwrap_or_default(),
        graphic: std::sync::Arc::new(graphic),
    };
    s.doc
        .insert_object(&at, diagram, &ew_doc::CharProps::default())?;
    s.touch();
    let pos = if float.is_some() {
        move_object(s, at, Some(page as u64), x0, y0, (w, h))?
    } else {
        at
    };
    s.also_selected.clear();
    s.sel = Selection {
        anchor: pos.clone(),
        focus: Pos {
            off: pos.off + len,
            ..pos.clone()
        },
    };
    Ok(json!({"smartArt": out.as_deref(), "pos": crate::cmd::pos_json(&pos)}))
}

/// Split the selected group back into its pictures and shapes (Layout › Arrange › Ungroup), in
/// the places and sizes the group shows them, anchored where the group was. They stay
/// selected, so Group puts them back together.
pub(super) fn ungroup(s: &mut Session, _: &Value) -> CmdResult {
    let (pos, obj) =
        selected(s).ok_or_else(|| CmdError::Disabled("select a group first".into()))?;
    let InlineObject::Group { w, h, float, .. } = &obj else {
        return Err(CmdError::Disabled("select a group first".into()));
    };
    if holds_ink(&obj) {
        return Err(CmdError::Disabled(INK_GROUP.into()));
    }
    // Its offsets, explicit: the members are placed from the same anchor.
    let pos = if float.wrap == Wrap::Inline {
        if pos.path.depth() > 0 || !movable_story(s, pos.story) {
            return Err(CmdError::Disabled("only groups in the body text, headers and footers can be ungrouped in line with text".into()));
        }
        let hit = s
            .layout()
            .object(&pos, s.page_hint)
            .ok_or_else(|| CmdError::Failed("the object isn't laid out".into()))?;
        move_object(
            s,
            pos,
            Some(hit.page as u64),
            hit.rect.x,
            hit.rect.y,
            (*w, *h),
        )?
    } else {
        unalign(s)?;
        pos
    };
    let obj = s
        .doc
        .para_at(&pos)
        .and_then(|p| p.object_at(pos.off))
        .cloned()
        .ok_or_else(|| CmdError::Failed("object vanished".into()))?;
    let Some((w, h, float)) = obj.frame() else {
        return Err(CmdError::Failed("object vanished".into()));
    };
    let float = float.clone();
    // EasyWriter engine-gaps-shapes: the members share a tag, so Regroup finds them.
    let tag = super::layout::next_regroup_tag(s);
    // Each member where the group shows it: the group's turn moves its centre about the group's
    // centre and adds to its own turn.
    let members: Vec<InlineObject> = shown_members(&obj, [0.0, 0.0, w, h])
        .into_iter()
        .map(|([x, y, cw, ch], spin, c)| {
            let mut c = c.clone();
            let (mw, mh) = (cw.max(min_size(&c)), ch.max(min_size(&c)));
            c.set_size(mw, mh);
            // Grown to its smallest size about its centre, so it stays centred where it was.
            let (x, y) = (x - (mw - cw) / 2.0, y - (mh - ch) / 2.0);
            if let Some(f) = c.float_mut() {
                *f = Float {
                    x: (float.x + x).clamp(-MAX_OFFSET, MAX_OFFSET),
                    y: (float.y + y).clamp(-MAX_OFFSET, MAX_OFFSET),
                    regroup: tag,
                    ..placed(f, float.clone())
                };
                f.set_spin(spin);
            }
            c
        })
        .collect();
    if members.is_empty() {
        return Err(CmdError::Failed("the group is empty".into()));
    }
    let len = ew_doc::para::OBJ.len_utf8();
    s.doc.delete_range(
        &pos,
        &Pos {
            off: pos.off + len,
            ..pos.clone()
        },
    )?;
    let mut at = s.doc.clamp(&pos);
    let mut placed = Vec::new();
    for m in members {
        placed.push(at.clone());
        at = s.doc.insert_object(&at, m, &ew_doc::CharProps::default())?;
    }
    let first = placed.first().cloned().unwrap_or(pos);
    s.sel = Selection {
        anchor: first.clone(),
        focus: Pos {
            off: first.off + len,
            ..first
        },
    };
    s.also_selected = placed.into_iter().skip(1).collect();
    sel_result(s)
}

/// `own` placed where `place` puts a drawing in the text: `place`'s placement fields with `own`'s other fields, hidden
/// when either is.
fn placed(own: &Float, place: Float) -> Float {
    // Every field is named, so a field added to `Float` does not build until it is put on one side.
    let Float {
        wrap,
        wrap_text,
        h_rel,
        v_rel,
        x,
        y,
        h_align,
        v_align,
        dist,
        dist_top,
        dist_bottom,
        effect,
        wrap_polygon,
        outside_cell,
        z,
        id,
        rel_w,
        rel_h,
        regroup,
        hidden,
        rot: _,
        flip_h: _,
        flip_v: _,
        alt: _,
        crop_shape: _,
        outline: _,
        fx: _,
        kept_look: _,
        r#box: _,
        link: _,
        hyperlink: _,
    } = place;
    Float {
        wrap,
        wrap_text,
        h_rel,
        v_rel,
        x,
        y,
        h_align,
        v_align,
        dist,
        dist_top,
        dist_bottom,
        effect,
        wrap_polygon,
        outside_cell,
        z,
        id,
        rel_w,
        rel_h,
        regroup,
        hidden: hidden || own.hidden,
        ..own.clone()
    }
}
