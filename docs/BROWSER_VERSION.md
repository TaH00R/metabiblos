# Browser version

A website that turns a book into HTML, where the book never leaves the visitor's computer. We host static files only: no accounts, uploads, database or server-side conversion. **Live at <https://tah00r.github.io/metabiblos/>** since 2026-12-31. Editing and theme design are still only in the local Studio.

## What works
Open a PDF, EPUB, Markdown or text file; see progress and cancel; read the result; choose a theme; download a single page or a ZIP site. Nothing is saved.

| Part | Where |
|---|---|
| Converter: parsers, model and renderer as WebAssembly | `apps/web/src/lib.rs` |
| Page, Web Worker and the sandboxed frame for the book | `apps/web/site` |
| Build into `apps/web/dist`, with the license texts of everything included | `make web` (`apps/web/build.py`) |
| Tests in Chromium and Firefox | `apps/studio/e2e/web.spec.ts` |

## Measured
On the development machine, 2026-12-31. The converter is an 8.2 MB file, 3.1 MB with gzip or 2.3 MB with Brotli, and is loaded when a book is opened.

| Book | Pages | Chromium | Firefox | Local version |
|---|---|---|---|---|
| Machine learning textbook | 279 | 6.3 s | 6.0 s | 1.7 s |
| Algorithms textbook | 1,313 | 7.4 s | 8.0 s | 4.8 s |

Brave took as long as Chromium. In Node, the whole process stayed under 470 MB for four textbooks. Phones were not measured.

The four textbooks give the same document as on the command line, apart from IDs, dates and the bytes of pictures, which differ slightly. All 1,136 files of the pdf.js collection end the same way as in the local version: 708 read, the others refused with the same codes, no crashes.

## Safety
- The page's policy allows only its own files. A test fails if converting, reading or downloading requests anything else.
- The book is shown in a sandboxed frame (`reader.html`) with an origin of its own. It asks for pictures by message.
- A panic in the converter ends the Web Worker's work with an error message instead of skipping one page, because WebAssembly builds do not unwind.
- The host sees that a visitor opened the page, as with any website.
- Never put `metabiblos serve` online. It has no accounts and is built for one person.

## Publishing
Any static host will do, also in a subfolder. Ours is on GitHub Pages. To update it, run the workflow "Publish website" by hand; pushing to `main` does not change the site.

## Next
- Try it on phones and in Safari.
- Editing and theme design, through a second implementation of `apps/studio/src/api.ts`.
