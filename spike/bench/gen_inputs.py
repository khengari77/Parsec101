"""Deterministic large inputs for the Phase 0 benchmark.

Usage: python3 -I gen_inputs.py OUTDIR
Writes OUTDIR/<grammar>/{1k,100k}.txt, each a valid input for that grammar,
padded to at least the target size in bytes.
"""
import json, os, random, sys

def date_chunk(r):
    return "%04d-%02d-%02d\n" % (r.randint(1900, 2099), r.randint(1, 12), r.randint(1, 28))

def json_item(r, depth=0):
    k = r.randint(0, 5 if depth < 3 else 3)
    if k == 0: return r.choice([True, False, None])
    if k == 1: return r.randint(-100000, 100000) / 100.0
    if k == 2: return "".join(r.choice("abcdefgh xyz") for _ in range(r.randint(0, 12)))
    if k == 3: return r.randint(0, 999)
    if k == 4: return [json_item(r, depth + 1) for _ in range(r.randint(0, 4))]
    return {"k%d" % i: json_item(r, depth + 1) for i in range(r.randint(0, 4))}

def expr_chunk(r):
    v = lambda: r.choice(["x", "y", "acc", str(r.randint(0, 99)), "%d.5" % r.randint(0, 9)])
    forms = [
        lambda: "%s + %s * (%s - %s)" % (v(), v(), v(), v()),
        lambda: "def f%d a b = if a > b then a else b" % r.randint(0, 99),
        lambda: "let t = %s in t ^ 2 / %s" % (v(), v()),
        lambda: "map (\\q -> q * %s) ([%s, %s, %s])" % (v(), v(), v(), v()),
        lambda: "\"s%d\" ++ \"t\"" % r.randint(0, 99),
    ]
    return r.choice(forms)() + ";\n"

def build(kind, size, seed):
    r = random.Random(seed)
    if kind == "json":
        items = []
        while len(json.dumps(items, indent=1)) < size:
            items.append(json_item(r))
        return json.dumps(items, indent=1)
    chunk = date_chunk if kind == "date" else expr_chunk
    out = []
    n = 0
    while n < size:
        c = chunk(r); out.append(c); n += len(c)
    return "".join(out)

def main(outdir):
    for kind in ("date", "json", "expr"):
        d = os.path.join(outdir, kind)
        os.makedirs(d, exist_ok=True)
        for name, size in (("1k", 1024), ("100k", 100 * 1024)):
            with open(os.path.join(d, name + ".txt"), "w") as f:
                f.write(build(kind, size, seed=len(kind) * 1000 + size))

if __name__ == "__main__":
    main(sys.argv[1])
