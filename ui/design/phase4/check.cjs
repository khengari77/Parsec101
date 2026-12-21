// Reference output for the Phase 4 derivations (docs/interface.md, 9).
// Runs the derive block of index.html over every golden in data/ and prints
// invariants and the explanation sentences. Usage, from the repo root:
//   node ui/design/phase4/check.cjs > /some/scratch/out.txt
//   diff /some/scratch/out.txt ui/design/phase4/explain-reference.txt
"use strict";
const fs = require("fs");
const path = require("path");
const here = __dirname;
const html = fs.readFileSync(path.join(here, "index.html"), "utf8");
const src = html.slice(html.indexOf("// ==== derive begin"), html.indexOf("// ==== derive end"));
const d = {};
// eslint-disable-next-line no-new-func -- runs the reference derive block from index.html, a file in this repository
new Function("module", src)({ set exports(v) { Object.assign(d, v); } });
const flat = (parts) => parts.map((p) => typeof p === "string" ? p : p.label != null ? `[${p.label}]` : p.text != null ? p.text : `\`${p.code}\``).join("");
const dir = path.join(here, "data");
for (const f of fs.readdirSync(dir).filter((x) => x.endsWith(".json")).sort()) {
  const doc = JSON.parse(fs.readFileSync(path.join(dir, f), "utf8"));
  const trees = doc.examples.map((e) => d.attemptTree(e.attempts));
  const runs = d.choiceRuns(trees);
  doc.examples.forEach((e, i) => {
    const t = trees[i];
    const unmapped = t.ofEvent.filter((x) => !x).length;
    const spans = d.flattenSpans(e.spans).length, mapped = d.spanNodes(e, t).size;
    const open = t.nodes.filter((n) => n.outcome === "open").length;
    for (let k = 0; k < e.attempts.length; k++) d.stepView(t, e.attempts, k);
    console.log(`\n=== ${f}#${i} ${JSON.stringify(e.input)} ${e.status} events=${e.attempts.length} nodes=${t.nodes.length} unmapped=${unmapped} spans=${spans} mapped=${mapped} open=${open}${e.truncated ? " truncated" : ""}`);
    if (e.error) {
      const alts = d.alternativesAt(e, t, e.error.offset);
      const show = (a, ind) => { console.log(`${ind}alt ${a.label} ${a.outcome} ${a.reason}${a.via ? " via " + a.via.label : ""}${a.by ? " by " + a.by.label : ""}`); a.inner.forEach((x) => show(x, ind + "  ")); };
      alts.groups.forEach((g) => { console.log(`  group ${g.parent.kind === "root" ? "(top level)" : g.parent.label}`); g.alts.forEach((a) => show(a, "    ")); });
    }
    for (const s of d.explain(e, t, { runs, limit: 200 })) console.log("  ".repeat(s.level) + s.rule + " " + flat(s.parts));
  });
}
