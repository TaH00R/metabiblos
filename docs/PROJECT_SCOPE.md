# Product scope

## Mission
Give a reader, educator, author or publisher control over how an authorized book becomes a website. The ideal workflow: import → inspect reconstruction → correct → customize → enrich → preview → export/publish → read and annotate. The platform must support faithfully imported material as well as explicitly authored enhancements.

## Personas
- Reader: private offline library and custom typography, highlights, progress.
- Student: searchable textbook with equations, definitions, notes and exercises.
- Educator: authorized interactive editions, accessibility and class sharing.
- Publisher/author: source-preserving revisions, themes, preview, export.
- Developer: deterministic CLI, SDK, integrations and custom converters.

## Functional catalog
IDs are stable backlog epics; milestone detail is in ROADMAP.md.

| Epic | Capabilities | Priority |
|---|---|---|
| IN | PDF (text first), EPUB, Markdown/TXT, HTML, DOCX, ODT, RTF, LaTeX, Jupyter, Typst, FB2, DRM-free MOBI/AZW3, comics, XML/JSON and scans; batch, merge/split, URL/repository imports restricted by policy | P0 baseline; P1/P2 others |
| RE | Reading-order layout extraction, paragraphs, headings, lists, footnotes, captions, figures, tables, bibliography, equations, code, glossary, page references, manual corrections, page fidelity fallback | P0 basic; P1 advanced |
| CV | OCR, orientation/dewarp, scan cleanup, multilingual recognition, equation/handwriting experiments, confidence review | P1 |
| ST | Project management, visual block editor, source inspection, theme editor, reusable components, responsive preview, undo/redo, autosave, history, custom CSS | P0 basic; P1 advanced |
| RD | Continuous, paginated, documentation, academic, comic, immersive, bilingual, e-ink and custom modes; TOC, keyboard navigation, text search, typography, notes, bookmarks and progress | P0 basic; P1 variants |
| EX | Portable single HTML, offline static ZIP, EPUB/PDF/Markdown/JSON/LaTeX/DOCX, PWA, custom hosting integrations, versioned editions, metadata/SEO | P0 HTML/ZIP; P1/P2 rest |
| LIB | Local libraries, covers, tags, authors, series, duplicate detection, Calibre import, smart collections, sync and reader stats | P1 |
| AN | Highlights, inline/margin notes, Markdown notes, drawings, annotations across editions, export, Obsidian/Anki integrations | P1 |
| SR | Full-text BM25, phrase/prefix/fuzzy, multilingual tokenization, filters, highlighted snippets, offline index; later vectors and hybrid search | P0 simple; P1 advanced |
| INT | Math, charts, timelines, diagrams, maps, quizzes, flashcards, executable code, physics, 3D models, author-controlled components | P1/P2 |
| AI | Optional grounded QA, explanations, summaries, glossary, translation, TTS, quizzes, OCR suggestions, concept extraction, provider configuration/local inference | P2 |
| KG | Cross-book links, topic/prerequisite graph, citations, backlinks, graph navigation with evidence | P2 |
| VC | Revision snapshots, semantic diff, edition comparison, branching and merging, Git integration | P1/P2 |
| CO | Workspaces, comments, roles, review workflows, real-time collaboration, reading groups, classrooms | P2 |
| PL | Themes, converter/exporter SDK, sandboxed plugins, capability manifest, registry and trust controls | P1/P2 |
| AC | WCAG 2.2 AA target, keyboard/screen reader, RTL, zoom, reduced motion, high contrast, dyslexia-friendly settings, accessible math and image description review | P0 baseline; ongoing |
| OPS | Safe uploads, resource quotas, jobs, logs, metrics, backups, tenant separation, retention/delete, reproducible build and deployment | P0 local; P1 hosted |

## Product rules
- Import only provided or authorized inputs; don't fetch protected books or bypass encryption. Reject DRM-protected sources with a helpful diagnostic.
- No public publishing by default; require explicit rights confirmation, visibility choice, and review.
- Show per-element source provenance and conversion warnings. Never silently invent missing text, formulas, chart values or figures.
- Preserve edition/source metadata. Imported text is not overwritten by ML proposals; translated/simplified versions are separate editions or overlays.
- Exported sites must be independent of METABIBLOS servers; network dependencies are explicit and opt-in.
- No arbitrary uploaded JS in the Studio or default export. Trusted author custom scripts are explicit opt-in and sandboxed wherever feasible.
- Reading settings affect presentation; must not alter the canonical content.
- Each format gets explicit support level: experimental/partial/supported. No promise of perfect conversion for every document.

## Business / distribution
Start as self-hostable open-source software with public documentation and a local CLI. Hosted multi-user conversion is a separate deployment profile; monetization and license selection require owner decision. A public book catalog is outside the initial scope.
