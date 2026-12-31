# Status

Measured 2026-12-31 on Linux 7.4, 12 CPUs, Rust 1.100.1, Node 26.15.

## MVP acceptance

| # | Requirement | State |
|---|---|---|
| 1 | Import with progress, cancel, retry, errors | Done |
| 2 | Outline, source positions, warnings, OCR-needed state | Done |
| 3 | Edit text and metadata, undo and redo | Done |
| 4 | Ten themes with editable colors, type and navigation | Done |
| 5 | Responsive, keyboard-usable reader | Done; no manual screen reader test |
| 6 | HTML and ZIP work offline, from disk and over HTTP | Done in Chromium and Firefox |
| 7 | CLI and server agree | Tested with the EPUB fixture |
| 8 | Nothing is kept after the Studio stops | Done |

## Measurements

Current speed and memory are in [BENCHMARKS](BENCHMARKS.md), which `make bench` rewrites. The tables here are earlier runs.

| What | Result | Target |
|---|---|---|
| 100-page generated text PDF to HTML | 0.07 s, 13 MiB peak | 10 s, 512 MiB |
| 100,000-word Markdown to HTML | 0.02 s, 11 MiB peak | none |
| Search in that book, Chromium 161 | p50 2.4 ms, p95 2.9 ms | p95 50 ms |

Speed of PDF import, before and after pages were read in parallel and fonts reused. Same day, a slower machine: arm64 Linux, 2 CPUs. Median of 7 runs of `convert` to HTML; output identical.

| Book | Before | After |
|---|---|---|
| "Free Culture" from the pdf.js collection, 352 pages | 1.12 s | 0.53 s |
| Generated LaTeX book, 256 pages, 897 pictures and formulas | 2.27 s | 1.13 s |
| One page with very large masked images | 3.88 s | 3.72 s |

The table above was not measured again. The books there are generated and simple. Real books with many images or fonts will be slower. Repeat with `make bench`.

## PDF quality

Compared with Poppler's `pdftotext`, which is a reference and not the truth. "Order" is the share of its five-word sequences that we also produce. Page headers and footers are removed on purpose and count against both numbers. The books are private copies and are not in this repository; `benchmarks/corpus.py` scores any folder.

"Before" is the first engine, "text only" is the version before pictures and formulas.

| Book | Pages | Words: before, text only, now | Order: before, text only, now | Pictures | Formulas | Tables | Chapters |
|---|---|---|---|---|---|---|---|
| Programming manual printed from Chrome | 721 | 92.9, 93.4, 93.4% | 88.4, 91.7, 91.4% | 112 | 1 | 3 | 111 |
| Operating systems textbook | 1,273 | 98.4, 98.8, 98.4% | 94.1, 95.7, 94.3% | 346 | 29 | 30 | 44 |
| Machine learning textbook | 279 | 88.6, 98.1, 97.8% | 82.2, 94.7, 91.9% | 153 | 58 | 0 | 14 |
| Algorithms textbook with much math | 1,313 | 87.7, 95.1, 91.5% | 68.2, 84.8, 71.3% | 239 | 1,477 | 4 | 52 |

The last step lowers the scores slightly, and for the algorithms book clearly. Letters inside pictures and formulas are now stored as descriptions in a different order, and small capitals and ligatures are joined into whole words where the reference splits them. An earlier version of this page said that no sentences were lost. That was wrong: a last line of a page that happened to name the page's number was taken for a footer. This is fixed. A line-by-line check now finds no missing sentence in these four books, only page headers and formulas whose letters `pdftotext` itself cannot name. About 45 pages of these books were also compared by eye with the original. Import takes 2 to 10 seconds per book.

pdf.js test collection, 1,136 files that broke other readers, 370 of which contain text:

| | Before | Now |
|---|---|---|
| At least 90% of words read (measured before pictures were added) | 229 | 314 |
| Refused although they contain text | 68 | 19 |

The 19 are encrypted (7), use letters the file does not identify (7), or are unusual in other ways (5). `make broken-pdfs` repeats the run and adds 720 deliberately damaged copies. None crash or hang; what can be read depends on what was destroyed.

## Not done or not checked

- **Extraction quality** has been checked for PDF only (below). EPUB and Markdown have not been tried on real books.
- **PDF gaps.** Known from the four books:
  - Formulas inside a sentence are text, and roots, fractions or binomials there can be out of order. Some short one-line formulas are treated the same way.
  - A few tables stay pictures, or merge their header with the first row.
  - Lists lettered "a.", "b." stay paragraphs.
  - Text boxes that contain a picture are kept as one picture, with their text as the description.
  - Figure descriptions are made from captions and labels; someone should improve them.
- **Safari/WebKit** was not tested; it could not start on the development machine.
- **Windows:** the Rust tests pass on Windows 11 (2026-12-31). The Studio and browser tests were not run there.
- **macOS** was not tested. Memory and CPU limits apply only on Linux.
- **Screen readers** were not tried. Automated axe checks find no serious or critical problems.
- **No fuzzing**, no disk-full test, no OpenAPI file and no SBOM yet.
- **Math** from Markdown and EPUB is shown as TeX source.
- **Images in the Studio** cannot be added or replaced.

## Next

1. Publish the full Studio as the browser version, then tests on phones and Safari, see [BROWSER_VERSION](BROWSER_VERSION.md).
2. Try real, licensed books and add the failures as fixtures.
3. Milestone 0.3: OCR, DOCX and HTML import.
