# Where we stand

Updated 2026-12-31. Unreleased, version 0.1.0. Start here to see what works, what is being built and what is open. Measured results and known gaps are in [docs/STATUS.md](docs/STATUS.md).

## Done

| Area | State |
|---|---|
| Import | Markdown, plain text, EPUB and PDF with text, in a sandboxed process |
| PDF | Damaged files, columns, code, bookmarks as chapters, right-to-left and vertical text |
| Studio | Library, block editor with undo and autosave, theme editor with live preview |
| Export | Single HTML file, or ZIP site with search and contents; both work offline |
| Command line | import, validate, inspect, export, convert, themes, serve |
| Tests | Rust, Studio and browser tests, plus a collection of 1,136 difficult PDFs |

## In progress: academic books

- [ ] Figures: photos and drawn diagrams, with captions
- [ ] Display equations, kept exactly as printed
- [ ] Bold, italic, superscript and subscript from PDF
- [ ] Tables, pseudocode and footnotes from PDF
- [ ] Links for "Figure 3.1", "Equation 4-3" and similar
- [ ] Read tab in the Studio, without exporting
- [ ] Parts, chapters and sections; split and merge chapters
- [ ] More design options

## Open, roughly in order

- [ ] **License.** Not chosen, so nobody has permission to reuse the code yet. The owner decides.
- [ ] Text recognition (OCR) for scanned books
- [ ] HTML and DOCX import
- [ ] Typeset math from Markdown and EPUB; it is shown as TeX source now
- [ ] Safari, Windows, macOS and screen reader testing
- [ ] Browse and restore old revisions
- [ ] OpenAPI file, fuzzing, disk-full tests
- [ ] Hosting for more than one person. The server has no accounts and must not be put online; see [the roadmap](docs/ROADMAP.md)

## How to work on it

1. Read [AGENTS.md](AGENTS.md) and [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).
2. Branch from `main`. Run `make check`, `make test` and `make e2e` before opening a pull request.
3. For PDF changes also run `make broken-pdfs`, and `python3 benchmarks/corpus.py <folder>` on books of your own.
4. Never commit books you do not have the right to share. Fixtures are self-made or come with a stated source.
5. Update the lists above in the same change, and record decisions in [docs/adr](docs/adr/README.md).
