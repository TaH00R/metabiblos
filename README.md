# METABIBLOS

**Any book. Your design. The web.**

METABIBLOS turns books you have the right to use into structured, editable, responsive websites. It runs on your own computer, needs no account, and the sites it exports work without a connection.

![The Design screen, with theme controls beside a live preview](docs/images/studio-design.png)

> **Status:** early, unreleased (0.2 milestone). Tested on Linux only. See [what was checked and what is missing](docs/STATUS.md).

## Run it

Needs Rust, Node 24 or newer, and `make`.

```bash
cd apps/studio && npm ci && cd ../..
make dev
```

Open the private link it prints. Import a book, edit it, pick a theme, and export.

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
| PDF with text | Experimental | Chapters come from bookmarks when present. Headings, paragraphs, lists, code and columns are inferred from layout. Damaged files are repaired where possible. No images; tables become plain rows; formulas often lose symbols. |
| Scanned PDF | Not supported | Refused with an explanation. OCR is planned. |
| Encrypted or DRM-protected files | Refused | Protection is never removed. |

Anything left out is listed as a warning, on the command line and beside the text in the Studio. Formulas are kept as TeX source and shown that way; they are not typeset yet.

**Output:** a single HTML file, or a ZIP with one page per chapter. Both include contents, search, text settings and six themes: Paper, Midnight, Academic, Terminal, Sepia and Minimal.

## Privacy and safety

- Nothing is sent anywhere: no telemetry and no remote images.
- Files are parsed in a separate process with time and memory limits. Scripts in books are removed.
- The Studio listens only on your computer and needs the key in the launch link.

Details: [SECURITY_PRIVACY](docs/SECURITY_PRIVACY.md).

## Develop

Start with [DEVELOPMENT](docs/DEVELOPMENT.md) and [AGENTS](AGENTS.md). Background: [ARCHITECTURE](docs/ARCHITECTURE.md), [DOCUMENT_MODEL](docs/DOCUMENT_MODEL.md), [API](docs/API.md), [decisions](docs/adr), [ROADMAP](docs/ROADMAP.md).

## License

Not decided yet; AGPL-3.0-or-later is proposed for the application. Until a license file is added, no permission to reuse the code is granted. Your books and exports remain yours.
