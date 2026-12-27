use super::{
    Arc, BTreeMap, Blocks, Comment, DocxError, El, HashMap, HashSet, MAX_PARTS, MAX_SOURCES,
    MAX_TEMPLATE_PATH, NoteKind, NumFormat, Paragraph, PartKind, Reader, Rels, Seen, StoryCtx,
    Zoom, ZoomFit, int, math, on_off, para_block, props, tw, u32_of,
};

impl Reader<'_> {
    pub(super) fn read_settings(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else {
            return Ok(());
        };
        if let Some(b) = self
            .pkg
            .get(path)
            .filter(|b| crate::write::settings_has_unowned(b))
        {
            self.doc
                .passthrough
                .insert(crate::package::SETTINGS_ORIG.into(), Arc::new(b.to_vec()));
        }
        let rels = self.pkg.rels(path);
        let s = &mut self.doc.settings;
        for k in root.els() {
            match k.name.as_str() {
                // §17.15.1.6: the template, by a relationship (usually external) of the settings part.
                "w:attachedTemplate" => {
                    s.attached_template = k
                        .attr("r:id")
                        .and_then(|id| rels.by_id(id))
                        .map(|r| r.target.trim().to_string())
                        .filter(|t| !t.is_empty() && t.len() <= MAX_TEMPLATE_PATH);
                }
                "w:linkStyles" => s.link_styles = on_off(k),
                "w:stylePaneFormatFilter" => s.style_pane_filter = style_pane_filter(k),
                "w:stylePaneSortMethod" => {
                    s.style_pane_sort = k
                        .attr("w:val")
                        .filter(|v| v.chars().count() <= ew_doc::Settings::MAX_STYLE_PANE_SORT)
                        .map(str::to_string);
                }
                "w:gutterAtTop" => s.gutter_at_top = on_off(k),
                "w:hideSpellingErrors" => s.hide_spelling_errors = on_off(k),
                "w:hideGrammaticalErrors" => s.hide_grammatical_errors = on_off(k),
                "w:bookFoldPrinting" => s.book_fold = on_off(k),
                "w:bookFoldPrintingSheets" => {
                    if let Some(v) = k.attr("w:val").and_then(u32_of) {
                        s.book_fold_sheets = v.min(32_767);
                    }
                }
                "w:printTwoOnOne" => s.two_on_one = on_off(k),
                "w:removePersonalInformation" => s.remove_personal_info = on_off(k),
                "w:removeDateAndTime" => s.remove_date_time = on_off(k),
                "w:compat" => {
                    s.allow_space_of_same_style_in_table = k
                        .child("w:allowSpaceOfSameStyleInTable")
                        .is_some_and(on_off);
                    // Only Word's own setting: another `w:uri` names a different application's.
                    let mode = k
                        .children("w:compatSetting")
                        .find(|c| {
                            c.attr("w:name") == Some("compatibilityMode")
                                && c.attr("w:uri")
                                    .is_none_or(|u| u == "http://schemas.microsoft.com/office/word")
                        })
                        .and_then(|c| c.attr("w:val"));
                    if let Some(m) = mode.and_then(u32_of) {
                        s.compat_mode = m.clamp(11, 99);
                    }
                    s.sum_paragraph_spacing =
                        k.children("w:doNotUseHTMLParagraphAutoSpacing").any(on_off);
                    s.do_not_expand_shift_return =
                        k.children("w:doNotExpandShiftReturn").any(on_off);
                }
                "w:trackRevisions" => s.track_changes = on_off(k),
                "w:mailMerge" => s.mail_merge = read_mail_merge(k, &rels),
                "w:doNotTrackMoves" => s.track_moves = !on_off(k),
                "w:defaultTabStop" => {
                    if let Some(v) = tw(k, "w:val").filter(|v| *v > 0.0) {
                        s.default_tab = v.clamp(1.0, 1584.0);
                    }
                }
                "w:evenAndOddHeaders" => s.even_odd_headers = on_off(k),
                "w:doNotShadeFormData" => s.no_form_shading = on_off(k),
                "w:drawingGridHorizontalSpacing" | "w:drawingGridVerticalSpacing" => {
                    if let Some(v) = tw(k, "w:val").filter(|v| *v > 0.0) {
                        let v = v.clamp(0.5, 1584.0);
                        if k.name == "w:drawingGridHorizontalSpacing" {
                            s.grid_h = v
                        } else {
                            s.grid_v = v
                        }
                    }
                }
                "w:doNotUseMarginsForDrawingGridOrigin"
                | "w:drawingGridHorizontalOrigin"
                | "w:drawingGridVerticalOrigin"
                | "w:displayHorizontalDrawingGridEvery"
                | "w:displayVerticalDrawingGridEvery" => read_grid_show(k, s),
                "m:mathPr" => s.math = Some(math::read_math_pr(k)),
                "w:mirrorMargins" => s.mirror_margins = on_off(k),
                "w:autoHyphenation" => s.auto_hyphenation = on_off(k),
                "w:doNotHyphenateCaps" => s.hyphenate_caps = !on_off(k),
                "w:hyphenationZone" => {
                    if let Some(v) = tw(k, "w:val").filter(|v| v.is_finite() && *v >= 0.0) {
                        s.hyphenation_zone = v.min(1584.0);
                    }
                }
                "w:consecutiveHyphenLimit" => {
                    if let Some(v) = k.attr("w:val").and_then(u32_of) {
                        s.consecutive_hyphen_limit = v.min(32_767);
                    }
                }
                "w:footnotePr" => {
                    if let Some(f) = k.child_val("w:numFmt") {
                        s.footnote_format = NumFormat::from_ooxml(f);
                    }
                    s.footnote_pr = props::note_pr(k, false);
                }
                "w:endnotePr" => {
                    if let Some(f) = k.child_val("w:numFmt") {
                        s.endnote_format = NumFormat::from_ooxml(f);
                    }
                    s.endnote_pr = props::note_pr(k, false);
                }
                "w:documentProtection" => read_protection(k, s),
                "w:zoom" => {
                    let percent = k
                        .attr("w:percent")
                        .and_then(|v| u32_of(v.trim_end_matches('%')))
                        .unwrap_or(100)
                        .clamp(10, 500);
                    let fit = match k.attr("w:val") {
                        Some("fullPage") => Some(ZoomFit::OnePage),
                        Some("bestFit") => Some(ZoomFit::PageWidth),
                        Some("textFit") => Some(ZoomFit::TextWidth),
                        _ => None,
                    };
                    s.zoom =
                        Some(Zoom { percent, fit }).filter(|z| z.percent != 100 || z.fit.is_some());
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub(super) fn read_notes(&mut self, path: &str, foot: bool) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else {
            return Ok(());
        };
        let rels = self.pkg.rels(path);
        let tag = if foot { "w:footnote" } else { "w:endnote" };
        for n in root.children(tag) {
            match n.attr("w:type") {
                None | Some("normal") => {}
                Some(t @ ("separator" | "continuationSeparator" | "continuationNotice")) => {
                    self.read_note_sep(n, &rels, foot, t);
                    continue;
                }
                Some(_) => continue,
            }
            let Some(fid) = n.attr("w:id").and_then(int) else {
                continue;
            };
            if self.doc.parts.len() >= MAX_PARTS {
                break;
            }
            // Reserve the id first: the note's own reference mark points at it.
            let (pk, kind) = if foot {
                (PartKind::Footnote, NoteKind::Footnote)
            } else {
                (PartKind::Endnote, NoteKind::Endnote)
            };
            let id = self.doc.add_part(pk, Blocks::new());
            let mut sc = StoryCtx::default();
            let mut blocks = Blocks::new();
            self.current_note = Some((kind, id));
            self.read_blocks(&mut sc, n, &rels, &mut blocks, 0);
            self.flush_pending(&mut sc, &mut blocks);
            self.current_note = None;
            if let Some(p) = self.doc.parts.get_mut(&id)
                && !blocks.is_empty()
            {
                p.blocks = blocks;
            }
            if foot {
                self.footnotes.insert(fid, id);
            } else {
                self.endnotes.insert(fid, id);
            }
        }
        Ok(())
    }

    /// A document's own separator, continuation separator or continuation notice (`kind`, the
    /// note's `w:type`) for its footnotes or endnotes. The first of each kind counts.
    fn read_note_sep(&mut self, n: &El, rels: &Rels, foot: bool, kind: &str) {
        let seps = if foot {
            &self.doc.footnote_separators
        } else {
            &self.doc.endnote_separators
        };
        let taken = match kind {
            "separator" => seps.separator.is_some(),
            "continuationSeparator" => seps.continuation_separator.is_some(),
            _ => seps.continuation_notice.is_some(),
        };
        if taken {
            return;
        }
        let mut sc = StoryCtx::default();
        let mut blocks = Blocks::new();
        self.in_note_sep = true;
        self.read_blocks(&mut sc, n, rels, &mut blocks, 0);
        self.flush_pending(&mut sc, &mut blocks);
        self.in_note_sep = false;
        if blocks.is_empty() {
            blocks.push(para_block(Paragraph::new()));
        }
        let seps = if foot {
            &mut self.doc.footnote_separators
        } else {
            &mut self.doc.endnote_separators
        };
        let slot = match kind {
            "separator" => &mut seps.separator,
            "continuationSeparator" => &mut seps.continuation_separator,
            _ => &mut seps.continuation_notice,
        };
        *slot = Some(blocks);
    }

    /// The extended properties a save carries over ([`crate::package::APP_KEPT_PROPS`]).
    pub(super) fn read_app(&mut self, path: &str) {
        let Ok(Some(root)) = self.xml(path) else {
            return;
        };
        let mut kept = String::new();
        for e in root.els() {
            let name = e.local();
            let value = e.text();
            if crate::package::APP_KEPT_PROPS.contains(&name)
                && value.len() <= 2048
                && !value.contains(['\t', '\n'])
            {
                kept.push_str(&format!("{name}\t{value}\n"));
            }
        }
        if !kept.is_empty() {
            self.doc
                .passthrough
                .insert(crate::package::APP_KEPT.into(), Arc::new(kept.into_bytes()));
        }
    }

    pub(super) fn read_comments(
        &mut self,
        path: &str,
        ext: Option<&str>,
        ids: Option<&str>,
        cex: Option<&str>,
    ) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else {
            return Ok(());
        };
        let rels = self.pkg.rels(path);
        let mut by_para: HashMap<String, u32> = HashMap::new();
        let mut next_id = 0u32;
        let mut entries: BTreeMap<u32, Comment> = BTreeMap::new();
        // Ids given before this part, looked up rather than scanned for every generated id: a
        // scan per comment made many non-numeric ids quadratic (#3692). Ids given here are in
        // `entries`.
        let given: HashSet<u32> = self.comment_map.values().copied().collect();
        for c in root.children("w:comment") {
            if self.doc.parts.len() >= MAX_PARTS {
                break;
            }
            let file_id = c.attr("w:id").unwrap_or("").to_string();
            if self.comment_map.contains_key(&file_id) {
                continue;
            }
            let id = match file_id.parse::<u32>() {
                Ok(v) if !entries.contains_key(&v) => v,
                _ => {
                    while entries.contains_key(&next_id) || given.contains(&next_id) {
                        next_id += 1;
                    }
                    next_id
                }
            };
            let mut sc = StoryCtx::default();
            let mut blocks = Blocks::new();
            self.read_blocks(&mut sc, c, &rels, &mut blocks, 0);
            self.flush_pending(&mut sc, &mut blocks);
            let part = self.doc.add_part(PartKind::Comment, blocks);
            if let Some(pid) = c.children("w:p").last().and_then(|p| p.attr("w14:paraId")) {
                by_para.insert(pid.to_string(), id);
            }
            entries.insert(
                id,
                Comment {
                    author: c.attr("w:author").unwrap_or("").to_string(),
                    initials: c.attr("w:initials").unwrap_or("").to_string(),
                    date: c.attr("w:date").unwrap_or("").to_string(),
                    parent: None,
                    resolved: false,
                    part,
                    ..Default::default()
                },
            );
            self.comment_map.insert(file_id, id);
        }
        if let Some(ext) = ext
            && let Ok(Some(x)) = self.xml(ext)
        {
            for e in x.els().filter(|e| e.local() == "commentEx") {
                let Some(cid) = e.attr("w15:paraId").and_then(|p| by_para.get(p)).copied() else {
                    continue;
                };
                let parent = e
                    .attr("w15:paraIdParent")
                    .and_then(|p| by_para.get(p))
                    .copied()
                    .filter(|p| *p != cid);
                let done = e.attr("w15:done").is_some_and(|v| v == "1" || v == "true");
                if let Some(c) = entries.get_mut(&cid) {
                    c.parent = parent;
                    c.resolved = done;
                }
            }
        }
        // Durable ids (by paragraph id) and UTC dates (by durable id), which the writer
        // carries over (`write_comment_ids`). Their namespaces (w16cid, w16cex) have no canonical
        // prefix here, so attributes are found by local name.
        let local = |e: &crate::xml::El, name: &str| -> Option<String> {
            e.attrs
                .iter()
                .find(|(k, _)| k.rsplit(':').next() == Some(name))
                .map(|(_, v)| v.clone())
        };
        let mut by_durable: HashMap<String, u32> = HashMap::new();
        if let Some(ids) = ids
            && let Ok(Some(x)) = self.xml(ids)
        {
            for e in x.els().filter(|e| e.local() == "commentId") {
                let Some(cid) = local(e, "paraId").and_then(|p| by_para.get(&p).copied()) else {
                    continue;
                };
                let Some(durable) =
                    local(e, "durableId").filter(|d| crate::write::durable_id_ok(d))
                else {
                    continue;
                };
                if let Some(c) = entries.get_mut(&cid) {
                    c.durable_id = Some(durable.to_ascii_uppercase());
                    by_durable.insert(durable.to_ascii_uppercase(), cid);
                }
            }
        }
        if let Some(cex) = cex
            && let Ok(Some(x)) = self.xml(cex)
        {
            for e in x.els().filter(|e| e.local() == "commentExtensible") {
                let Some(cid) = local(e, "durableId")
                    .and_then(|d| by_durable.get(&d.to_ascii_uppercase()).copied())
                else {
                    continue;
                };
                let date = local(e, "dateUtc").filter(|d| {
                    d.len() <= 40
                        && d.chars()
                            .all(|c| c.is_ascii_alphanumeric() || ":-.+".contains(c))
                });
                if let (Some(c), Some(date)) = (entries.get_mut(&cid), date) {
                    c.date_utc = Some(date);
                }
            }
        }
        self.doc.comments = entries;
        Ok(())
    }

    /// Sources from a `b:Sources` custom XML part (other custom XML is left alone); at most
    /// [`MAX_SOURCES`] in all, and the document's citation style from `StyleName`.
    pub(super) fn read_bibliography(
        &mut self,
        path: &str,
        seen: &mut Seen,
    ) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else {
            return Ok(());
        };
        if root.local() != "Sources" {
            return Ok(());
        }
        let room = MAX_SOURCES.saturating_sub(self.doc.sources.len());
        let bib = crate::bibliography::parse(&root, seen, room);
        if self.doc.settings.bib_style.is_none() {
            self.doc.settings.bib_style = bib.style;
        }
        self.doc.sources.extend(bib.sources);
        Ok(())
    }

    pub(super) fn read_core(&mut self, path: &str) {
        let Ok(Some(root)) = self.xml(path) else {
            return;
        };
        let c = &mut self.doc.core;
        for k in root.els() {
            let t = k.text().trim().to_string();
            match k.name.as_str() {
                "dc:title" => c.title = t,
                "dc:subject" => c.subject = t,
                "dc:creator" => c.creator = t,
                "cp:keywords" => c.keywords = t,
                "dc:description" => c.description = t,
                "cp:lastModifiedBy" => c.last_modified_by = t,
                "cp:revision" => c.revision = u32_of(&t).unwrap_or(0),
                "dcterms:created" => c.created = t,
                "dcterms:modified" => c.modified = t,
                "cp:category" => c.category = t,
                _ => {}
            }
        }
    }
}

