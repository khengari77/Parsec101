// CodeMirror 6 for Parsec101, called from Rust through ui/src/bridge/codemirror.rs.
// build.mjs bundles this file and CodeMirror into dist/p101-codemirror.js;
// nothing is loaded from a CDN.
//
// Offsets. Every `from`, `to` and caret position this module takes is in
// UTF-16 code units, CodeMirror's own unit. The trace counts code points;
// the Rust side converts them (ui/src/derive.rs, `cp_to_utf16`) before
// calling here. The one exception is a diagnostic given as `{ line, column }`
// (MicroHs's compile errors): its column counts code points from 1, and
// `posOfLineColumn` below converts it. `cpToUtf16` is exported for code that
// needs the same conversion in JavaScript.
//
// Data crosses the boundary as JSON strings, so the Rust side needs no
// serde-wasm-bindgen.

import { EditorState, Compartment, StateEffect, StateField, RangeSetBuilder, Prec } from '@codemirror/state';
import {
  EditorView, Decoration, WidgetType, keymap, lineNumbers, highlightActiveLine,
  highlightActiveLineGutter, drawSelection, highlightSpecialChars, placeholder as placeholderExt,
  showTooltip,
} from '@codemirror/view';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import {
  StreamLanguage, syntaxHighlighting, HighlightStyle, bracketMatching, indentUnit,
} from '@codemirror/language';
import { lintGutter, setDiagnostics } from '@codemirror/lint';
import { searchKeymap, highlightSelectionMatches } from '@codemirror/search';
import { closeBrackets, closeBracketsKeymap } from '@codemirror/autocomplete';
import { haskell } from '@codemirror/legacy-modes/mode/haskell';
import { tags as t } from '@lezer/highlight';

// ---- Look: the design tokens (ui/style/theme.css), so light and dark follow it ----

const p101Highlight = HighlightStyle.define([
  { tag: t.keyword, color: 'var(--p101-syn-keyword)' },
  { tag: [t.typeName, t.className, t.namespace], color: 'var(--p101-syn-type)' },
  { tag: [t.string, t.character, t.special(t.string)], color: 'var(--p101-syn-string)' },
  { tag: [t.number, t.integer, t.float, t.bool], color: 'var(--p101-syn-number)' },
  { tag: [t.comment, t.lineComment, t.blockComment], color: 'var(--p101-syn-comment)', fontStyle: 'italic' },
  { tag: [t.operator, t.punctuation], color: 'var(--p101-syn-operator)' },
  { tag: [t.definition(t.variableName), t.function(t.variableName)], color: 'var(--p101-syn-defn)' },
  { tag: t.invalid, color: 'var(--p101-syn-keyword)', textDecoration: 'underline wavy' },
]);

