/** Filters and sorts paragraph, character, and linked styles into [{ value, label }] options. */
export function styleItems(sheet) {
  const raw = Array.isArray(sheet?.styles)
    ? sheet.styles
    : sheet?.list
      ? Object.entries(sheet.list).map(([id, s]) => ({ id, ...s }))
      : [];
  const list = raw.filter((s) => ['paragraph', 'character', 'linked'].includes(s.type ?? s.kind));
  list.sort((a, b) => String(a.name ?? a.id).toLowerCase().localeCompare(String(b.name ?? b.id).toLowerCase()));
  return list.map((s) => {
    const base = s.name || s.id;
    return { value: s.id, label: s.aliases ? `${base},${s.aliases}` : base };
  });
}
