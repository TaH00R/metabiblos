# METABIBLOS

**Any book. Your design. The web.**

METABIBLOS turns books you have the right to use into structured, editable, responsive websites. It runs on your own computer, needs no account, and the sites it exports work without a connection. Open a book, check it, change its look, download it. Nothing is kept after you stop the program.

![The Design screen, with theme controls beside a live preview](docs/images/studio-design.png)

![The Read screen, showing a textbook page with a diagram](docs/images/studio-read.png)

> **Status:** early and unreleased. Tested on Linux; on Windows 11 the Rust tests pass and the Studio has not been tested. See [where we stand and what is left](WORKFLOW.md). The [browser version](https://tah00r.github.io/metabiblos/) needs no installation and uploads nothing ([details](docs/BROWSER_VERSION.md)).

## Run it

Needs Rust, Node 24 or newer, and `make`.

```bash
cd apps/studio && npm ci && cd ../..
make dev
```

Open the private link it prints. Convert a book, read it right there, edit it, pick a theme, and download it. Books stay open until you stop the program, so download what you want to keep.

On Windows, which has no `make`, run the commands in [DEVELOPMENT](docs/DEVELOPMENT.md#without-make).

## Use the command line

```bash
cargo build --release    # target/release/metabiblos

metabiblos convert book.epub --format site --theme midnight --out book.zip
metabiblos import book.md --project book.mbb
metabiblos inspect book.mbb
metabiblos export book.mbb --format html --theme paper --out book.html
metabiblos serve
```

Exit codes: 0 success, 2 bad arguments, 3 unusable input, 4 processing failure, 5 export failure. Diagnostics go to stderr.

## Formats

| Input | Level | What to expect |
|---|---|---|
| Markdown | Supported | CommonMark plus tables, footnotes, strikethrough and math. Only the CLI can read images stored beside the file. |
| EPUB 2 and 3 | Supported | Text, structure, footnotes, links, tables and PNG, JPEG, GIF or WebP images. The book's own styles, fonts, SVG and media are left out. |
| Plain text | Partial | Paragraphs, and "Chapter N" style headings. |
| PDF with text | Experimental | Built with textbooks in mind. Parts and chapters come from bookmarks when present; headings, paragraphs, lists, footnotes, code and columns are inferred from layout. Photos, diagrams and display formulas are cut from the page exactly as printed. Tables are rebuilt as text, or kept as a picture when that is unsafe. Mentions such as "Figure 3.1" become links. Check the result: layout is guesswork, and some formulas inside sentences come out wrong. |
| Scanned PDF | Not supported | Refused with an explanation. OCR is planned. Single scanned pages in a book with text are kept as pictures. |
| Encrypted or DRM-protected files | Refused | Protection is never removed. |

Anything left out is listed as a warning, on the command line and beside the text in the Studio. Formulas from Markdown and EPUB are kept as TeX source and shown that way; they are not typeset yet.

**Output:** a single HTML file, or a ZIP with one page per chapter. Both include contents, search, text settings and ten themes: Paper, Midnight, Academic, Terminal, Sepia, Minimal, Textbook, Slate, Rose and Contrast. Colors, fonts, spacing, alignment, headings, pictures, title page and navigation can be changed, and long books can be read one chapter at a time.

**Speed:** see [BENCHMARKS](docs/BENCHMARKS.md), measured by `make bench`.

## Privacy and safety

- Nothing is sent anywhere: no telemetry and no remote images.
- Files are parsed in a separate process with time and memory limits. Scripts in books are removed.
- The Studio keeps open books in a private temporary folder and deletes it when it stops. After a crash, the next start deletes it.
- The Studio listens only on your computer and needs the key in the launch link.

Details: [SECURITY_PRIVACY](docs/SECURITY_PRIVACY.md).

## Develop

Start with [DEVELOPMENT](docs/DEVELOPMENT.md) and [AGENTS](AGENTS.md). Background: [ARCHITECTURE](docs/ARCHITECTURE.md), [DOCUMENT_MODEL](docs/DOCUMENT_MODEL.md), [API](docs/API.md), [decisions](docs/adr), [ROADMAP](docs/ROADMAP.md).

## License

[MIT](LICENSE). Two sets of test files have their own terms: our own fixtures are public domain ([CC0-1.0](fixtures/README.md)), and `fixtures/broken-pdfs` comes from pdf.js under [Apache-2.0](fixtures/broken-pdfs/README.md). Your books and exports remain yours.
