# Changelog

Follows Keep a Changelog-style sections; dates are used only for releases.

## Unreleased

### Added
- Document model (MDM 0.1) with JSON Schema and validation.
- Import from Markdown, plain text, EPUB and text-based PDF, with source positions and warnings, in a resource-limited worker process.
- Export to a single HTML file or a ZIP site with contents, search, text settings and six themes.
- Command line: `import`, `validate`, `inspect`, `export`, `convert`, `themes`, `serve`.
- Local server and browser Studio: library, block editor, undo and redo, autosave, theme editor with live preview, export.
- Projects with revisions, conflict detection and crash-safe saves.
- Product scope, architecture, security and testing documents.

### Changed
- PDF import uses a new engine. It opens damaged files, reads columns one at a time, takes chapters from bookmarks, and recognises code, bold headings and page headers. Rotated, vertical and right-to-left text is handled.
- The theme preview and exported single-page books no longer freeze on long books: chapters off screen are not laid out until needed.
- `make dev` runs the optimised build; imports of large books are about ten times faster.

### Fixed
- The theme preview no longer resizes itself endlessly when its pane is narrower than the chosen page size.
- Theme changes update the open preview in place instead of reloading it, so it keeps its place and does not flash.

### Known limitations
See [docs/STATUS.md](docs/STATUS.md).
