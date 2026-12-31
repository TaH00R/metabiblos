# Development workflow

## Setup decisions
Rust stable with pinned toolchain/MSRV chosen during implementation, Node LTS with selected package manager and lockfile, Python managed through uv only for optional ML workers. Linux-first development; no Electron. Check installed tools and platform first; do not silently install global packages. Select dependency versions from actual compatible releases and licenses. Record choices in ADRs.

## Commands
Needs Rust (pinned in `rust-toolchain.toml`), Node 24 or newer, and Python 3 for fixtures and benchmarks.

```bash
make build      # Studio and debug binary
make dev        # build, then run the Studio with a library in ./.metabiblos
make check      # formatting, clippy, types, lint
make test       # Rust and Studio unit and integration tests
make e2e        # browser tests: Studio in Chromium, exports in Chromium and Firefox
make audit      # npm audit and cargo deny (needs cargo-deny)
make bench      # release build, conversion and search timings
make broken-pdfs  # import 1,136 awkward PDFs and damaged copies (downloads 155 MB once)
make fixtures   # regenerate the binary fixtures
make golden     # accept new golden files; review the diff before committing
```

First-time setup: `cd apps/studio && npm ci && npx playwright install chromium firefox`. Set `E2E_WEBKIT=1` to add WebKit where its system libraries are available.

| Variable | Purpose |
|---|---|
| `METABIBLOS_DATA_DIR` | Library location; default is the user data directory |
| `METABIBLOS_STUDIO_DIR` | Built Studio files; default is `studio/` beside the program, then `apps/studio/dist` |
| `METABIBLOS_TOKEN` | Fixed launch key of 16+ characters, for automated tests only |

## Conventions
Rust error enums with actionable codes; Result boundaries, no panics on user data. Model serde types and validation separate. TypeScript strict mode, no unchecked any across API. Pure rendering where feasible; adapters handle IO. Explicit resource budgets and cancel support. Tests accompany bug fixes. Public API docs for crates, JSON models and CLI. Keep incremental commits focused.

## Definition of done
Feature is connected to real workflow, with validation, errors, tests, accessible UI, docs and security consideration. No fake endpoints, placeholder UI masquerading as implementation, TODO acceptance criteria or synthetic benchmark claims. Update support matrix, roadmap and CHANGELOG; report actual commands/results and known gaps. Do not publish or push without owner request.

## ADR template
Date/status; decision; context; alternatives; consequences; security/licensing; evidence; revisit trigger. Initial ADRs: document schema; PDF adapter; sanitization/preview isolation; editor choice; persistence/atomicity; license.