/// `w:stylePaneFormatFilter`'s named attributes (ECMA-376 §17.15.1.85) in the order Word writes them, each with its bit.
/// 0x0010 has none.
pub(crate) const STYLE_PANE_FILTER_BITS: [(&str, u16); 15] = [
    ("w:allStyles", 0x0001),
    ("w:customStyles", 0x0002),
    ("w:latentStyles", 0x0004),
    ("w:stylesInUse", 0x0008),
    ("w:headingStyles", 0x0020),
    ("w:numberingStyles", 0x0040),
    ("w:tableStyles", 0x0080),
    ("w:directFormattingOnRuns", 0x0100),
    ("w:directFormattingOnParagraphs", 0x0200),
    ("w:directFormattingOnNumbering", 0x0400),
    ("w:directFormattingOnTables", 0x0800),
    ("w:clearFormatting", 0x1000),
    ("w:top3HeadingStyles", 0x2000),
    ("w:visibleStyles", 0x4000),
    ("w:alternateStyleNames", 0x8000),
];

/// The filter's bits as Word reads them: with any named attribute present, every bit but 0x0010 less each named one that
/// is off, and `w:val` unread; with none, `w:val` as hexadecimal less 0x0010. None for an element with neither, or with
/// a `w:val` that is not hexadecimal.
fn style_pane_filter(k: &El) -> Option<u16> {
    let off = |v: &str| matches!(v.trim(), "0" | "false" | "off");
    let mut named = STYLE_PANE_FILTER_BITS
        .iter()
        .filter_map(|(name, bit)| k.attr(name).map(|v| (off(v), bit)))
        .peekable();
    if named.peek().is_some() {
        return Some(
            named
                .filter(|(off, _)| *off)
                .fold(!0x0010, |bits, (_, bit)| bits & !bit),
        );
    }
    let val = k.attr("w:val")?;
    u16::from_str_radix(val.trim(), 16)
        .ok()
        .map(|bits| bits & !0x0010)
}

