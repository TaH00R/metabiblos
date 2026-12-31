# Status

Measured 2026-12-31 on Linux 7.4, 12 CPUs, Rust 1.100.1, Node 26.15.

## MVP acceptance

| # | Requirement | State |
|---|---|---|
| 1 | Import with progress, cancel, retry, errors | Done |
| 2 | Outline, source positions, warnings, OCR-needed state | Done |
| 3 | Edit text and metadata, undo and redo, durable save | Done |
| 4 | Six themes with editable colors, type and navigation | Done |
| 5 | Responsive, keyboard-usable reader | Done; no manual screen reader test |
| 6 | HTML and ZIP work offline, from disk and over HTTP | Done in Chromium and Firefox |
| 7 | CLI and server agree | Tested with the EPUB fixture |
| 8 | Reopen after restart; delete removes everything | Done |

## Measurements

| What | Result | Target |
|---|---|---|
| 100-page generated text PDF to HTML | 0.07 s, 13 MiB peak | 10 s, 512 MiB |
| 100,000-word Markdown to HTML | 0.02 s, 11 MiB peak | none |
| Search in that book, Chromium 161 | p50 2.4 ms, p95 2.9 ms | p95 50 ms |

The books are generated and simple. Real books with many images or fonts will be slower. Repeat with `make bench`.

## Not done or not checked

- **Extraction quality** has been checked on small self-made fixtures and one LibreOffice file, not on a corpus of real books. PDF results in particular will vary.
- **Safari/WebKit** was not tested; it could not start on the development machine.
- **Windows and macOS** were not tested. Memory and CPU limits apply only on Linux.
- **Screen readers** were not tried. Automated axe checks find no serious or critical problems.
- **No fuzzing**, no disk-full test, no OpenAPI file and no SBOM yet.
- **Math** is shown as TeX source.
- **Images in the Studio** cannot be added or replaced.
- **Revision history** is stored but has no screen for browsing or restoring.
- **CI** is configured in `.github/workflows/ci.yml` but has never run.

## Next

1. Try real, licensed books and add the failures as fixtures.
2. Choose a license.
3. Milestone 0.3: OCR, DOCX and HTML import, better PDF layout.
