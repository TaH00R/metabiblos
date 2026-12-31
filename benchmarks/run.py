#!/usr/bin/env python3
"""Measures the converter and writes the results to docs/BENCHMARKS.md.

    cargo build --release
    python3 benchmarks/run.py                      # generated books, about a minute
    python3 benchmarks/run.py --books FOLDER       # your own books as well, listed without their names
    python3 benchmarks/run.py --compare OLD_BINARY # another build beside this one
    python3 benchmarks/run.py --quick --out -      # one small run, printed only

Exits with 1 if a conversion fails or a limit in LIMITS is exceeded. Works on Linux, macOS and Windows
and needs only Python 3.9. Times include starting the program and writing the file.
"""
import argparse, datetime, json, os, platform, shutil, statistics, subprocess, sys, tempfile, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXE = ".exe" if os.name == "nt" else ""
WORDS = ("river stone lantern harbour copper evening ledger quiet mountain signal weather ship paper "
         "garden window letter bridge winter morning forest").split()
# From docs/TESTING.md, for the text PDF: seconds, and MiB in the import worker.
LIMITS = {"Text PDF": (10, 512)}
MIB = 1 << 20


# ---------------------------------------------------------------- generated books

def sentence(seed, n):
    return " ".join(WORDS[(seed * 7 + i * i) % len(WORDS)] for i in range(n)).capitalize() + "."


def markdown(path, tokens):
    out, count, chapter = [], 0, 0
    while count < tokens:
        if count >= chapter * 5000:
            chapter += 1
            out.append(f"# Chapter {chapter}")
        out.append(" ".join(sentence(count + i, 14) for i in range(6)))
        count += 84
    path.write_text("\n\n".join(out), encoding="utf-8")


def fixture_tools(folder):
    """The PDF and EPUB writers of fixtures/generate.py, writing into `folder` instead of the fixtures."""
    source = (ROOT / "fixtures/generate.py").read_text(encoding="utf-8")
    here = "HERE = Path(__file__).parent"
    assert here in source, "fixtures/generate.py changed; update fixture_tools"
    scope = {"__name__": "generate", "__file__": str(ROOT / "fixtures/generate.py")}
    exec(compile(source.replace(here, f"HERE = Path({str(folder)!r})"), "generate.py", "exec"), scope)
    return scope


def text_pdf(tools, name, pages):
    body = [(20, ["A Heading"])] + [(11, [sentence(i, 12) for i in range(j, j + 6)]) for j in range(0, 36, 6)]
    tools["pdf"](name, [(tools["page"](n + 1, body), False) for n in range(pages)])


def picture_pdf(tools, name, pages):
    """A drawing with a caption and three formulas on every page, all different so none are stored once."""
    text, body = tools["text"], tools["body"]

    def page(n):
        out = body(700, f"{n} Mirrors", size=20)
        x = 200 + n * 7 % 90
        out += f"1 w 150 560 m {x} 640 300 640 350 560 c S 150 560 m 350 560 l S {x} 560 m {x} 640 l S\n"
        out += f"0.7 g {x} 590 20 20 re f 0 g 250 600 m 330 {565 + n % 30} l S\n"
        out += body(520, f"Figure {n}.1 A ray meets mirror {n}.", x=150, size=9)
        for i in range(3):
            y = 480 - i * 130
            out += body(y, *(sentence(n * 9 + i * 3 + k, 10) for k in range(3)))
            out += text(110, y - 66, 11, f"B = {n} L / (a + {i} b + c)") + text(500, y - 66, 11, f"({n}.{i + 1})")
        return out

    tools["pdf"](name, [(page(n + 1), False) for n in range(pages)])


def epub(tools, name, chapters):
    items, files = [], {}
    for n in range(1, chapters + 1):
        paragraphs = "".join(f"<p>{' '.join(sentence(n * 50 + p * 6 + i, 14) for i in range(6))}</p>" for p in range(30))
        files[f"OEBPS/c{n}.xhtml"] = tools["xhtml"](f'<h1>Chapter {n}</h1>{paragraphs}<p><img src="i{n}.png" alt="Square {n}"/></p>')
        files[f"OEBPS/i{n}.png"] = tools["png"](300, 200, (n * 5 % 256, n * 11 % 256, 90))
        items += [(f"c{n}", f"c{n}.xhtml", tools["X"], ""), (f"i{n}", f"i{n}.png", "image/png", "")]
    files["META-INF/container.xml"] = tools["CONTAINER"]
    files["OEBPS/book.opf"] = tools["opf"]("Benchmark", items, [f"c{n}" for n in range(1, chapters + 1)])
    tools["epub"](name, files)


