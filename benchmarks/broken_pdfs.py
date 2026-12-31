#!/usr/bin/env python3
"""Imports 1,136 PDFs that broke other readers, then deliberately damaged copies of them.

    python3 benchmarks/broken_pdfs.py [--dir FOLDER] [--update]

Downloads the pdf.js test files once (about 155 MB, needs git) at a fixed commit, unless FOLDER already
holds them. Fails if any file crashes, hangs, or reads worse than benchmarks/broken_pdfs.json records.
Needs a release build. Takes about 15 seconds after the download.
"""
import argparse, collections, json, os, random, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

COMMIT = "ba31bdb1438e9a2a6e502bca744ab32a88872dd4"
ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/metabiblos"
EXPECTED = Path(__file__).with_suffix(".json")

parser = argparse.ArgumentParser()
parser.add_argument("--dir", type=Path, default=ROOT / ".corpus/pdfjs")
parser.add_argument("--update", action="store_true", help="record the current results as expected")
args = parser.parse_args()

if not list(args.dir.glob("*.pdf")):
    clone = args.dir.parent / "pdf.js"
    git = lambda *a: subprocess.run(["git", *a], check=True)
    git("init", "-q", str(clone))
    git("-C", str(clone), "sparse-checkout", "set", "test/pdfs")
    git("-C", str(clone), "fetch", "-q", "--depth", "1", "--filter=blob:none", "https://github.com/mozilla/pdf.js", COMMIT)
    git("-C", str(clone), "checkout", "-q", "FETCH_HEAD")
    args.dir.parent.mkdir(parents=True, exist_ok=True)
    (clone / "test/pdfs").rename(args.dir)
files = sorted(args.dir.glob("*.pdf"))


def text_of(value):
    """Words in every text field of the document, including the descriptions of pictures cut from pages."""
    if isinstance(value, dict):
        own = [value[k] for k in ("value", "text", "latex", "alt") if isinstance(value.get(k), str)]
        return sum(len(t.split()) for t in own) + sum(text_of(v) for v in value.values() if isinstance(v, (dict, list)))
    return sum(map(text_of, value)) if isinstance(value, list) else 0


def load(path):
    """Error code, or number of words read; and the seconds taken."""
    with tempfile.TemporaryDirectory() as tmp:
        project, start = f"{tmp}/p", time.time()
        run = subprocess.run([BIN, "import", path, "--project", project, "--timeout", "20"], capture_output=True, text=True)
        took = time.time() - start
        if run.returncode == 0:
            book = subprocess.run([BIN, "inspect", project, "--json"], capture_output=True, check=True).stdout
            return text_of(json.loads(book)["chapters"]), took
        code = run.stderr.strip().rsplit("[", 1)[-1].rstrip("]")
        return (code if run.returncode == 3 else f"CRASH {run.returncode} {code}"), took


def flip(data, rnd):
    data = bytearray(data)
    for _ in range(max(5, len(data) // 2000)):
        data[rnd.randrange(len(data))] = rnd.randrange(256)
    return bytes(data)


def hole(data, rnd):
    at = rnd.randrange(len(data))
    return data[:at] + data[at + rnd.randrange(50, 3000):]


DAMAGE = {
    "cut short": lambda d, r: d[: int(len(d) * r.uniform(0.3, 0.97))],
    "random bytes": flip,
    "no index": lambda d, r: d.replace(b"startxref", b"startxxxx").replace(b"trailer", b"tra1ler").replace(b"xref\n", b"xrfe\n"),
    "start missing": lambda d, r: d[r.randrange(5, 60):],
    "gap inside": hole,
    "extra data around": lambda d, r: b"HTTP/1.1 200 OK\r\n\r\n" * 60 + d + b"<html>" * 500,
}


def damaged(job):
    path, kind, seed = job
    with tempfile.TemporaryDirectory() as tmp:
        copy = Path(tmp) / "x.pdf"
        copy.write_bytes(DAMAGE[kind](path.read_bytes(), random.Random(seed)))
        return kind, path.name, *load(copy)


rnd = random.Random(7)
small = [f for f in files if 3000 < f.stat().st_size < 400_000]
jobs = [(f, kind, rnd.randrange(1 << 30)) for f in rnd.sample(small, min(120, len(small))) for kind in DAMAGE]
with ThreadPoolExecutor(max(1, min(6, (os.cpu_count() or 2) // 2))) as pool:
    results = dict(zip([f.name for f in files], pool.map(load, files)))
    hurt = list(pool.map(damaged, jobs))

actual = {name: outcome for name, (outcome, _) in results.items()}
if args.update:
    EXPECTED.write_text(json.dumps(actual, indent=0, sort_keys=True) + "\n")
expected = json.loads(EXPECTED.read_text())
read = lambda o: o if isinstance(o, int) else -1
worse = [f"{n}: was {expected[n]}, now {o}" for n, o in actual.items() if read(expected.get(n)) >= 0 and read(o) < read(expected[n]) * 0.98]
bad = [f"{n}: {o} after {t:.0f} s" for n, (o, t) in results.items() if t > 15 or str(o).startswith("CRASH") or o == "TIMEOUT"]
bad += [f"{n} ({k}): {o} after {t:.0f} s" for k, n, o, t in hurt if t > 15 or str(o).startswith("CRASH") or o == "TIMEOUT"]

print(f"{len(files)} files:", dict(collections.Counter("read" if read(o) >= 0 else o for o in actual.values())))
for kind in DAMAGE:
    was = [h for h in hurt if h[0] == kind and read(actual[h[1]]) >= 0]
    print(f"  damaged, {kind}: {sum(read(h[2]) >= 0 for h in was)} of {len(was)} still readable")
print("slowest: %.1f s" % max(t for _, t in results.values()))
print("\n".join(["CRASHED OR HUNG:", *bad] if bad else ["no crashes or hangs"]))
print("\n".join(["WORSE THAN RECORDED:", *worse] if worse else ["nothing reads worse than recorded"]))
sys.exit(bool(bad or worse))
