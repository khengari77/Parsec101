# Parsec101 visual design

Parsec101 should feel familiar to anyone who has used regex101: the same regions in the same places and the same live edit-and-see loop. Nothing visual is taken from it. This page is the contract for the UI components: the tokens in `ui/style/theme.css`, the classes in `ui/style/base.css`, the layout grid and the highlight rules. `ui/design/prototype.html` shows all of it with real trace data (serve the repository root over HTTP and open `/ui/design/prototype.html`; add `?theme=dark` or `?view=sheet`).

## What we borrow, and what is ours

Borrowed, as structure only:

- A header with the product mark, an engine picker and Share / Export actions.
- A narrow left rail: mode switch (Match, Debugger, Unit tests), example gallery, settings.
- A main column: source editor on top, test string tabs and the test string editor below it, highlighted as you type.
- A collapsible right rail of stacked sections: Match information, Error, Quick reference.
- A one-line status bar, and spans coloured by nesting depth, like capture groups.

Ours, and different from regex101 on purpose:

- **Palette.** Warm paper neutrals (`#f7f5f2`, `#ffffff`) with a Haskell plum accent (`#6a3fa3`); the dark theme is aubergine ink (`#141118`). No navy or slate chrome, no blue/green group colours.
- **Mark.** A λ on a plum tile, underlined like a highlighted span (`ui/design/logo.svg`); the wordmark is "Parsec" with "101" in the accent colour.
- **Haskell voice.** Labels are written like type signatures: `parser :: P JSON` in the grammar header, `number :: 6–7` in the hover card, `try :: Parser a -> Parser a` in the quick reference. The engine picker reads `engine · parsec-traced 3.1.18.0 · String`.
- **Highlights.** A light fill plus a 2px underline in a darker tone of the same hue, rather than solid blocks. Selection is a ring, and everything outside the selected span fades.
- **Parse structure.** A span tree with depth swatches, a breadcrumb path under the test string (`value › object › member › value › array 14–33`), and the `<?> "label"` in the source outlined in the selected span's colour.
- **Type.** System font stacks only (no web fonts, nothing downloaded): `system-ui` for the interface, `ui-monospace` and similar for code. Emoji and Arabic fall back per glyph.
- **Icons.** Our own 16px strokes (inline SVG sprite in the prototype), not an icon font.

## Themes

`:root` holds the light values. Dark applies when `<html data-theme="dark">` is set, or when the OS prefers dark and the page has not forced `data-theme="light"`. The two dark blocks at the end of `theme.css` must stay identical. The app stores the user's choice in `localStorage` under `p101-theme` and sets `data-theme` before first paint (see the head script in the prototype). With no stored choice (`Theme::System`) it sets nothing and the page follows the OS.

## Tokens (`ui/style/theme.css`)

All names start with `--p101-`. Add tokens freely; do not rename them.

