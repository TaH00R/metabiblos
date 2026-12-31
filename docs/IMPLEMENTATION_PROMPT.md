# Master Claude Code implementation prompt

You are the engineering agent for METABIBLOS, an original open-source, Rust-first book-to-web platform. Read README.md, AGENTS.md, CLAUDE.md and all docs before implementation; inspect git status and existing source. Work within this repository only. Preserve user work.

Goal for this session: deliver the first working release candidate as far as validated progress permits, not the entire future ecosystem. Follow MVP.md acceptance; start with Markdown/TXT → MDM → HTML → CLI, then local persistence/server → real Studio preview/edit/export, then EPUB and basic text PDF if the earlier gate is green. Implement source provenance and clear unsupported-format diagnostics. Build six distinct accessible original theme presets, responsive reader, offline search, single HTML and static ZIP. Use no mock functionality. Local-first, no mandatory external services or AI. Do not add hosted auth, collaboration, OCR, native apps or plugin marketplace until the core path is proven.

Process:
1. Inventory tools and repo, write a concrete task list with acceptance checks, select compatible dependency versions and record decisions.
2. Create the minimal workspace and schema, fixtures, contracts and tests. Establish CI scripts.
3. Implement each vertical slice; run relevant tests, fix failures, inspect exported HTML in a browser where available.
4. Create Studio with real endpoints, honest loading/error states, chapter outline, editable blocks, live theme preview, save/reopen and artifact download. Validate mobile and keyboard flows.
5. Harden archive handling/sanitization/quotas and local API origin protection. No external book downloads or DRM bypass. Do not execute imported code. Test bad files, cancellation and stale revisions.
6. Verify offline artifact integrity and document exact limitations of extraction. Run all configured checks, write a measured benchmark only if actually run.
7. Update README with real run instructions, format support matrix, screenshots where available, CHANGELOG and outstanding tasks. Summarize files changed, exact test commands/results, remaining risks, and the next milestone.

Do not ask about trivial implementation details; use documented defaults and record reversible decisions. Ask before license finalization, external paid services, public deployment or irreversible changes. Do not publish, push or commit credentials. Never claim a feature is shipped because a stub or screenshot exists. If time is limited, stop at a complete, tested vertical slice instead of unfinished broad scope.
