// File > New templates (docs/plans/word/briefs/backstage.md; brief.md decision 12): our own Document content, no Word template
// copied. Each builds block JSON only, so createDraft merges it into newDocumentJson and the new Document keeps its attrs
// (codemap.md §7). Pure: Node tests load it.

const text = (t) => (t ? [{ type: 'text', text: t }] : undefined);
const para = (t, attrs) => ({ type: 'paragraph', ...(attrs && { attrs }), ...(t && { content: text(t) }) });
const h = (level) => (t) => ({ type: 'heading', attrs: { level }, content: text(t) });
const [h1, h2] = [h(1), h(2)];
/** `items` as a list: the bullets are the default numbering's num 1 and the numbers its num 2 (defaults.mjs DEFAULT_NUMBERING). */
const list = (numId) => (...items) => items.map((t) => para(t, { styleId: 'ListParagraph', numbering: { numId, ilvl: 0 } }));
const [bullets, numbered] = [list(1), list(2)];
/** A paragraph opening with `label` in bold. */
const labelled = (label, t) => ({ type: 'paragraph', content: [{ type: 'text', text: label, marks: [{ type: 'bold' }] }, ...(t ? text(` ${t}`) : [])] });
/** A grid whose first of `rows` (texts) is the heading row. */
const table = (...rows) => ({ type: 'table', attrs: { styleId: 'TableGrid' }, content: rows.map((cells, i) => ({
  type: 'tableRow', content: cells.map((t) => ({ type: 'tableCell', content: [i ? para(t) : labelled(t)] })),
})) });

/** Four left tab stops at equal steps across the text width of `sect` (points), the first a quarter step in, so options A to D
 * line up in four columns. */
export function quizStops(sect) {
  const width = sect.w - sect.margin.left - sect.margin.right;
  const r = (n) => Math.round(n * 20) / 20; // twentieths of a point, Word's twips
  const step = r(width / 4);
  const first = r(step / 4);
  return [0, 1, 2, 3].map((i) => ({ pos: r(first + i * step), align: 'left', leader: 'none' }));
}

const QUESTIONS = [
  ['Which planet is closest to the Sun?', ['Venus', 'Mercury', 'Mars', 'Earth']],
  ['How many sides does a hexagon have?', ['Five', 'Six', 'Seven', 'Eight']],
  ['Which gas do plants take in from the air?', ['Oxygen', 'Nitrogen', 'Carbon dioxide', 'Helium']],
];

/** The templates in New's order after Blank document: {id, label, desc, build(sect) → block JSON array}. */
export const TEMPLATES = [
  {
    id: 'report',
    label: 'Report',
    desc: 'A summary, the findings and what to do next.',
    build: () => [
      h1('Report title'),
      para('Prepared by your name for the team. Date of the report.'),
      h2('Summary'),
      para('Two or three sentences that say what the report found and what it recommends.'),
      h2('Background'),
      para('Why the work was done, and what was known before it started.'),
      h2('Findings'),
      ...bullets('The first finding, with the figure behind it.', 'The second finding.', 'The third finding.'),
      h2('Recommendations'),
      ...numbered('What should happen first.', 'What should happen next.'),
      h2('Next steps'),
      para('Who does what, and by when.'),
    ],
  },
  {
    id: 'letter',
    label: 'Letter',
    desc: 'Addresses, a greeting and a closing.',
    build: () => [
      para('Your name'),
      para('Street and number'),
      para('Town and postcode'),
      para(),
      para('Date'),
      para(),
      para("Recipient's name"),
      para('Their organisation'),
      para('Street and number'),
      para('Town and postcode'),
      para(),
      labelled('Subject of the letter'),
      para('Dear recipient,'),
      para('The first paragraph says why you are writing.'),
      para('The second paragraph gives the details the reader needs.'),
      para('The last paragraph says what you would like to happen next.'),
      para('Yours sincerely,'),
      para(),
      para('Your name'),
    ],
  },
  {
    id: 'minutes',
    label: 'Meeting minutes',
    desc: 'Who came, what was decided and who does what.',
    build: () => [
      h1('Meeting minutes'),
      labelled('Date:', 'date of the meeting'),
      labelled('Place:', 'room or call'),
      labelled('Chair:', 'name'),
      labelled('Minutes taken by:', 'name'),
      h2('Present'),
      para('Names of the people who came.'),
      h2('Apologies'),
      para('Names of the people who could not come.'),
      h2('Agenda'),
      ...numbered('Minutes of the last meeting', 'First topic', 'Second topic', 'Any other business'),
      h2('Decisions'),
      ...bullets('What was decided, and on which topic.'),
      h2('Actions'),
      table(['Action', 'Owner', 'Due'], ['What is to be done', 'Name', 'Date'], ['What is to be done', 'Name', 'Date']),
      h2('Next meeting'),
      para('Date, time and place.'),
    ],
  },
  {
    id: 'proposal',
    label: 'Proposal',
    desc: 'The need, the plan with its timing, and the cost.',
    build: () => [
      h1('Proposal title'),
      para('Prepared for the client or team. Prepared by your name. Date.'),
      h2('The need'),
      para('What the reader needs, in their own terms.'),
      h2('What we propose'),
      para('The work, and how it meets the need.'),
      h2('Plan and timing'),
      table(['Stage', 'What happens', 'When'], ['1', 'First stage', 'Date'], ['2', 'Second stage', 'Date'], ['3', 'Third stage', 'Date']),
      h2('Cost'),
      para('What the work costs, and what the price includes.'),
      h2('Why us'),
      para('The experience and results that make the team the right choice.'),
      h2('Next steps'),
      para('How the reader accepts the proposal, and what happens then.'),
    ],
  },
  {
    id: 'quiz',
    label: 'Multiple-choice quiz',
    desc: 'Numbered questions with options A to D on tab stops.',
    build: (sect) => {
      const tabs = quizStops(sect);
      return [
        para('Quiz', { styleId: 'Title' }),
        para('Name:'),
        ...QUESTIONS.flatMap(([q, opts], i) => [
          para(`${i + 1}. ${q}`, { spacing: { before: 12 } }),
          para(opts.map((o, j) => `\t${'ABCD'[j]}. ${o}`).join(''), { tabs }),
        ]),
      ];
    },
  },
];