| Group | Tokens |
| --- | --- |
| Surfaces | `bg` (page), `surface` (panels, editors), `surface-2` (rails, panel headers, tab strip), `surface-3` (hover, pressed), `overlay` (drawer scrim) |
| Borders | `border` (hairlines), `border-strong` (inputs, 3:1), `border-width`, `hairline` (shorthand `1px solid border`), `focus-width` |
| Text | `text`, `text-muted`, `text-faint` (hints, placeholders), `text-on-accent` |
| Accent | `accent`, `accent-hover`, `accent-soft` (selected rows, active mode), `focus-ring` |
| Status | `ok`, `fail`, `warn`, `running`, each with `-soft` (fill) and `-line` (edge, dot, gutter mark) |
| Span depths | `span-1-bg` … `span-8-bg`, `span-1-border` … `span-8-border` (1 amber, 2 teal, 3 rose, 4 green, 5 blue, 6 orange, 7 violet, 8 olive) |
| Span states | `span-selected-ring`, `span-hover-ring`, `span-dim-mix` (share of colour kept outside the selection), `span-underline`, `error-mark` |
| Syntax | `syn-keyword`, `syn-type` (types and constructors), `syn-string`, `syn-number`, `syn-comment`, `syn-operator`, `syn-defn` (name defined at column 1) |
| Fonts | `font-ui`, `font-mono` |
| Type scale | `text-xs` 11px, `text-sm` 12px, `text-md` 13px (UI and code), `text-lg` 15px (test string), `text-xl` 18px; `leading-tight` 1.25, `leading-code` 1.6; `weight-regular`, `weight-medium`, `weight-bold`; `tracking-caps` |
| Spacing | `space-0` 2px, `space-1` 4, `space-2` 6, `space-3` 8, `space-4` 12, `space-5` 16, `space-6` 24, `space-7` 32 |
| Radii | `radius-xs` 2px (spans), `radius-sm` 4, `radius-md` 6, `radius-lg` 10, `radius-pill` |
| Shadows | `shadow-1` (raised controls), `shadow-2` (popovers, tooltips, drawers) |
| Layout | `header-height`, `statusbar-height`, `left-rail-width`/`-min`/`-max`/`-collapsed`, `right-rail-width`/`-min`/`-max`, `main-min`, `tab-height` |
| Motion | `duration-fast`, `duration`, `ease` (zero under `prefers-reduced-motion`) |
| Layers | `z-rail`, `z-drawer`, `z-popover`, `z-tooltip` |

### Contrast (WCAG 2.1 ratios, computed from the token values)

Text needs 4.5:1 (AA); borders and swatches need 3:1. Every pair passes in both themes.

| Foreground | Background | Light | Dark |
| --- | --- | --- | --- |
| `text` | `surface` / `surface-2` / `surface-3` | 17.0 / 14.7 / 13.4 | 14.4 / 13.5 / 12.0 |
| `text-muted` | `surface-2` | 6.2 | 6.7 |
| `text-faint` | `surface-3` (worst case) | 4.8 | 4.6 |
| `accent` | `surface` / `accent-soft` | 7.4 / 6.1 | 7.2 / 6.0 |
| `text-on-accent` | `accent` | 7.4 | 7.5 |
| `ok` / `fail` / `warn` / `running` | their `-soft` | 5.0 / 5.4 / 5.4 / 5.5 | 7.6 / 6.8 / 8.0 / 7.0 |
| `syn-*` | `surface` (lowest of the seven) | 5.8 | 5.5 |
| `text` | `span-N-bg` (lowest of the eight) | 13.3 | 9.3 |
| `span-N-border` | `surface` (lowest of the eight) | 3.9 | 7.2 |
| `border-strong` | `surface` | 3.1 | 3.4 |

## Classes (`ui/style/base.css`)

Naming: `.p101-block`, `.p101-block-part`, `.p101-block--variant`; script-set states are `.is-*` and `.has-*`; `data-status` is `ok | fail | warn | running`; `data-depth` is `1..8` (0 is accepted too, see highlight rule 3). Any element with `data-status` gets `--p101-status-fg`, `--p101-status-bg` and `--p101-status-line` for its children to use.

