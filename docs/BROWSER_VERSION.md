# Browser version

A website that turns a book into HTML, where the book never leaves the visitor's computer. We host static files only: no accounts, uploads, database or server-side conversion. It is the same Studio as in the local version: reading, editing, chapters, theme design and download.

**State:** an earlier, simpler page is live at <https://tah00r.github.io/metabiblos/> since 2026-12-31. The full Studio is built and tested but not published. The owner chose Cloudflare Pages for it; the GitHub page goes away then.

## How it works
The screens in `apps/studio/src` talk to one interface, `Api` in `backend.ts`. The build picks who answers:

| | Local version | Website |
|---|---|---|
| Behind `Api` | `server.ts`, asks `metabiblos serve` | `browser.ts`, does the work in the tab |
| Converter | a separate process | WebAssembly (`apps/web/src/lib.rs`) in a Web Worker (`worker.ts`, `engine.ts`) |
| Open books | up to 20, until the server stops | up to 5, until the tab is closed or reloaded; it asks first if there are changes that were not downloaded |
| Largest file | 50 MB | 200 MB |
| Book page for Read and Design | `/api/v1/previews/…` | `reader/`, an empty sandboxed page that is handed the HTML by message |

Each conversion has a worker of its own, which is ended afterwards or by Cancel, so its memory is given back. A second worker checks edits and makes pages and downloads. It starts anew after a crash; the books are in the page and survive.

`make web` builds everything into `apps/web/dist`, with the license texts of what is included. `apps/studio/e2e/studio.spec.ts` runs against both versions, `web.spec.ts` covers what only the website does.

## Measured
On the development machine, 2026-12-31. The converter is an 8.4 MB file, about 3 MB compressed, and is loaded with the first book. Times are from choosing the file to the open editor.

| Book | Pages | Chromium | Firefox | Local version |
|---|---|---|---|---|
| Algorithms textbook | 1,313 | 7.8 s | 8.4 s | 4.8 s |

Saving an edit in that book takes 0.4 s, opening it for reading 0.5 to 0.8 s, and preparing the download 0.9 s. The machine learning textbook (279 pages) converts in about 6 s. Brave took as long as Chromium. In Node, the whole process stayed under 470 MB for four textbooks. Phones were not measured.

The four textbooks give the same document as on the command line, apart from IDs, dates and the bytes of pictures, which differ slightly. All 1,136 files of the pdf.js collection end the same way as in the local version: 708 read, the others refused with the same codes, no crashes.

## Safety
- The page's policy allows only its own files. A test fails if converting, reading or downloading requests anything else.
- The book is shown in a sandboxed frame (`reader/`) with an origin of its own. It asks for pictures by message.
- A panic in the converter ends the Web Worker's work with an error message instead of skipping one page, because WebAssembly builds do not unwind.
- The host sees that a visitor opened the page, as with any website.
- Never put `metabiblos serve` online. It has no accounts and is built for one person.

## Publishing
Any static host will do, also in a subfolder. `apps/web/site/_headers` holds extra headers for Cloudflare Pages; the site is safe without them, because the pages carry their own policies.

- **Cloudflare Pages:** build with `make web`, then upload `apps/web/dist`. Files may be up to 25 MB there.
- **GitHub Pages:** run the workflow "Publish website" by hand. Pushing to `main` does not change the site.

## Next
- Publish on Cloudflare Pages, then turn the GitHub page off.
- Try it on phones and in Safari.
- A project file to download and open again, so that work can go on later.
