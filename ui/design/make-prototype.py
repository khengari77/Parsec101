#!/usr/bin/env python3
"""Fill the generated parts of ui/design/prototype.html from the golden traces.

The prototype is hand-written HTML. The parts between
<!-- gen:NAME --> and <!-- /gen:NAME --> are rewritten from
parsec-traced/golden/*.json (trace v1), so the highlights and the span tree
show real data. Run from anywhere:  python3 ui/design/make-prototype.py

The rendering rules here are the ones DESIGN.md asks components to follow:
spans that consumed nothing are hidden, "quiet" labels (white space) are hidden
but their children still show, depth counts visible ancestors only, and the
colour is ((depth - 1) mod 8) + 1. Offsets are code points, which is how
Python indexes str.
"""

import html
import json
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parents[2]
PAGE = ROOT / "ui" / "design" / "prototype.html"
QUIET = {"white space", "space"}


def load(name):
    return json.loads((ROOT / "parsec-traced" / "golden" / f"{name}.json").read_text("utf-8"))["examples"]


def colour(depth):
    return (depth - 1) % 8 + 1


def number(spans, counter=None):
    """Give every span a preorder id over the full trace (hidden ones too)."""
    counter = counter if counter is not None else [0]
    for s in spans:
        counter[0] += 1
        s["id"] = counter[0]
        number(s["children"], counter)
    return spans


def visible(spans):
    """Flatten hidden spans: drop empty ones, promote the children of quiet ones."""
    out = []
    for s in spans:
        kids = visible(s["children"])
        if s["start"] == s["end"]:
            continue
        if s["name"] in QUIET:
            out.extend(kids)
            continue
        out.append(dict(s, children=kids))
    return out


def count(spans):
    return sum(1 + count(s["children"]) for s in spans)


def layer(text, spans, selected=None, depth=1, lo=0, hi=None):
    hi = len(text) if hi is None else hi
    out, pos = [], lo
    for s in spans:
        out.append(html.escape(text[pos:s["start"]]))
        cls = "p101-span is-selected" if s["id"] == selected else "p101-span"
        out.append(
            f'<span class="{cls}" data-depth="{colour(depth)}" data-span="{s["id"]}" '
            f'data-label="{html.escape(s["name"])}" data-range="{s["start"]}\u2013{s["end"]}">'
        )
        out.append(layer(text, s["children"], selected, depth + 1, s["start"], s["end"]))
        out.append("</span>")
        pos = s["end"]
    out.append(html.escape(text[pos:hi]))
    return "".join(out)


def error_layer(text, offset):
    return (
        html.escape(text[:offset])
        + '<span class="p101-error-at" aria-label="parse error here"></span>'
        + f'<span class="p101-error-rest">{html.escape(text[offset:])}</span>'
    )


def excerpt(text, limit=22):
    return text if len(text) <= limit else text[: limit - 1] + "\u2026"


def tree(text, spans, selected=None, collapse=(), depth=1, indent="  "):
    rows = []
    for s in spans:
        kids = s["children"]
        expanded = "true" if s["name"] not in collapse else "false"
        attrs = f'role="treeitem" data-span="{s["id"]}"'
        if kids:
            attrs += f' aria-expanded="{expanded}"'
        attrs += f' aria-selected="{"true" if s["id"] == selected else "false"}"'
        toggle = ("\u25be" if expanded == "true" else "\u25b8") if kids else ""
        rows.append(
            f"{indent}<li {attrs}>"
            f'<div class="p101-tree-row" style="--p101-tree-level: {depth - 1}">'
            f'<span class="p101-tree-toggle" aria-hidden="true">{toggle}</span>'
            f'<span class="p101-swatch" data-depth="{colour(depth)}"></span>'
            f'<span class="p101-tree-name">{html.escape(s["name"])}</span>'
            f'<span class="p101-tree-range">{s["start"]}\u2013{s["end"]}</span>'
            f'<span class="p101-tree-text" dir="auto">{html.escape(excerpt(text[s["start"]:s["end"]]))}</span>'
            "</div>"
        )
        if kids:
            rows.append(f'{indent}  <ul role="group">')
            rows.append(tree(text, kids, selected, collapse, depth + 1, indent + "    "))
            rows.append(f"{indent}  </ul>")
        rows.append(f"{indent}</li>")
    return "\n".join(rows)


KEYWORDS = {"module", "where", "import", "data", "type", "newtype", "deriving", "do", "let", "in",
            "case", "of", "if", "then", "else", "class", "instance"}
TOKEN = re.compile(
    r"""(?P<com>--.*$)|(?P<str>"(?:[^"\\]|\\.)*")|(?P<chr>'(?:[^'\\]|\\.)')"""
    r"|(?P<num>\b\d+(?:\.\d+)?\b)|(?P<id>[A-Za-z_][A-Za-z0-9_']*)|(?P<op>[-!#$%&*+./<=>?@\\^|~:]+|`[a-z][A-Za-z0-9']*`)"
)