| Area | Classes |
| --- | --- |
| Contract names (`ui/CONTRACT.md`) | `.p101-panel`, `.p101-rail` (the rail look; add `.p101-left-rail` or `.p101-right-rail` for its grid place), `.p101-tab` (selected by `aria-selected="true"` or `.is-selected`), `.p101-badge`, `.p101-status` (same as `.p101-statusbar`), `.p101-span[data-depth]` with `.is-selected` and `.is-hovered` |
| Shell | `.p101-app` (grid; `.is-left-collapsed`, `.is-right-collapsed`), `.p101-header`, `.p101-left-rail`, `.p101-main`, `.p101-right-rail`, `.p101-statusbar` |
| Header | `.p101-brand`, `.p101-brand-mark`, `.p101-brand-num`, `.p101-engine`, `.p101-engine-label`, `.p101-header-spacer`, `.p101-header-actions` |
| Rails | `.p101-rail-section`, `.p101-rail-header` (a `<button aria-expanded>`; the next `.p101-rail-body` hides when false), `.p101-rail-header-meta`, `.p101-rail-body`, `.p101-rail-label` (hidden when the left rail is an icon strip), `.p101-list`, `.p101-list-item` (`aria-current` or `aria-selected`), `.p101-list-item-meta` |
| Panels | `.p101-panel`, `.p101-panel-header`, `.p101-panel-title`, `.p101-panel-meta`, `.p101-panel-body`, `.p101-subhead`, `.p101-facts` (a `<dl>`), `.p101-value`, `.p101-empty`, `.p101-empty-title` |
| Signatures | `.p101-sig` containing `.p101-sig-name`, `.p101-sig-op`, `.p101-sig-type` |
| Controls | `.p101-btn` with `--primary`, `--ghost`, `--icon`, `--sm`; `.p101-icon` (16px stroke SVG); `.p101-segmented` (`--vertical`) of `.p101-segment[aria-pressed]`; `.p101-field`, `.p101-label`, `.p101-hint`, `.p101-input` (`--mono`), `.p101-select`; `.p101-chip[aria-pressed]`; `.p101-kbd` |
| Status | `.p101-badge[data-status]`, `.p101-count`, `.p101-dot[data-status]` (pulses while running), `.p101-banner[data-status]`, `.p101-banner-title`; status bar parts `.p101-statusbar-state`, `.p101-statusbar-sep`, `.p101-statusbar-end` |
| Tabs | `.p101-tabs` (`role="tablist"`), `.p101-tab[aria-selected]`, `.p101-tab-add` |
| Source editor | `.p101-editor`, `.p101-gutter`, `.p101-gutter-line[data-status]`, `.p101-gutter-mark`, `.p101-code`, `.p101-code-line[data-status]`, `.p101-diag-range`, `.p101-diag-message[data-status]`; tokens `.p101-tok-kw`, `-ty`, `-str`, `-num`, `-com`, `-op`, `-def` |
| Test string | `.p101-teststring` (`--editor` keeps three lines; `.is-inspecting` lets the layer take the pointer), `.p101-teststring-layer`, `.p101-teststring-input` |
| Highlights | `.p101-span[data-depth]` (`.is-hovered`, `.is-selected`, `.is-linked`, `[data-empty]`), `.has-selection` on the layer, `.p101-error-at`, `.p101-error-rest`, `.p101-tooltip`, `.p101-tooltip-meta` |
| Span tree | `.p101-tree` (`role="tree"`; `li[aria-expanded="false"] > ul` hides), `.p101-tree-row` (set `--p101-tree-level`), `.p101-tree-toggle`, `.p101-swatch[data-depth]`, `.p101-tree-name`, `.p101-tree-range`, `.p101-tree-text` |
| Breadcrumbs | `.p101-crumbs`, `.p101-crumb` (`aria-current` for the selected span), `.p101-crumb-sep`, `.p101-crumbs-range` |
| Quick reference | `.p101-ref-cats`, `.p101-ref-item`, `.p101-ref-doc`, `.p101-ref-example` |
| Utility | `.p101-sr-only`, `[hidden]` (always hides) |

With CodeMirror, the source editor's own gutter and lines replace `.p101-gutter` and `.p101-code`: give its theme the `font-mono`, `text-md`, `leading-code` and `syn-*` tokens, and use `.p101-diag-message[data-status]` for inline compile errors. Test string marks are CodeMirror mark decorations with the classes from `highlight_marks`; the same `.p101-span` rules apply to them.

## Layout grid

```text
+--------------------------------------------------------------------------+
| header 48px: mark · engine picker · spacer · Share Export theme rail     |
+-----------+-------------------------------------------+------------------+
| left rail | main (min 440px, flexible)                | right rail       |
| 232px     |  Grammar panel (about 55% of height)      | 380px            |
| 196-300   |  Test string panel: tabs, editor (3 lines | 300-520          |
| icon      |  minimum), breadcrumb path                | Match info       |
| strip 52  |                                           | Error            |
|           |                                           | Quick reference  |
+-----------+-------------------------------------------+------------------+
| status bar 28px: state · spans · attempts · consumed · time | tests · cap |
+--------------------------------------------------------------------------+
```