def generated(folder, quick):
    small = 10 if quick else 1
    tools = fixture_tools(folder)
    markdown(folder / "bench.md", 100_000 // small)
    epub(tools, "bench.epub", 40 // small)
    text_pdf(tools, "text.pdf", 300 // small)
    picture_pdf(tools, "pictures.pdf", 200 // small)
    return [("Markdown", f"{100_000 // small:,} words", folder / "bench.md"),
            ("EPUB", f"{40 // small} chapters, each with a picture", folder / "bench.epub"),
            ("Text PDF", f"{300 // small} pages", folder / "text.pdf"),
            ("Picture PDF", f"{200 // small} pages, each with a drawing and 3 formulas", folder / "pictures.pdf")]


# ---------------------------------------------------------------- measuring

# On Linux a program inherits the peak memory of whatever started it, so a small process goes between.
STARTER = """import json, resource, subprocess, sys
code = subprocess.run(sys.argv[1:], stderr=subprocess.DEVNULL).returncode
print(json.dumps({"peak": resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss}), flush=True)"""


def windows_peak(process):
    """Peak memory in bytes of a program that has ended, or None."""
    import ctypes
    from ctypes import wintypes

    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
            (n, ctypes.c_size_t) for n in ("peak", "now", "a", "b", "c", "d", "pagefile", "peak_pagefile")]

    counters = Counters(cb=ctypes.sizeof(Counters))
    query = ctypes.windll.psapi.GetProcessMemoryInfo
    query.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
    return counters.peak if query(int(process._handle), ctypes.byref(counters), counters.cb) else None


def worker(binary, book):
    """One import alone: peak memory in MiB, and seconds spent in each phase."""
    with tempfile.TemporaryDirectory() as out:
        args = [str(binary), "__worker", str(book), out, str(1 << 30), "60", book.name]
        if os.name != "nt":
            args = [sys.executable, "-c", STARTER, *args]
        phases, current, since, peak = {}, None, 0, None
        process = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding="utf-8")
        for line in process.stdout:
            message, now = json.loads(line), time.perf_counter()
            if "peak" in message:
                peak = message["peak"] * (1 if sys.platform == "darwin" else 1024)
            if current:
                phases[current] = phases.get(current, 0) + now - since
            current, since = (message["progress"]["phase"] if "progress" in message else None), now
        process.stdout.close()
        process.wait()
        if os.name == "nt":
            peak = windows_peak(process)
        return peak / MIB if peak else None, phases


def convert(binary, book, form, runs):
    """Median seconds and output size, or the program's own message if it fails."""
    times = []
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "out"
        for _ in range(runs):
            start = time.perf_counter()
            run = subprocess.run([str(binary), "convert", str(book), "--format", form, "--out", str(out)],
                                 capture_output=True, text=True, encoding="utf-8", errors="replace")
            times.append(time.perf_counter() - start)
            if run.returncode:
                return None, run.stderr.strip().rsplit("[", 1)[-1].rstrip("]")
        return statistics.median(times), out.stat().st_size


def search(binary, book):
    """Search speed inside an exported book, where Node and a test browser are installed."""
    if not shutil.which("node"):
        return None
    with tempfile.TemporaryDirectory() as tmp:
        page = Path(tmp) / "book.html"
        subprocess.run([str(binary), "convert", str(book), "--out", str(page)], capture_output=True, check=True)
        run = subprocess.run(["node", str(ROOT / "benchmarks/search.mjs"), str(page)], capture_output=True, text=True)
        return run.stdout.strip() if run.returncode == 0 else None


# ---------------------------------------------------------------- report

def processor():
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or platform.machine()


def version():
    git = lambda *a: subprocess.run(["git", "-C", str(ROOT), *a], capture_output=True, text=True).stdout.strip()
    changed = " with uncommitted changes" if git("status", "--porcelain", "--untracked-files=no", "--", ".", ":!docs/BENCHMARKS.md") else ""
    return (git("rev-parse", "--short", "HEAD") or "unknown") + changed


def table(head, rows):
    return "\n".join("| " + " | ".join(r) + " |" for r in [head, ["---"] * len(head), *rows])


def seconds(value):
    return "failed" if value is None else f"{value:.2f} s"


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--bin", type=Path, default=ROOT / f"target/release/metabiblos{EXE}", help="build to measure")
    parser.add_argument("--compare", type=Path, help="older build to measure as well")
    parser.add_argument("--compare-name", default="an older build", help="what to call it in the report")
    parser.add_argument("--books", type=Path, help="folder with books of your own")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--quick", action="store_true", help="small books, one run")
    parser.add_argument("--out", default=str(ROOT / "docs/BENCHMARKS.md"), help="file to write, or - for none")
    args = parser.parse_args()
    for binary in filter(None, [args.bin, args.compare]):
        if not binary.is_file():
            sys.exit(f"{binary} does not exist. Build first: cargo build --release")
    runs = 1 if args.quick else max(1, args.runs)
    problems, speed, phases = [], [], []
    with tempfile.TemporaryDirectory() as tmp:
        books = generated(Path(tmp), args.quick)
        if args.books:
            kinds = {".pdf", ".epub", ".md", ".txt"}
            own = sorted(p for p in args.books.iterdir() if p.suffix.lower() in kinds)
            books += [(f"Own book {i}", f"{p.suffix[1:].upper()}, {p.stat().st_size / MIB:.1f} MiB", p)
                      for i, p in enumerate(own, 1)]
        for name, about, book in books:
            print(f"{name} ...", file=sys.stderr)
            html, size = convert(args.bin, book, "html", runs)
            site, _ = convert(args.bin, book, "site", runs)
            peak, stages = worker(args.bin, book)
            if html is None or site is None:
                problems.append(f"{name} failed: {size if html is None else 'ZIP export'}")
            row = [name, about]
            if args.compare:
                old, _ = convert(args.compare, book, "html", runs)
                row += [seconds(old), seconds(html), f"{old / html:.1f}x" if old and html else "-"]
            else:
                row += [seconds(html)]
            row += [seconds(site), f"{peak:.0f} MiB" if peak else "not known", f"{size / MIB:.1f} MiB" if html else size]
            speed.append(row)
            if book.suffix.lower() == ".pdf" and html is not None:
                parts = [stages.get(k, 0) for k in ("extract", "reconstruct", "pictures", "validate")]
                other = sum(stages.values()) - sum(parts)
                phases.append([name, *(f"{v:.2f} s" for v in [*parts, other])])
            if name in LIMITS and html is not None:
                most, memory = LIMITS[name]
                if html > most or (peak or 0) > memory:
                    problems.append(f"{name} took {html:.2f} s and {peak or 0:.0f} MiB; the limit is {most} s and {memory} MiB")
        found = None if args.quick else search(args.bin, books[0][2])
    middle = ["Before, to HTML", "Now, to HTML", "Speedup"] if args.compare else ["To HTML"]
    report = [
        "# Benchmarks", "",
        "Written by `python3 benchmarks/run.py`. Do not edit by hand: run it again.", "",
        table(["Measured", ""], [
            ["Date", datetime.date.today().isoformat()], ["Version", version()],
            *([["Before", args.compare_name]] if args.compare else []),
            ["System", f"{platform.system()} {platform.release()}, {platform.machine()}"],
            ["Processor", f"{processor()}, {os.cpu_count()} CPUs"],
            ["Method", f"Median of {runs} run(s) of `metabiblos convert`, including program start and writing the file"]]), "",
        "## Conversion", "",
        table(["Book", "Contents", *middle, "To ZIP site", "Peak memory", "HTML size"], speed), "",
        "Peak memory is that of the import worker, which does the heavy part.", "",
        "## Where PDF time goes", "", "One import each, without writing the export.", "",
        table(["Book", "Reading text", "Working out layout", "Cutting pictures", "Checking and writing", "Other"], phases), "",
        *(["## Search in an exported book", "", f"The Markdown book above, 100 searches. Browser version, then times: {found}", ""] if found else []),
        "## Limits", "",
        *(f"- {n}: at most {s} s and {m} MiB." for n, (s, m) in LIMITS.items()),
        f"- Result: {'; '.join(problems) if problems else 'all conversions worked and stayed within the limits'}.", "",
        "The generated books are regular and simple. Real books vary more: use `--books FOLDER` to add your own.", "",
    ]
    text = "\n".join(report)
    print(text)
    if args.out != "-":
        Path(args.out).write_bytes(text.encode())
    sys.exit(bool(problems))


main()
