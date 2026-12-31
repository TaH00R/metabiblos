# Browser version (planned)

**Nothing on this page is built yet.** It is the next milestone, agreed with the owner on 2026-12-31.

## Goal
A public website that turns a book into HTML, where the book never leaves the visitor's computer. Import, reading, editing, design and export all run in the browser. We host static files only: no accounts, uploads, database or server-side conversion.

The converter is the product. The library, meaning saved books, is an add-on: open a book, get good HTML, download it must work even if nothing can be saved.

The local version (`metabiblos serve` and the command line) stays. Both use the same Rust crates.

## What moves

| Part | Today | In the browser |
|---|---|---|
| Parsers, model, renderer | Rust crates, called by the worker and server | Same crates compiled to WebAssembly, run in a Web Worker |
| Sandbox (`crates/core`) | Subprocess with memory and time limits | Web Worker that the page can terminate; not this crate |
| Storage (`crates/storage`) | Project folders and an SQLite index | Browser storage (IndexedDB or OPFS); not this crate |
| API (`apps/server`) | HTTP, called from `apps/studio/src/api.ts` | A second implementation behind the same functions as `api.ts` |
| Preview and Read | Page at `/api/v1/previews/…`, pictures at `/preview-files/…` | Undecided. A sandboxed frame has its own origin, so blob URLs made by the Studio may not load in it |

## Known obstacles
- **Crash handling.** `pdf.rs`, `pdf_text.rs`, `pdf_symbols.rs` and `pdf_image.rs` use `catch_unwind` so that one bad page does not lose the book. WebAssembly builds normally abort on a panic. One option: restart the worker and skip the page that failed.
- **Clocks.** `pdf_text.rs` and `pdf_image.rs` use `Instant::now()`, which panics on `wasm32-unknown-unknown`.
- **Threads.** `pdf_image.rs` cuts out pictures on up to four threads. Start with one; WebAssembly threads need special headers from the host.
- **Size.** The PDF engine carries fonts and character maps of about 5.5 MB. Load it only when someone opens a PDF.
- **Memory.** An import may use up to 1 GiB today. Phones will allow much less.
- **Lost books.** Browsers can clear site data. Offer a project download and upload, ask for persistent storage, and say plainly that books live only in this browser.

## Safety rules that still apply
- Books stay untrusted. The preview stays in a sandboxed frame with its content security policy, and no imported markup enters the Studio page.
- No upload, telemetry or remote content. A browser test should fail if a conversion makes any network request.
- Encrypted files are still refused.
- Never put today's server online. It has no accounts and is built for one person.

## Order of work
1. **Prototype, before anything else.** Compile the parsers and renderer to WebAssembly and convert one PDF to HTML in a plain page. Measure import time, peak memory and download size on `fixtures/academic.pdf` and on real textbooks, in Chromium and Firefox.
2. **Decide with those numbers.** For comparison, the local version reads 279 pages in 2.1 s and a 1,313-page math book in 8.5 s, using several threads. Record the decision in [the ADRs](adr/README.md).
3. **Open, convert, read, download.** The smallest version worth publishing. No saving.
4. **Design and editing**, through the second implementation of `api.ts`.
5. **Saved books**, with project download and upload.
6. **Publish** as static files. Owner decides where. Include third-party license texts first.

Done means: the existing fixtures give the same document in the browser as on the command line, ignoring IDs, and the Studio browser tests pass against both versions.
