# Where we stand

Updated 2026-12-31. Unreleased, version 0.1.0. Start here to see what works, what is being built and what is open. Measured results and known gaps are in [docs/STATUS.md](docs/STATUS.md).

## Done

| Area | State |
|---|---|
| Import | Markdown, plain text, EPUB and PDF with text, in a sandboxed process |
| PDF | Damaged files, columns, code, bookmarks as parts and chapters, right-to-left and vertical text |
| Academic books | Figures, display formulas, tables, footnotes, lists, text styles, and links to figures and equations |
| Studio | Convert a file, Read tab, block editor with undo, splitting and joining chapters, ten editable themes with live preview, download. Nothing is kept after it stops |
| Export | Single HTML file, or ZIP site with search and contents; both work offline |
| Website | Static files: convert, read, choose a theme and download in the browser. Live at <https://tah00r.github.io/metabiblos/> |
| Command line | import, validate, inspect, export, convert, themes, serve |
| Tests | Rust, Studio and browser tests, plus a collection of 1,136 difficult PDFs |

## Next: finish the browser version

A website where everything happens in the visitor's browser and books are never uploaded. A simple first version is live at <https://tah00r.github.io/metabiblos/>. The full Studio runs in the browser too, tested in Chromium, Firefox and Brave, and is published next. Details and numbers: [docs/BROWSER_VERSION.md](docs/BROWSER_VERSION.md).

- [x] Prototype, measured, and a decision to go on
- [x] Open, convert, read and download, without saving
- [x] Publish as static files (updated by running the workflow "Publish website")
- [ ] Try it on phones and in Safari
- [x] The full Studio in the browser: editing, chapters, themes (built, not published yet)
- [ ] Publish it on Cloudflare Pages and turn the GitHub page off

## Open, roughly in order

- [ ] Rest of academic PDF: formulas inside sentences, lettered lists, harder tables ([known gaps](docs/STATUS.md))
- [ ] Text recognition (OCR) for scanned books
- [ ] HTML and DOCX import
- [ ] Typeset math from Markdown and EPUB; it is shown as TeX source now
- [ ] Safari, macOS, Studio on Windows, and screen reader testing
- [ ] Third-party license texts for ready-built downloads of the local version (the website has them)
- [ ] OpenAPI file, fuzzing, disk-full tests

## How to work on it

1. Set up as described in [README.md](README.md). Do not put the current server online; it has no accounts.
2. Read [AGENTS.md](AGENTS.md) and [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).
3. Branch from `main`. Run `make check`, `make test` and `make e2e` before opening a pull request.
4. For PDF changes also run `make broken-pdfs`, and `python3 benchmarks/corpus.py <folder>` on books of your own.
5. Never commit books you do not have the right to share. Fixtures are self-made or come with a stated source.
6. Update the lists above in the same change, and record decisions in [docs/adr](docs/adr/README.md).
