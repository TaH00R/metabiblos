# Testing and quality gates

## Test layers
- Rust unit: schema invariants, parser adapters, normalization, IDs, escaping, paths, themes, search and revision logic.
- Golden fixtures: expected semantic JSON and rendered DOM; normalize only volatile IDs/timestamps, never normalize away missing content.
- Integration: import→edit→export for each supported format; CLI and HTTP parity.
- Contract: JSON Schema/OpenAPI consistency, job state transitions, revision conflicts, error mapping.
- UI unit/integration: import feedback, tree navigation, editing, theme controls, refused edits, download.
- Playwright E2E: start actual server, upload authorized fixture, edit, choose theme, export, open offline HTML/ZIP, search and keyboard navigation.
- Accessibility: automated axe plus manual keyboard/screen reader, zoom/reflow and contrast checks.
- Security: adversarial inputs from SECURITY_PRIVACY; fuzz parser boundaries and MDM deserialization with resource constraints.
- Recovery: interrupted import/export, restart while job active, disk full, stale revision, damaged project folder, leftover temporary files, cancellation.
- Cross-platform: Linux first; Windows/macOS smoke before claiming support. Test browser engines and offline file://.

## Quality metrics
Measure extraction text coverage/character error rate against manually verified fixture truth, reading-order pair accuracy, heading precision/recall, figure/asset recall, table cell match and equation exactness on supported subset. Report per-format and per-layout, not one misleading global number. Visually inspect differences. Benchmark parse latency, peak RSS, index build/query latency, output size and export startup time on fixed machine/corpus with cold/warm distinction.

## Proposed MVP targets (not measured)
- All deterministic synthetic Markdown and simple EPUB fixture text recovered and in order.
- No silent missing text: unsupported content gets explicit diagnostics.
- Offline export no network requests, broken internal links or missing supported assets.
- No critical/serious automated accessibility violations on reference reader screens, plus manual checks.
- Initial benchmark target 100-page simple text PDF under 10 seconds and peak worker RSS below 512 MiB on documented developer machine; revise after baseline. Search p95 under 50 ms on reference 100k-token offline book, measured on named browser/device.
- No unresolved critical/high exploitable findings in release scope.

## CI gate
Run cargo fmt --check, cargo clippy --workspace --all-targets -- -D warnings, cargo test --workspace; frontend typecheck, lint, unit and production build; E2E smoke and artifact integrity/offline tests; dependency and license audit. Commands must correspond to actual configured scripts. Pin toolchain/lockfiles, cache safely, upload failure logs without private book data. Do not state tests pass without actual command output.