/// The password hash attributes of `w:documentProtection` that are kept (ECMA-376 §17.15.1.29:
/// the current `algorithmName`/`hashValue`/`saltValue`/`spinCount`, and the older transitional
/// `crypt*`/`hash`/`salt` set).
pub(crate) const PROTECTION_HASH_ATTRS: [&str; 16] = [
    "w:algorithmName",
    "w:hashValue",
    "w:saltValue",
    "w:spinCount",
    "w:cryptProviderType",
    "w:cryptAlgorithmClass",
    "w:cryptAlgorithmType",
    "w:cryptAlgorithmSid",
    "w:cryptSpinCount",
    "w:cryptProvider",
    "w:algIdExt",
    "w:algIdExtSource",
    "w:cryptProviderTypeExt",
    "w:cryptProviderTypeExtSource",
    "w:hash",
    "w:salt",
];

/// Restrict Editing (`w:documentProtection`, §17.15.1.29): the editing restriction, whether
/// formatting is limited to unlocked styles, and the password hash. Only enforced protection is
/// kept; a hostile attribute value can't be longer than a hash needs.
/// EasyWriter engine-tools-2: the drawing grid's origin and the lines it shows (Grid and Guides), one setting at a time.
fn read_grid_show(k: &El, s: &mut ew_doc::Settings) {
    let g = s.grid_show.get_or_insert_with(ew_doc::GridShow::default);
    let every = || k.attr("w:val").and_then(u32_of).map(|v| v.min(127));
    match k.name.as_str() {
        "w:doNotUseMarginsForDrawingGridOrigin" => g.use_margins = !on_off(k),
        "w:drawingGridHorizontalOrigin" => {
            g.x = tw(k, "w:val")
                .filter(|v| v.is_finite())
                .map_or(g.x, |v| v.clamp(0.0, 1584.0))
        }
        "w:drawingGridVerticalOrigin" => {
            g.y = tw(k, "w:val")
                .filter(|v| v.is_finite())
                .map_or(g.y, |v| v.clamp(0.0, 1584.0))
        }
        "w:displayHorizontalDrawingGridEvery" => g.every_h = every().unwrap_or(g.every_h),
        _ => g.every_v = every().unwrap_or(g.every_v),
    }
}