- **1280px and wider:** three columns as drawn. The header's rail button toggles `.is-right-collapsed` (the column goes to 0); `.is-left-collapsed` shrinks the left rail to its 52px icon strip.
- **960px to 1279px:** the right rail becomes a drawer over the main column (fixed, `shadow-2`, at most 92vw wide), hidden by `.is-right-collapsed`. Start collapsed at this width. Header hints are hidden.
- **Under 960px:** the left rail is always the icon strip (labels hidden), and the right rail stays a drawer.
- Panels in the main column are separated by `space-4` and have `radius-lg`. Rails have no outer radius and are split from the main column by hairlines.
- The source editor and the right rail scroll on their own; the page itself never scrolls.

## Highlight rules

1. **Offsets are code points.** The trace's `start`, `end`, `consumed` and `error.offset` count Unicode scalar values (an emoji is 1). Convert them to UTF-16 only in `derive.rs` (`cp_to_utf16`) or the JS bridge. A span never splits a surrogate pair. It can split a grapheme cluster (a ZWJ emoji, a combining mark); render the split as it is, because the trace is the truth.
2. **What is shown.** Spans with `start == end` are hidden unless "show empty spans" is on; then they render with `data-empty` (a zero-width bar). Spans whose label is in the quiet list (setting, default `white space, space`) are hidden, and their children are shown in their place. Status bar and Match information counts are the full trace counts; the hidden count is stated next to them.
3. **Depth and colour.** Depth is 1 plus the number of *visible* ancestors. The preferred mapping is `data-depth = ((depth - 1) mod 8) + 1`, which uses all eight colours. The contract's `depth % 6` also works: base.css maps 0 to colour 6, so depths 1 to 6 still get six different colours. The text, the tree swatch and the breadcrumb swatch of a span must use the same mapping.
4. **Markup.** In the static layer, nest `<span class="p101-span" data-depth data-span data-label data-range>` exactly as the spans nest, in input order. Spans only paint: never give them margin, padding, border, `dir` or `unicode-bidi`, so text never moves. The test string area has `dir="auto"` and `unicode-bidi: plaintext`, so each line takes its direction from its first strong character. A line that starts with Arabic runs right to left, even after a leading emoji (see "Mixed direction" in the prototype's component sheet).
5. **Hover.** Put `.is-hovered` on the innermost span under the pointer only (`:hover` would match its ancestors too), and show `.p101-tooltip` with `label :: start–end` and the text.
6. **Selection.** Clicking a span, a tree row or a breadcrumb selects it. That sets `.is-selected` on the span and `aria-selected="true"` on its tree item, adds `.has-selection` to the layer (spans outside the selection keep `--p101-span-dim-mix` of their fill), updates the breadcrumbs, and outlines the matching `<?> "label"` literal in the source with `.p101-span.is-linked` in the same depth colour. Clicking it again or pressing Esc clears the selection.
7. **Failure.** A failed example has no spans. Show the text with `.p101-error-at` at `error.offset` and `.p101-error-rest` around the rest. Its tab gets a fail dot, and the Error section lists every failing test string with `error.rendered` and the expected and unexpected badges.
8. **Truncation.** When `truncated` is true, the status bar goes `data-status="warn"` and says the event cap was reached; the spans shown may be incomplete.
9. **Backtracked attempts** (the `attempts` log) are not highlighted in Match mode. They belong to the Debugger mode.

## Files

- `ui/style/theme.css`: the tokens.
- `ui/style/base.css`: element defaults and classes, using only the tokens.
- `ui/design/prototype.html`: the static layout and a component sheet. `ui/design/make-prototype.py` rewrites its `<!-- gen:… -->` parts (source colouring, highlights, tree, breadcrumbs, error) from `parsec-traced/golden/json.json` and `unicode.json`, following the rules above.
- `ui/design/logo.svg`: the mark and wordmark (follows the OS theme).
