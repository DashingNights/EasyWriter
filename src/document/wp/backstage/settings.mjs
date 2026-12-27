// The document's own settings (File > Settings): what the engine's file.documentSettings and file.setDocumentSetting call them and
// what the app does. Pure: the page, its tool search entries, the canvas rows and node tests read them.

/** The switches in the page's order: [the engine's name, the label]. The first two are Proofing's, the others Compatibility's. */
export const DOCUMENT_SWITCHES = [
  ['hideSpellingErrors', 'Hide spelling errors in this document'],
  ['hideGrammaticalErrors', 'Hide grammar errors in this document'],
  ['doNotExpandShiftReturn', "Don't expand character spaces on a line that ends with Shift+Enter"],
  ['doNotUseHTMLParagraphAutoSpacing', "Don't use HTML paragraph auto spacing"],
];

export const COMPAT_LABEL = 'Lay out as if created in';
/** Its choices, newest first: [Word's compatibility mode, the label]. */
export const COMPAT_MODES = [[15, 'Word 2013 and later'], [14, 'Word 2010'], [12, 'Word 2007'], [11, 'Word 2003']];
/** The choice shown for a stored `mode`: the newest at or below it (a file may hold 13, or 16). */
export const compatShown = (mode) => (COMPAT_MODES.find(([m]) => m <= mode) ?? COMPAT_MODES.at(-1))[0];

export const PROTECTED = 'Stop protection on this document to change its settings.';
/** Why the settings `value` (file.documentSettings) cannot change now, or null; `state` is file.setDocumentSetting's own. */
export const settingsOff = (value, state) => (value?.protected ? PROTECTED : state?.enabled === false ? state.reason ?? 'This document is read-only.' : null);
