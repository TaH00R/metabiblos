# Architecture

## Principles
Dependency inversion, typed IR, portable exports, explicit resource limits, deterministic processing and isolated untrusted inputs. Start with a modular monolith, not distributed services.

```mermaid
flowchart LR
 A[Input bytes] --> B[Probe and validate]
 B --> C[Parser adapter]
 C --> D[Normalize and reconstruct]
 D --> E[Validate MDM]
 E --> F[Open book]
 F --> G[Studio API]
 G --> H[Editor and preview]
 F --> I[Renderer and indexer]
 I --> J[HTML and assets]
 I --> K[Static ZIP]
 C --> L[Diagnostics and source mapping]
 L --> H
```

## Repository and dependency boundaries

```
apps/{cli,server,studio,desktop,mobile}
crates/{document-model,core,parsers,layout,renderer,exporters,search,assets,themes,annotations,versioning,storage,publishing,plugin-runtime,wasm}
packages/{editor,reader,sdk,theme-sdk,components}
intelligence/{ocr,layout-detection,equation-recognition,semantic-analysis,knowledge-graph}
themes/ extensions/ templates/ fixtures/ benchmarks/ tests/ infrastructure/ docs/
```

Only scaffold crates needed by the active milestone; do not manufacture empty apps. Core depends on model and interfaces, not Axum, UI, DB or ML. Adapters implement Parser, AssetStore, Renderer and SearchIndexer traits. Apps orchestrate and enforce policy. The frontend consumes generated or fixture-tested API types, not Rust internals. ML workers communicate through versioned JSON messages and asset references; never link Python into the core process.

## Stack and deployment
- Rust stable/Cargo workspace; select exact MSRV after probing dependencies, pin via rust-toolchain.toml.
- Rust serde model, JSON Schema generated/checked against fixtures; no ORM types in model.
- Axum + Tokio for HTTP; Open books live in memory, with their pictures in a temporary folder. Blocking extraction runs in bounded subprocess workers, not Tokio request tasks.
- React + TypeScript + Vite; select an editor framework after a round-trip spike, candidate Tiptap/ProseMirror.
- PDF adapter: evaluate PDFium distribution/license/platform support and alternative text extractors with the fixture corpus. Never assume PDF text extraction supplies semantic layout.
- EPUB: ZIP container validation, OPF manifest/spine, XHTML parsing and sanitizer; no executing scripts.
- Offline search: small index shipped with output; evaluate MiniSearch or a Rust index with portable JS query implementation. BM25 and SearchGO integration are later options, not dependencies.
- Python/PyTorch/OCR workers optional. ONNX only when model parity is demonstrated.
- Docker Compose local single instance. Postgres/Redis/object storage only for hosted scaling after profiling; no Kubernetes prerequisite.
- Tauri and Flutter later consume versioned contracts; WASM supports safe pure transformations first, not automatic native PDF/OCR parity.

## Persistence
The Studio keeps nothing. An open book is held in memory with a revision ID, so that a second window cannot overwrite the first unnoticed. Converted pictures are in a temporary folder that is deleted when the server stops, or by the next start after a crash.

Project folders are for the command line (`import`, `validate`, `inspect`, `export`): `manifest.json`, `documents/`, `revisions/`, `source/` and `assets/`. They are built beside their final place and moved there in one step. Pictures are named by their SHA-256.

## Import pipeline
Probe magic bytes, reject unsupported/encrypted/oversized containers, assign job ID, hash source, parse boundedly, reconstruct and normalize, validate schema, generate diagnostic report, stage assets, commit project. Progress states queued/running/succeeded/failed/canceled, with per-stage progress advisory. Cancellation kills/cleans isolated worker. Partial extraction can be a successful project only with visible diagnostic limitations; fatal parser errors cannot silently become empty books.

## Export pipeline
Snapshot a revision and sanitized theme → render semantic HTML → build TOC, links, search index → package assets → validate offline links and accessibility → atomic artifact write. Single-file export embeds bounded assets and index; oversized projects offer ZIP, not truncated output. No source PDFs bundled by default. Escape all text/attributes, sanitize HTML and CSS, enforce trusted renderer boundaries. Exported reader state lives in browser storage (optional); file:// support explicitly tested.

## Observability and failure
Structured logs with job/project IDs; no source text or secrets. Distinguish unsupported format, malformed source, quota, parser failure, invalid model, export failure and cancel. Record durations and peak memory per stage; expose health/readiness only where meaningful. Local mode must not require network, telemetry or cloud credentials.

## Architectural evolution
P0 local engine + Studio; P1 isolated OCR; P2 multi-user storage, auth, job queues, plugins and collaborative CRDT revisions. Hosted architecture must pass threat model and tenant-isolation tests before exposure.
