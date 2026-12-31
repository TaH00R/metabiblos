#!/usr/bin/env python3
"""Builds the website into apps/web/dist: static files for any host. Needs Python, the Rust toolchain and Node with the Studio's packages."""
import hashlib, json, os, shutil, subprocess, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TARGET = "wasm32-unknown-unknown"
BINDGEN = "0.2.132"  # The same as in Cargo.toml.
OUT = HERE / "dist"


def run(*args, **kw):
    return subprocess.run([str(a) for a in args], cwd=ROOT, check=True, **kw)


def licenses():
    """The license texts of everything compiled into the site."""
    data = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET, stdout=subprocess.PIPE).stdout)
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    todo = [next(i for i, p in packages.items() if p["name"] == "metabiblos-web")]
    used = set()
    while todo:
        at = todo.pop()
        if at not in used:
            used.add(at)
            # Build and test tools are not part of the result.
            todo += [d["pkg"] for d in nodes[at]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    out, without = [f"METABIBLOS\n\n{(ROOT / 'LICENSE').read_text()}"], []
    for package in sorted((packages[i] for i in used), key=lambda p: (p["name"], p["version"])):
        if package["source"] is None:
            continue
        folder = Path(package["manifest_path"]).parent
        texts = sorted(f for f in folder.rglob("*") if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")))
        if not texts:
            without.append(f"{package['name']} {package['version']}")
        body = "\n\n".join(f"[{f.relative_to(folder)}]\n{f.read_text(errors='replace').strip()}" for f in texts)
        out.append(f"{package['name']} {package['version']}\nLicense: {package['license']}\n{package['repository'] or ''}\n\n{body or 'The package holds no license text of its own; see the license named above.'}")
    if without:
        print("no license text in:", ", ".join(without))
    return ("\n\n" + "=" * 80 + "\n\n").join(out) + "\n"


def bindgen():
    found = ROOT / "target/tools/bin" / ("wasm-bindgen.exe" if os.name == "nt" else "wasm-bindgen")
    version = subprocess.run([found, "--version"], capture_output=True, text=True).stdout if found.exists() else ""
    if BINDGEN not in version:
        run("cargo", "install", "wasm-bindgen-cli", "--version", BINDGEN, "--locked", "--root", ROOT / "target/tools")
    return found


tool = bindgen()
run("cargo", "build", "--locked", "-p", "metabiblos-web", "--target", TARGET, "--profile", "web")
made = ROOT / "target/web-converter"
shutil.rmtree(made, ignore_errors=True)
run(tool, "--target", "web", "--no-typescript", "--remove-name-section", "--remove-producers-section", "--out-dir", made, ROOT / "target" / TARGET / "web/metabiblos_web.wasm")
# The name changes with the content, so an old page never gets a new converter.
digest = hashlib.sha256(b"".join(f.read_bytes() for f in sorted(made.iterdir()))).hexdigest()[:12]
folder = f"assets/converter-{digest}"
npx = shutil.which("npx") or sys.exit("Node is needed: https://nodejs.org")
subprocess.run([npx, "vite", "build", "--mode", "web"], cwd=ROOT / "apps/studio", check=True, env={**os.environ, "VITE_CONVERTER": folder})
shutil.copytree(HERE / "site", OUT, dirs_exist_ok=True)
shutil.copytree(made, OUT / folder)
(OUT / "licenses.txt").write_text(licenses())
print(f"built {OUT.relative_to(ROOT)}: {sum(f.stat().st_size for f in OUT.rglob('*') if f.is_file()) / 1e6:.1f} MB")
