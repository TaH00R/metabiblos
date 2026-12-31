#!/usr/bin/env python3
"""Measures the release build on generated books. Usage: python3 benchmarks/run.py (about 10 s)

Reports the median of 5 runs. Peak memory is that of the largest process, the import worker.
"""
import importlib.util, os, platform, resource, statistics, subprocess, sys, tempfile, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/metabiblos"
WORDS = ("river stone lantern harbour copper evening ledger quiet mountain signal weather ship paper "
         "garden window letter bridge winter morning forest").split()


def sentence(seed, n):
    return " ".join(WORDS[(seed * 7 + i * i) % len(WORDS)] for i in range(n)).capitalize() + "."


def markdown(tokens):
    out, count, chapter = [], 0, 0
    while count < tokens:
        if count >= chapter * 5000:
            chapter += 1
            out.append(f"# Chapter {chapter}")
        out.append(" ".join(sentence(count + i, 14) for i in range(6)))
        count += 84
    return "\n\n".join(out)


def make_pdf(folder, pages):
    spec = importlib.util.spec_from_file_location("generate", ROOT / "fixtures/generate.py")
    source = (ROOT / "fixtures/generate.py").read_text().replace("HERE = Path(__file__).parent", f"HERE = Path({str(folder)!r})")
    scope = {"__name__": "generate", "__file__": spec.origin}
    exec(compile(source, "generate.py", "exec"), scope)
    body = [(20, ["A Heading"])] + [(11, [sentence(i, 12) for i in range(j, j + 6)]) for j in range(0, 36, 6)]
    scope["pdf"]("bench.pdf", [(scope["page"](n + 1, body), False) for n in range(pages)])


def measure(args):
    times = []
    for _ in range(5):
        start = time.perf_counter()
        subprocess.run([BIN, *args], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        times.append(time.perf_counter() - start)
    return statistics.median(times)


def peak(args):
    code = ("import resource,subprocess,sys;subprocess.run(sys.argv[1:],check=True,stdout=-3,stderr=-3);"
            "print(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)")
    return int(subprocess.run([sys.executable, "-c", code, str(BIN), *args], check=True, capture_output=True, text=True).stdout) // 1024


def main():
    if not BIN.exists():
        sys.exit("Build first: cargo build --release")
    print(f"{platform.system()} {platform.release()}, {os.cpu_count()} CPUs")
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        (tmp / "book.md").write_text(markdown(100_000))
        make_pdf(tmp, 100)
        for name, label in [("book.md", "100k-word Markdown"), ("bench.pdf", "100-page text PDF")]:
            for fmt, ext in [("html", "html"), ("site", "zip")]:
                out = tmp / f"out.{ext}"
                args = ["convert", str(tmp / name), "--format", fmt, "--out", str(out)]
                print(f"{label} -> {fmt}: {measure(args):.2f} s, peak {peak(args)} MiB, output {out.stat().st_size / 1024:.0f} KiB")


main()
