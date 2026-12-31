# MVP — first usable vertical slice

## Scope
One local user, browser Studio backed by a local Rust server, CLI sharing the engine. Import EPUB, Markdown/TXT and text-based PDF (basic extraction with visible limitations); edit title/chapter headings/paragraph blocks; select themes, configure font/size/width/colors; preview responsive reader; search chapters; export standalone HTML and offline static ZIP. Save and reopen project. No login, OCR, cloud sync, AI, collaboration, plugin marketplace or arbitrary JS in MVP.

## User flow and acceptance
1. Start Studio locally; create project by choosing a supported file. Show file size and conversion progress, cancel, retry and meaningful errors.
2. Inspect reconstruction: chapter outline, original/source anchors where available, warnings for uncertain layout or missing content. A scan-only PDF yields explicit OCR-needed state, not empty success.
3. Edit structured content and metadata. Undo/redo in session; durable save and reload preserves changes.
4. Theme editor offers six original themes (Paper, Midnight, Academic, Terminal, Sepia, Minimal) with editable readable colors, type settings and navigation.
5. Reader responsive at 360, 768 and 1440 px, keyboard TOC/search, reduced motion, visible focus, reflow at zoom. No horizontal scroll except bounded code/table containers.
6. Export a project revision to single HTML or ZIP. Open with networking disabled; text, images, TOC, search and theme render. Test file:// directly and under a static HTTP server.
7. Import same fixture through CLI; resulting semantic structure matches server conversion after ignoring opaque IDs/timestamps.
8. Reopen saved book after server restart. Delete removes project and orphaned assets according to retention policy.

## First vertical slice (must finish before expanding)
Markdown → MDM → validation → local persist → HTML renderer → CLI → local Studio import/preview/export. Then EPUB with assets and PDF text extraction with diagnostics. Do not delay the end-to-end workflow while pursuing broad format coverage.

## Proposed CLI (contract, not implemented)
```bash
metabiblos import sample.md --project ./sample.mbb
metabiblos validate ./sample.mbb
metabiblos inspect ./sample.mbb --json
metabiblos export ./sample.mbb --format html --theme paper --out ./book.html
metabiblos export ./sample.mbb --format site --out ./book.zip
metabiblos convert sample.epub --format site --theme midnight --out ./book.zip
metabiblos serve --bind 127.0.0.1:8080
```
Exit 0 success (warnings printed), 2 bad arguments, 3 invalid/unsupported input, 4 processing failure, 5 export failure. JSON output stable where requested; diagnostics to stderr.

## Acceptance fixtures
Author synthetic Markdown with Unicode, headings, lists, code, links and images; package equivalent EPUB with two spine entries and a footnote; generate text PDF with missing text/layout caveat; scan-only fixture; malformed ZIP, traversal, script and oversized assets. Add only self-authored, explicitly licensed or verified public-domain test data with attribution. Make each fixture small enough for CI.
