# Roadmap and dependencies

MVP phases are ordered, not promises of completion in one day. Every release needs a working vertical slice, docs, actual tests, and a known-limitations list. Dates depend on staffing and fixture results.

Status: the 0.1 and 0.2 deliverables are implemented and tested on Linux. They are not released. See [STATUS](STATUS.md) for what was checked and what is missing.

**Changed 2026-12-31:** the [browser version](BROWSER_VERSION.md) comes next, ahead of 0.3. It replaces hosted conversion as the way to offer METABIBLOS online, so accounts and collaboration (0.9) are no longer needed for that. The same day, the library was removed: METABIBLOS converts books and does not keep them.

| Release | Deliverable | Exit gate |
|---|---|---|
| 0.1 | MDM schema, Markdown/TXT import, persistence, renderer, CLI | Import→validate→export offline; golden tests |
| 0.2 | Local server, Studio, six themes, EPUB/text PDF | Full MVP acceptance; source warnings; round-trip |
| 0.3 | OCR adapter, review UI, complex layout, DOCX/HTML | Annotated extraction benchmark; confidence review |
| 0.4 | Static publishing, extra exports, PWA | Offline and deployment smoke; publish rights flow |
| 0.5 | Bookmarks and notes in exported books, stronger search | Annotation tests |
| 0.6 | Optional AI, semantic search, knowledge graph | Grounding evaluation, consent, provenance and review |
| 0.7 | Interactive components (math/charts/quizzes first) | Typed component schema, sandbox and content-review gates |
| 0.8 | SDK/plugins, desktop/mobile | Compatibility matrix, permission enforcement |
| 0.9 | Hosted accounts, collaboration, revisions/branching | Tenant isolation, merge tests, backup restore |
| 1.0 | Hardening, performance, releases and docs | Supported-format matrix and measured release report |

## First development session (prioritize, do not timebox safety)
1. Initialize repo, toolchain, lint/CI, small synthetic fixture; ADR for schema/API.
2. Model, validation and diagnostics; Markdown parser.
3. Renderer, assets, safe output and CLI; verify with fixture under offline browser.
4. Revision checking; Axum endpoints with basic origin protection.
5. Studio import, chapter outline, edit and preview.
6. Add EPUB and basic PDF adapters only if core gates green; actual diagnostics.
7. Theme presets, static ZIP, offline search, screenshot and E2E.
8. Document limitations, audit dependencies/security, update CHANGELOG and release only if gates pass.

## Deferred research
Complex scanned textbooks, handwritten annotations, math OCR, semantic extraction, automatic diagrams/simulations, cross-edition anchoring and collaborative CRDTs are research-heavy. Start with representative fixtures and measurable baselines. Don't claim support until verified. Keep imported and generated content distinct.
