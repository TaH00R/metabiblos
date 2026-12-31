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

## PDF quality

Compared with Poppler's `pdftotext`, which is a reference and not the truth. "Order" is the share of its five-word sequences that we also produce. Page headers and footers are removed on purpose and count against both numbers. The books are private copies and are not in this repository; `benchmarks/corpus.py` scores any folder.

| Book | Pages | Words before | Words now | Order before | Order now | Chapters now |
|---|---|---|---|---|---|---|
| Programming manual printed from Chrome | 721 | 92.9% | 93.4% | 88.4% | 91.7% | 111 |
| Operating systems textbook | 1,273 | 98.4% | 98.8% | 94.1% | 95.7% | 44 |
| Machine learning textbook | 279 | 88.6% | 98.1% | 82.2% | 94.7% | 14 |
| Algorithms textbook with much math | 1,313 | 87.7% | 95.1% | 68.2% | 84.8% | 52 |

pdf.js test collection, 1,136 files that broke other readers, 370 of which contain text:

| | Before | Now |
|---|---|---|
| At least 90% of words read | 229 | 314 |
| Refused although they contain text | 68 | 19 |

The 19 are encrypted (7), use letters the file does not identify (7), or are unusual in other ways (5). `make broken-pdfs` repeats the run and adds 720 deliberately damaged copies. None crash or hang; what can be read depends on what was destroyed.

## Not done or not checked

- **Extraction quality** has been checked for PDF only (below). EPUB and Markdown have not been tried on real books.
- **PDF gaps:** pictures are not imported, tables become plain rows, and formulas lose symbols when the file does not name them.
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
