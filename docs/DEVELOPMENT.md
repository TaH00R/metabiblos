# Development workflow

## Setup decisions
Rust stable with pinned toolchain/MSRV chosen during implementation, Node LTS with selected package manager and lockfile, Python managed through uv only for optional ML workers. Linux-first development; no Electron. Check installed tools and platform first; do not silently install global packages. Select dependency versions from actual compatible releases and licenses. Record choices in ADRs.

## Commands
Needs Rust (pinned in `rust-toolchain.toml`), Node 24 or newer, and Python 3 for fixtures and benchmarks.

```bash
make build      # Studio and debug binary
make dev        # build, then run the Studio
make check      # formatting, clippy, types, lint
make test       # Rust and Studio unit and integration tests
make e2e        # browser tests: Studio in Chromium, exports in Chromium and Firefox
make audit      # npm audit and cargo deny (needs cargo-deny)
make bench      # release build, then write docs/BENCHMARKS.md
make broken-pdfs  # import 1,136 awkward PDFs and damaged copies (downloads 155 MB once)
make fixtures   # regenerate the binary fixtures
make golden     # accept new golden files; review the diff before committing
```

First-time setup: `cd apps/studio && npm ci && npx playwright install chromium firefox`. Set `E2E_WEBKIT=1` to add WebKit where its system libraries are available.

| Variable | Purpose |
|---|---|
| `METABIBLOS_STUDIO_DIR` | Built Studio files; default is `studio/` beside the program, then `apps/studio/dist` |
| `METABIBLOS_TOKEN` | Fixed launch key of 16+ characters, for automated tests only |

## Without make
Windows has no `make`. In PowerShell, from the repository's folder:

```powershell
# build and run
npm --prefix apps/studio run build
cargo run --release -- serve

# check
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
npm --prefix apps/studio run typecheck
npm --prefix apps/studio run lint

# test
cargo test --workspace
npm --prefix apps/studio run test

# browser tests: build the Studio and `cargo build` first
npm --prefix apps/studio run e2e
```

```powershell
# benchmarks: rewrites docs/BENCHMARKS.md
cargo build --release
python benchmarks/run.py
python benchmarks/run.py --books C:\path\to\books   # with your own books, without naming them
```

Files are checked out with LF line endings on every system (`.gitattributes`). If yours still have CRLF, exported books are broken and golden tests fail; make a fresh clone.

## Conventions
Rust error enums with actionable codes; Result boundaries, no panics on user data. Model serde types and validation separate. TypeScript strict mode, no unchecked any across API. Pure rendering where feasible; adapters handle IO. Explicit resource budgets and cancel support. Tests accompany bug fixes. Public API docs for crates, JSON models and CLI. Keep incremental commits focused.

## Definition of done
Feature is connected to real workflow, with validation, errors, tests, accessible UI, docs and security consideration. No fake endpoints, placeholder UI masquerading as implementation, TODO acceptance criteria or synthetic benchmark claims. Update support matrix, roadmap and CHANGELOG; report actual commands/results and known gaps. Do not publish or push without owner request.

## ADR template
Date/status; decision; context; alternatives; consequences; security/licensing; evidence; revisit trigger. Initial ADRs: document schema; PDF adapter; sanitization/preview isolation; editor choice; persistence/atomicity; license.