const p101Theme = EditorView.theme({
  '&': {
    color: 'var(--p101-text)',
    backgroundColor: 'var(--p101-surface)',
    fontSize: 'var(--p101-text-md)',
  },
  '.cm-scroller': { fontFamily: 'var(--p101-font-mono)', lineHeight: 'var(--p101-leading-code)' },
  '.cm-content': { caretColor: 'var(--p101-text)' },
  '.cm-cursor, .cm-dropCursor': { borderLeftColor: 'var(--p101-text)' },
  '&.cm-focused': { outline: '2px solid var(--p101-focus-ring)', outlineOffset: '-2px' },
  '.cm-gutters': {
    backgroundColor: 'var(--p101-surface-2)',
    color: 'var(--p101-text-faint)',
    borderRight: 'var(--p101-hairline)',
    fontSize: 'var(--p101-text-xs)',
  },
  '.cm-activeLine': { backgroundColor: 'color-mix(in srgb, var(--p101-accent-soft) 45%, transparent)' },
  '.cm-activeLineGutter': { backgroundColor: 'var(--p101-accent-soft)', color: 'var(--p101-text)' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, ::selection':
    { backgroundColor: 'color-mix(in srgb, var(--p101-accent) 28%, transparent)' },
  '.cm-matchingBracket, &.cm-focused .cm-matchingBracket': {
    backgroundColor: 'transparent', outline: '1px solid var(--p101-border-strong)',
  },
  '.cm-selectionMatch': { backgroundColor: 'color-mix(in srgb, var(--p101-accent-soft) 70%, transparent)' },
  '.cm-placeholder': { color: 'var(--p101-text-faint)' },
  '.cm-tooltip': { backgroundColor: 'var(--p101-surface)', color: 'var(--p101-text)', border: 'var(--p101-hairline)' },
  '.cm-tooltip.cm-tooltip-hover, .cm-tooltip.cm-tooltip-lint': {
    borderRadius: 'var(--p101-radius-md)', boxShadow: 'var(--p101-shadow-2)', fontSize: 'var(--p101-text-sm)',
  },
  '.cm-diagnostic': { fontFamily: 'var(--p101-font-ui)', whiteSpace: 'pre-wrap' },
  '.cm-diagnostic-error': { borderLeftColor: 'var(--p101-fail-line)' },
  '.cm-lintRange-error': { backgroundImage: 'none', textDecoration: 'underline wavy var(--p101-fail-line)', textDecorationSkipInk: 'none', textUnderlineOffset: '3px' },
  '.cm-lint-marker': { width: '8px', height: '8px', margin: '0 auto' },
  '.cm-lint-marker-error': { content: 'none', borderRadius: '50%', backgroundColor: 'var(--p101-fail-line)' },
  '.cm-lint-marker-warning': { content: 'none', borderRadius: '50%', backgroundColor: 'var(--p101-warn-line)' },
  '.cm-gutter-lint': { width: '14px' },
  '.cm-gutter-lint .cm-gutterElement': { display: 'flex', alignItems: 'center', padding: '0 3px' },
  '.p101-tooltip-card': { display: 'grid', gap: 'var(--p101-space-1)', padding: 'var(--p101-space-2) var(--p101-space-3)', maxWidth: '320px' },
});

// The test string editor: the larger type and padding of `.p101-teststring`
// (DESIGN.md, "Test string").
const p101TestStringTheme = EditorView.theme({
  '&': { fontSize: 'var(--p101-text-lg)', height: '100%' },
  '.cm-content': { padding: 'var(--p101-space-4) var(--p101-space-5)' },
  '.cm-line': { padding: '0' },
  '.cm-scroller': { lineHeight: 'var(--p101-leading-code)' },
});

/** The hover card's DOM: `label :: range`, and `data-meta` under it. */
function cardDom(attrs) {
  const dom = document.createElement('div');
  dom.className = 'p101-tooltip-card';
  const sig = dom.appendChild(document.createElement('span'));
  sig.className = 'p101-sig';
  const name = sig.appendChild(document.createElement('bdi'));
  name.className = 'p101-sig-name';
  name.textContent = attrs['data-label'];
  sig.append(' ');
  const op = sig.appendChild(document.createElement('span'));
  op.className = 'p101-sig-op';
  op.textContent = '::';
  sig.append(' ');
  const ty = sig.appendChild(document.createElement('span'));
  ty.className = 'p101-sig-type';
  ty.textContent = attrs['data-range'] || '';
  if (attrs['data-meta']) {
    const meta = dom.appendChild(document.createElement('div'));
    meta.className = 'p101-tooltip-meta';
    meta.textContent = attrs['data-meta'];
  }
  return dom;
}

// The hover card for the span mark under the pointer (the test string). Set
// from `markEvent`, not CodeMirror's hoverTooltip: the marks re-render as
// the hover changes their class, which hoverTooltip can't follow.
const setCardEffect = StateEffect.define();
const cardField = StateField.define({
  create: () => null,
  update(card, tr) {
    for (const e of tr.effects) if (e.is(setCardEffect)) card = e.value;
    return card && tr.docChanged ? null : card;
  },
  provide: (f) => showTooltip.from(f, (card) => card && {
    pos: card.from,
    end: card.to,
    above: false,
    create: () => ({ dom: cardDom(card.attrs) }),
  }),
});

/** The UTF-16 offset of code point `cp` in `text` (clamped to its end). */
export function cpToUtf16(text, cp) {
  let units = 0;
  let seen = 0;
  for (const ch of text) {
    if (seen >= cp) break;
    units += ch.length;
    seen += 1;
  }
  return units;
}

/** The UTF-16 offset of a 1-based line and a 1-based column in code points. */
function posOfLineColumn(doc, line, column) {
  const l = doc.line(Math.min(Math.max(line || 1, 1), doc.lines));
  return l.from + Math.min(cpToUtf16(l.text, Math.max((column || 1) - 1, 0)), l.length);
}

// ---- Marks: spans and other ranges, as a replaceable decoration set ----

const setMarksEffect = StateEffect.define();

const marksField = StateField.define({
  create: () => Decoration.none,
  update(marks, tr) {
    let next = marks.map(tr.changes);
    for (const e of tr.effects) if (e.is(setMarksEffect)) next = e.value;
    return next;
  },
  provide: (f) => EditorView.decorations.from(f),
});

/** marks: [{ from, to, class, attrs? }], UTF-16. Empty ranges are skipped. */
function buildMarks(doc, marks) {
  const len = doc.length;
  const ranges = [];
  for (const m of marks) {
    const from = Math.max(0, Math.min(m.from, len));
    const to = Math.max(0, Math.min(m.to, len));
    if (to <= from) continue;
    const spec = { class: m.class || '' };
    if (m.attrs && Object.keys(m.attrs).length) spec.attributes = m.attrs;
    ranges.push(Decoration.mark(spec).range(from, to));
  }
  // Nested spans: CodeMirror wants them sorted by from, then by startSide.
  return Decoration.set(ranges, true);
}

// ---- The caret marker: a zero-width widget at one position ----

class CaretWidget extends WidgetType {
  constructor(cls) { super(); this.cls = cls; }
  eq(other) { return other.cls === this.cls; }
  toDOM() {
    const el = document.createElement('span');
    el.className = this.cls;
    el.setAttribute('aria-hidden', 'true');
    return el;
  }
  ignoreEvent() { return true; }
}

const setCaretEffect = StateEffect.define();

const caretField = StateField.define({
  create: () => Decoration.none,
  update(caret, tr) {
    let next = caret.map(tr.changes);
    for (const e of tr.effects) if (e.is(setCaretEffect)) next = e.value;
    return next;
  },
  provide: (f) => EditorView.decorations.from(f),
});

function buildCaret(doc, pos, cls) {
  if (pos === null || pos === undefined || pos < 0) return Decoration.none;
  const at = Math.min(pos, doc.length);
  const b = new RangeSetBuilder();
  b.add(at, at, Decoration.widget({ widget: new CaretWidget(cls || 'p101-caret'), side: 1 }));
  return b.finish();
}

// ---- The editor ----

/**
 * An editor in `parent`. `optionsJson` is
 * `{ doc, language: "haskell" | "plain", readOnly, lineNumbers, placeholder, label }`;
 * every field is optional. `onChange(text)` is called after each change the
 * user makes (not after `setText`).
 */
export class P101Editor {
  constructor(parent, optionsJson, onChange) {
    const o = JSON.parse(optionsJson || '{}');
    this.onChange = onChange;
    this.quiet = false;
    this.marks = [];
    this.onMark = null;
    this.hoveredSpan = null;
    this.readOnly = new Compartment();
    const exts = [
      highlightSpecialChars(),
      history(),
      drawSelection(),
      bracketMatching(),
      closeBrackets(),
      highlightSelectionMatches(),
      p101Theme,
      syntaxHighlighting(p101Highlight),
      indentUnit.of('  '),
      keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...searchKeymap, ...historyKeymap, indentWithTab]),
      // Arabic, Hebrew and mixed text: each line takes the direction of its
      // first strong character.
      EditorView.perLineTextDirection.of(true),
      marksField,
      caretField,
      // Ctrl/Cmd+Enter is the page's "run now": don't insert a line for it.
      Prec.highest(keymap.of([{ key: 'Mod-Enter', run: () => true }])),
      EditorView.domEventHandlers({
        mousemove: (ev) => this.markEvent('hover', ev),
        mouseleave: () => this.markEvent('leave', null),
        click: (ev) => this.markEvent('click', ev),
      }),
      this.readOnly.of(readOnlyExts(!!o.readOnly)),
      EditorView.updateListener.of((u) => {
        if (u.docChanged && !this.quiet && this.onChange) this.onChange(u.state.doc.toString());
      }),
    ];
    if (o.lineNumbers !== false) exts.push(lineNumbers(), highlightActiveLineGutter(), lintGutter());
    if (o.lineNumbers !== false) exts.push(highlightActiveLine());
    if (o.language === 'haskell') exts.push(StreamLanguage.define(haskell));
    if (o.placeholder) exts.push(placeholderExt(o.placeholder));
    if (o.label) exts.push(EditorView.contentAttributes.of({ 'aria-label': o.label }));
    if (o.variant === 'teststring') exts.push(p101TestStringTheme, cardField);
    this.view = new EditorView({ state: EditorState.create({ doc: o.doc || '', extensions: exts }), parent });
  }

  getText() { return this.view.state.doc.toString(); }

  /** Replaces the whole text without calling onChange. Keeps the cursor if it still fits. */
  setText(text) {
    if (text === this.getText()) return;
    const head = Math.min(this.view.state.selection.main.head, text.length);
    this.quiet = true;
    try {
      // The marks last set may have been meant for this text (Leptos can
      // sync marks before text), so build them again against it.
      const effects = this.marks.length ? [setMarksEffect.of(buildMarks(EditorState.create({ doc: text }).doc, this.marks))] : [];
      this.view.dispatch({ changes: { from: 0, to: this.view.state.doc.length, insert: text }, selection: { anchor: head }, effects });
    } finally {
      this.quiet = false;
    }
  }

  setReadOnly(on) { this.view.dispatch({ effects: this.readOnly.reconfigure(readOnlyExts(on)) }); }

  /** marksJson: `[{ from, to, class, attrs? }]` in UTF-16, replacing the previous marks. */
  setMarks(marksJson) {
    const marks = JSON.parse(marksJson || '[]');
    this.marks = marks;
    this.view.dispatch({ effects: setMarksEffect.of(buildMarks(this.view.state.doc, marks)) });
  }

  /**
   * diagsJson: `[{ from?, to?, line?, column?, severity?, message }]`. Give
   * `from`/`to` in UTF-16, or `line`/`column` from 1 (column in code points);
   * with neither, the diagnostic covers the first line. severity: "error"
   * (default), "warning" or "info".
   */
  setDiagnostics(diagsJson) {
    const doc = this.view.state.doc;
    const diags = JSON.parse(diagsJson || '[]').map((d) => {
      let from;
      let to;
      if (typeof d.from === 'number') {
        from = Math.min(d.from, doc.length);
        to = Math.min(typeof d.to === 'number' ? d.to : from, doc.length);
      } else if (d.line) {
        from = posOfLineColumn(doc, d.line, d.column);
        to = d.column ? Math.min(from + 1, doc.lineAt(from).to) : doc.lineAt(from).to;
      } else {
        from = 0;
        to = doc.line(1).to;
      }
      return { from, to: Math.max(from, to), severity: d.severity || 'error', message: d.message || '' };
    });
    this.view.dispatch(setDiagnostics(this.view.state, diags));
  }

  /** A caret marker (a span with class `cls`, default `p101-caret`) at UTF-16 `pos`; a negative pos removes it. */
  setCaret(pos, cls) {
    this.view.dispatch({ effects: setCaretEffect.of(buildCaret(this.view.state.doc, pos, cls)) });
  }

  /** Selects UTF-16 [from, to) and scrolls it into view. */
  select(from, to) {
    const len = this.view.state.doc.length;
    this.view.dispatch({
      selection: { anchor: Math.min(from, len), head: Math.min(to, len) },
      scrollIntoView: true,
    });
  }

  focus() { this.view.focus(); }

  /** Selects the 1-based line and column (in code points), puts the cursor there and focuses. */
  selectLineColumn(line, column) {
    const pos = posOfLineColumn(this.view.state.doc, line, column);
    this.view.dispatch({ selection: { anchor: pos }, scrollIntoView: true });
    this.view.focus();
  }

  /**
   * `handler(kind, span)` hears about the marks with a `data-span`
   * attribute under the pointer: kind "hover" (span is the innermost
   * mark's `data-span`, or "" off every mark), "leave", or "click" (on a
   * mark, or "" off them; not after a drag that selected text).
   */
  setMarkHandler(handler) { this.onMark = handler; }

  markEvent(kind, ev) {
    let span = '';
    if (ev && kind !== 'leave') {
      const el = ev.target instanceof Element ? ev.target.closest('[data-span]') : null;
      if (el && this.view.contentDOM.contains(el)) span = el.getAttribute('data-span') || '';
    }
    if (kind === 'hover') {
      if (span === this.hoveredSpan) return false;
      this.hoveredSpan = span;
      this.showCard(span);
    } else if (kind === 'leave') {
      if (this.hoveredSpan === null) return false;
      this.hoveredSpan = null;
      this.showCard('');
    } else if (kind === 'click' && !this.view.state.selection.main.empty) {
      return false;
    }
    if (this.onMark) this.onMark(kind, span);
    return false;
  }

  /** Shows the hover card for the mark whose `data-span` is `span` ('' hides it). */
  showCard(span) {
    if (this.view.state.field(cardField, false) === undefined) return;
    let card = null;
    if (span) {
      this.view.state.field(marksField).between(0, this.view.state.doc.length, (from, to, deco) => {
        const a = deco.spec.attributes;
        if (a && a['data-span'] === span && a['data-label']) {
          card = { from, to, attrs: a };
          return false;
        }
        return undefined;
      });
    }
    this.view.dispatch({ effects: setCardEffect.of(card) });
  }

  destroy() {
    this.onChange = null;
    this.onMark = null;
    this.view.destroy();
  }
}

function readOnlyExts(on) {
  return [EditorState.readOnly.of(on), EditorView.editable.of(!on)];
}
