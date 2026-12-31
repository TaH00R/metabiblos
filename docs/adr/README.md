# Decisions

All accepted 2026-12-31. Each says what would make us look again.

## 1. The document schema comes from the Rust types
`schemas/mdm.schema.json` is generated and checked by a test, so it cannot drift. The Studio's TypeScript types are written by hand and tested against documents the Rust converters produced.
**Revisit** when a third client needs types.

## 2. PDF text through `hayro`
Replaces `pdf-extract`, which was the first choice and failed on real files: it lost 24 of 279 pages in one ordinary textbook and refused 68 of the 370 pdf.js test files that contain text. `hayro` is pure Rust under MIT or Apache-2.0, rebuilds damaged file indexes, and reports each letter's position, width, font and Unicode value. Layout is still ours (`pdf.rs`); reading glyphs is separate (`pdf_text.rs`), so the library can be swapped.

Rules that follow from this:
- A page that crashes or runs over 8 seconds keeps the text read so far and is reported.
- Letters a font does not name are guessed from their codes only when the result reads like language, and always with a warning. Otherwise the page is marked as needing OCR.
- Encrypted files are refused, even if they open without a password. A leftover reference to a missing encryption record does not count as encryption.

**Cost:** the program grows by about 5.5 MB, mostly built-in fonts and character maps.
**Revisit** for Brotli-compressed files, which `hayro` cannot read yet, .

## 3. Imported markup is converted by whitelist, never sanitized and passed on
HTML becomes MDM blocks and nothing else, so there is no raw markup in the model to clean later. The renderer escapes all text. Exports carry a content security policy: a single file allows only the built-in script, by hash, and a site allows only its own files. Previews run in a sandboxed frame with its own origin.
**Cost:** publisher styling and SVG are lost.

## 4. Parsing runs in a subprocess
The program starts itself as a worker with limits on memory (1 GiB), CPU and wall time (60 s), and file size, and drops network access where the kernel allows it. Limits are enforced on Linux only. Elsewhere the timeout and process isolation still apply.
**Revisit** before any hosted use, which needs container isolation.

## 5. One ProseMirror instance per text block
The MDM document stays the source of truth, and ProseMirror edits only a run of inline text. Round trips are tested on every fixture. A single whole-document editor (such as Tiptap) would need its own schema for tables, figures and provenance, and its undo would compete with ours.
**Cost:** a selection cannot span blocks. Long chapters load 150 blocks at a time.

## 6. Project folders appear in one step
For the command line, a project directory holds immutable files (`source/`, `assets/`, `documents/<hash>.json`, `revisions/<id>.json`) and a manifest. It is built under a temporary name and renamed, so an interrupted import leaves nothing that looks like a project.
**Changed** by decision 12: the Studio no longer saves into projects, so later revisions and the SQLite index are gone.

## 7. Themes are typed tokens, without custom CSS
Every value is a checked color, a number in range, or a named choice, so a theme cannot inject anything. Text colors under 4.5:1 contrast are refused. Fonts are system stacks: nothing to license or download, but the look varies by system.
**Revisit** when themes can be shared.

## 8. Reader search without an index library
The reader scans normalized text and ranks by word starts and phrases. On a 100,000-word book it takes about 3 ms, so an inverted index would only add size.
**Revisit** for libraries of many books.

## 9. What PDF text cannot carry is cut from the page
Diagrams, photos and display formulas are drawn with `hayro` and stored as pictures; the letters inside become the description or text version, so they stay searchable. Rebuilding formulas as TeX was rejected: PDF holds only positioned glyphs, and a wrong formula that looks right is worse than a picture. Tables become real tables only when their rows and columns are unambiguous.
**Cost:** formula pictures cannot be edited or reflowed, and a formula-heavy book gains thousands of small files.
**Revisit** if a formula recognizer can report when it is unsure.

## 10. License: MIT
Chosen by the owner on 2026-12-31 over the AGPL-3.0-or-later proposed earlier. Anyone may use, change and sell the code, also in closed products, if they keep the notice. Dependencies are limited to permissive licenses and MPL-2.0, whose terms cover only its own files (see `deny.toml`).
**Cost:** people who host a changed version need not share their changes.

## 11. Online use runs in the visitor's browser
Decided with the owner on 2026-12-31. The public version is static files, with conversion in the browser. The alternative, converting on a server, needs accounts, tenant isolation, quotas and custody of other people's books.
**Cost:** slower imports, tighter memory limits on phones, and work that is lost with the tab unless downloaded.
**Go**, on 2026-12-31: a 1,313-page book converts in about 8 s in the browser, with a 3 MB download and the same result as the local version ([numbers](../BROWSER_VERSION.md)).
**Revisit** if phones cannot cope.

## 12. A converter, not a library
Decided by the owner on 2026-12-31. The Studio opens a book, lets you check and change it, and gives you the file. The list of saved books, its database, revision history and data folder were removed. Open books live in memory; pictures and prepared downloads are in a temporary folder that goes when the server stops.
**Cost:** edits are lost when the server stops, and a book must be converted again to change it later. The Studio says so on its first and last screens.
**Revisit** if people ask to continue editing later. A project file to download and open again would do, without a library.

## 13. Pages are read on several threads
Pages do not depend on each other once fonts are named, so up to four threads read text and cut pictures. Results are put back in page order, and the output does not depend on the number of threads. Parsed fonts are shared between pages and dropped every few pages, or at once after a page crashes.
**Cost:** more memory at once. The limit of four keeps imports inside 1 GiB.
**Revisit** if a book reaches the memory limit.