fn read_protection(k: &El, s: &mut ew_doc::Settings) {
    let on = |v: &str| !matches!(v, "0" | "false" | "off");
    if !k.attr("w:enforcement").is_some_and(on) {
        return;
    }
    let edit = k
        .attr("w:edit")
        .filter(|e| matches!(*e, "readOnly" | "comments" | "trackedChanges" | "forms"));
    let formatting = k.attr("w:formatting").is_some_and(on);
    if edit.is_none() && !formatting {
        return;
    }
    s.protection = Some(edit.unwrap_or("none").to_string());
    s.protect_formatting = formatting;
    s.protect_hash = PROTECTION_HASH_ATTRS
        .iter()
        .filter_map(|n| {
            k.attr(n)
                .filter(|v| !v.is_empty() && v.len() <= 1024)
                .map(|v| (n.to_string(), v.to_string()))
        })
        .collect();
}

/// §17.14: a mail merge main document's merge (`w:mailMerge`): its kind, the data source's file name, whether the merged data
/// shows and the record shown. Word links the list's file, so the records are not in the package: the merge opens with no list.
fn read_mail_merge(k: &El, rels: &Rels) -> Option<ew_doc::mail_merge::MailMerge> {
    let kind = match k
        .child("w:mainDocumentType")
        .and_then(|t| t.attr("w:val"))?
    {
        "catalog" => "directory",
        "envelopes" => "envelopes",
        "mailingLabels" => "labels",
        "email" => "emails",
        _ => "letters",
    };
    let source = k
        .child("w:dataSource")
        .and_then(|d| d.attr("r:id"))
        .and_then(|id| rels.by_id(id))
        .map(|r| {
            r.target
                .trim()
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("")
                .to_string()
        })
        .unwrap_or_default();
    let record = k
        .child("w:activeRecord")
        .and_then(|r| r.attr("w:val"))
        .and_then(u32_of)
        .unwrap_or(1);
    Some(ew_doc::mail_merge::MailMerge {
        kind: kind.into(),
        source: source.chars().take(260).collect(),
        preview: k.child("w:viewMergedData").is_some_and(on_off),
        record: record.saturating_sub(1),
        ..Default::default()
    })
}
