# Interface: Phase 4 analysis views

Status: outline, being filled in. Owner: agent G (Phase 4 design). Prototypes: `ui/design/phase4/`.

The four analysis views that sit in the right-hand analysis area, and how they talk to the test string and the span tree. Every view is derived from trace v1 (`crates/trace-contract`) for the selected example and from nothing else: no static analysis of the Haskell source.

## 1. Shared derived data

- 1.1 The attempt tree (`attempt_tree`)
- 1.2 Span to attempt mapping (`span_node`)
- 1.3 Positions: code points, UTF-16, quoting
- 1.4 Selection state and the signals it uses

## 2. Debugger

- Purpose, layout, trace fields, step model, controls and keyboard, filter, collapse, truncated, states, accessibility

## 3. Error view

- Caret, expected and unexpected, rendered message, failure chain, `alternatives_at`, commit and rewind explanations, states

## 4. Unit tests

- Assertions, evaluation, pass count, permalink encoding, states

## 5. Explanation

- Generation rules for successes and failures, text templates, states

## 6. Linking the views

- Hover and selection between test string, span tree, timeline, error view and explanation

## 7. MVP cut

## 8. Trace data gaps
