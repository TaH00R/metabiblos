# Changelog

Follows Keep a Changelog-style sections; dates are used only for releases.

## Unreleased

### Added
- MIT license.
- Document model (MDM 0.1) with JSON Schema and validation.
- Import from Markdown, plain text, EPUB and text-based PDF, with source positions and warnings, in a resource-limited worker process.
- Export to a single HTML file or a ZIP site with contents, search, text settings and six themes.
- Command line: `import`, `validate`, `inspect`, `export`, `convert`, `themes`, `serve`.
- Local server and browser Studio: block editor, undo and redo, theme editor with live preview, download.
- Project folders for the command line.
- Benchmarks that write their results to `docs/BENCHMARKS.md`, on Linux, macOS and Windows.
- Product scope, architecture, security and testing documents.

- Pictures, diagrams, display formulas, ruled tables, footnotes, numbered lists, bold, italic, superscript and subscript from PDF, with links for "Figure 3.1", "equation (4.2)" and similar.
- Read tab in the Studio. It remembers the place, text size and reading mode of each book in that browser.
- Parts above chapters. Chapters can be split at any block and joined to the one before; the chapter list shows sections.
- Four more themes (Textbook, Slate, Rose, Contrast), two more fonts, and design options for alignment, hyphenation, large first letters, heading size, letter spacing, pictures, links, title page, contents and reading one chapter at a time.

- Website version: the Studio as static files. It converts, shows, edits and styles books in the browser without uploading them. Live at <https://metabiblos.tahoor.dev/>.

### Changed
- The Studio is a converter without a library. Books stay open until it stops, and then nothing is kept. Download what you want to keep.
- PDF import is about twice as fast: text is read on up to four threads, and parsed fonts and glyphs are reused between pages.
- `convert` no longer writes a temporary project to disk.
- The converter hands over all pictures in one file instead of one file each, which was slow on Windows.
- Document model: an equation may carry a picture (`assetId`) with a text version (`alt`), and a chapter may begin a part (`part`). Older documents stay valid.
- Import may use up to 1 GiB of memory (was 512 MiB), because pages are now drawn to cut out pictures.
- Pages without text inside a book that has text are kept as pictures instead of a placeholder.
- PDF import uses a new engine. It opens damaged files, reads columns one at a time, takes chapters from bookmarks, and recognises code, bold headings and page headers. Rotated, vertical and right-to-left text is handled.
- The theme preview and exported single-page books no longer freeze on long books: chapters off screen are not laid out until needed.
- `make dev` runs the optimised build; imports of large books are about ten times faster.

### Removed
- The library: the list of saved books, its database, revision history, and the `--data-dir` option. Folders made by earlier versions are left alone; `metabiblos export <data folder>/projects/<id>` still reads them.

### Fixed
- Cancel was ignored on the website while the converter was still being downloaded.
- The text version of PDF formulas, for search and screen readers, keeps matrices, fractions, roots, limits and scripts in order. It was scrambled.
- Formulas in the Edit tab no longer stand in white boxes on a dark screen.
- Pictures show in the Read and Design tabs in Brave, which blocked them.
- PDF: the first or last line of a page is no longer dropped when a number inside it matches the page number. Page numbers in Roman numerals are recognised.
- PDF: tables of contents become nested lists whose rows lead to their chapters and sections, also when set in two columns. They came out as run-together text or code.
- PDF: formulas with words in them, such as definitions by cases, and sums on a line of their own are kept whole.
- PDF: an ISBN in brackets before the title is left out of it.
- The start screen lists the books that are open, so "New book" no longer loses the way back.
- On Linux and macOS, stopping the Studio with a stop signal or by closing its terminal deletes open books, as Ctrl+C already did.
- Books exported as a single file from a Windows checkout had no styles and no working controls.
- A PDF with too many pictures to draw in time failed. It now imports without some of them, as intended.
- The theme preview no longer resizes itself endlessly when its pane is narrower than the chosen page size.
- Theme changes update the open preview in place instead of reloading it, so it keeps its place and does not flash.

### Known limitations
See [docs/STATUS.md](docs/STATUS.md).
