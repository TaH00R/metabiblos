#!/usr/bin/env python3
"""Scores PDF imports against Poppler's pdftotext. Usage: python3 benchmarks/corpus.py <folder or files>

Prints numbers only, never book text. Needs pdftotext and a release build. Files run in parallel.
  words   share of pdftotext's words that were imported (headers and footers count as missing)
  order   share of 5-word sequences from pdftotext found in the import
"""
import collections, json, re, subprocess, sys, tempfile, time, unicodedata
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

BIN = Path(__file__).resolve().parent.parent / "target/release/metabiblos"


def words(text):
    text = unicodedata.normalize("NFKC", text)
    return re.findall(r"\w+", re.sub(r"[-\u00ad]\n\s*(?=[a-z])", "", text))


def inline(run):
    return "".join(i.get("value") or inline(i.get("children", [])) for i in run)


def score(path):
    with tempfile.TemporaryDirectory() as tmp:
        project = f"{tmp}/p.mbb"
        source = path
        if path.suffix.lower() != ".pdf":
            source = Path(tmp) / "book.pdf"
            source.symlink_to(path)
        start = time.perf_counter()
        run = subprocess.run([BIN, "import", source, "--project", project], capture_output=True, text=True)
        took = time.perf_counter() - start
        if run.returncode:
            return f"{path.name}: exit {run.returncode}: {run.stderr.strip()[-200:]}"
        book = json.loads(subprocess.run([BIN, "inspect", project, "--json"], capture_output=True, check=True).stdout)
        reference = words(subprocess.run(["pdftotext", source, "-"], capture_output=True, check=True).stdout.decode(errors="ignore"))
    kinds, text = collections.Counter(), []

    def walk(blocks):
        for b in blocks:
            kinds[b["type"]] += 1
            # Pictures cut from the page carry their words as a description.
            text.append(b.get("text") or inline(b.get("inlines", [])) or b.get("alt") or "")
            text.append(inline(b.get("caption", [])))
            for row in b.get("rows", []):
                text.append(" ".join(inline(cell.get("inlines", [])) for cell in row))
            walk(b.get("blocks", []))
            for item in b.get("items", []):
                walk(item["blocks"])

    for c in book["chapters"]:
        text.append(c["title"])
        walk(c["blocks"])
    ours = words("\n".join(text))
    a, b = collections.Counter(reference), collections.Counter(ours)
    grams = lambda w: collections.Counter(zip(*(w[i:] for i in range(5))))
    ga, gb = grams(reference), grams(ours)
    share = lambda x, y: 100 * sum((x & y).values()) / max(1, sum(x.values()))
    biggest = max(len(c["blocks"]) for c in book["chapters"])
    return (f"{path.name}: {took:.1f} s, words {share(a, b):.1f}%, order {share(ga, gb):.1f}%, "
            f"{len(book['chapters'])} chapters (largest {biggest} blocks), {dict(kinds)}\n    "
            + ", ".join(d["code"] for d in book["diagnostics"]))


files = [f for a in map(Path, sys.argv[1:]) for f in (sorted(a.iterdir()) if a.is_dir() else [a]) if f.is_file()]
files = [f for f in files if f.open("rb").read(5) == b"%PDF-"]
with ThreadPoolExecutor(4) as pool:
    print("\n".join(pool.map(score, files)))