def highlight_source(src, mark_label=None, mark_depth=1):
    """Colour Haskell source lines into .p101-code-line elements (a small, good-enough lexer)."""
    lines = []
    for line in src.rstrip("\n").split("\n"):
        out, pos, prev_op = [], 0, ""
        for m in TOKEN.finditer(line):
            out.append(html.escape(line[pos:m.start()]))
            kind, text = m.lastgroup, m.group()
            esc = html.escape(text)
            if kind == "com":
                out.append(f'<span class="p101-tok-com">{esc}</span>')
            elif kind in ("str", "chr"):
                if mark_label and text == f'"{mark_label}"' and prev_op == "<?>":
                    out.append(
                        f'<span class="p101-tok-str p101-span is-linked" data-depth="{colour(mark_depth)}" '
                        f'title="label of the selected span">{esc}</span>'
                    )
                else:
                    out.append(f'<span class="p101-tok-str">{esc}</span>')
            elif kind == "num":
                out.append(f'<span class="p101-tok-num">{esc}</span>')
            elif kind == "id":
                if text in KEYWORDS:
                    out.append(f'<span class="p101-tok-kw">{esc}</span>')
                elif text[0].isupper():
                    out.append(f'<span class="p101-tok-ty">{esc}</span>')
                elif m.start() == 0:
                    out.append(f'<span class="p101-tok-def">{esc}</span>')
                else:
                    out.append(esc)
            else:
                out.append(f'<span class="p101-tok-op">{esc}</span>')
            prev_op = text if kind == "op" else (prev_op if kind is None else "")
            pos = m.end()
        out.append(html.escape(line[pos:]))
        lines.append('<span class="p101-code-line">' + "".join(out) + "</span>")
    return lines


def find(spans, name, start, depth=1):
    for s in spans:
        if s["name"] == name and s["start"] == start:
            return dict(s, depth=depth)
        hit = find(s["children"], name, start, depth + 1)
        if hit:
            return hit
    return None


def path_to(spans, target, trail=()):
    for s in spans:
        here = trail + (s,)
        if s["id"] == target:
            return here
        hit = path_to(s["children"], target, here)
        if hit:
            return hit
    return None


def crumbs(spans, target):
    trail = path_to(spans, target)
    items = []
    for depth, s in enumerate(trail, 1):
        current = ' aria-current="true"' if s["id"] == target else ""
        items.append(
            f'<button class="p101-crumb" data-span="{s["id"]}"{current}>'
            f'<span class="p101-swatch" data-depth="{colour(depth)}"></span>{html.escape(s["name"])}</button>'
        )
    last = trail[-1]
    return '<span class="p101-crumb-sep" aria-hidden="true">›</span>'.join(items) + (
        f'<span class="p101-crumbs-range">{last["start"]}–{last["end"]}</span>'
    )


def main():
    js = load("json")
    uni = load("unicode")
    for e in js + uni:
        number(e["spans"])

    ex0 = js[0]
    vis0 = visible(ex0["spans"])
    sel_span = find(vis0, "array", 14)
    sel = sel_span["id"]
    src = (ROOT / "spike" / "grammars" / "json" / "UserParser.hs").read_text("utf-8")
    code = highlight_source(src, "array", sel_span["depth"])
    gutter = "".join(f'<span class="p101-gutter-line">{i}</span>' for i in range(1, len(code) + 1))
    ex3 = js[3]
    u0 = uni[0]

    parts = {
        "source-gutter": gutter,
        "source-code": "".join(code),
        "crumbs": crumbs(vis0, sel),
        "json0-layer": layer(ex0["input"], vis0, selected=sel),
        "json0-tree": tree(ex0["input"], vis0, selected=sel, collapse={"string"}),
        "json0-plain": layer(ex0["input"], vis0),
        "json3-error": error_layer(ex3["input"], ex3["error"]["offset"]),
        "json3-rendered": html.escape(ex3["error"]["rendered"]),
        "uni0-layer": layer(u0["input"], visible(u0["spans"])),
        "json0-counts": (
            f'{count(ex0["spans"])} spans \u00b7 {len(ex0["attempts"])} attempts '
            f'\u00b7 consumed {ex0["consumed"]}/{len(ex0["input"])}'
        ),
        "json0-hidden": str(count(ex0["spans"]) - count(vis0)),
        "json0-value": html.escape(ex0["value"]),
    }

    page = PAGE.read_text("utf-8")
    for name, body in parts.items():
        pat = re.compile(rf"(<!-- gen:{re.escape(name)} -->)(.*?)(<!-- /gen:{re.escape(name)} -->)", re.S)
        if not pat.search(page):
            continue
        page = pat.sub(lambda m: m.group(1) + body + m.group(3), page)
    PAGE.write_text(page, "utf-8")


if __name__ == "__main__":
    main()
