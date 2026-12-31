# Metabiblos Document Model (MDM) v0.1

Implemented in `crates/document-model`. The JSON Schema is [schemas/mdm.schema.json](../schemas/mdm.schema.json), generated from the Rust types and checked by a test. Validation rules that a schema cannot express live in `validate.rs`.

Decisions made during implementation:
- Inline kinds `strikethrough`, `superscript` and `subscript` were added, because dropping them changes meaning (m² is not m2).
- Internal links are `#<chapter or block ID>`. External links are limited to http, https, mailto and tel.
- Every block has an `origin`: `imported`, `edited` or `authored`.
- `pageFallback` records a page number and reason only. It does not hold a page image yet.
- An equation may have an `assetId`: a picture of it as printed, used when a PDF gives no reliable source. It then needs `alt`, a text version for screen readers and search, and `latex` may be empty.
- A chapter may have `part`, the title of the part of the book that begins with it. Parts are not nested. Splitting a chapter at a heading turns the heading into the chapter and keeps its ID, and joining turns the title back into a heading with that ID, so links survive both.
- Nesting is limited to 22 block levels and 10 inline levels, which keeps every document inside the JSON parser's recursion limit.
- Splitting a paragraph keeps the ID on the first half and gives the second half a new ID with the same provenance. There is no separate remap record yet.
- Annotations, overlays and schema migrations below are still planned.

## Structure
Book contains metadata, source registry, ordered chapters, asset registry, diagnostics, schemaVersion. Chapter contains ID, title, ordered blocks, optional source anchor and nested sections. Blocks are discriminated unions: paragraph, heading, quote, list, code, equation, figure, table, footnote, thematicBreak, section and pageFallback. Inline spans: text, emphasis, strong, code, link, math, footnoteRef, lineBreak. IDs are immutable within a project, opaque UUIDs; import creates an ID mapping, edits preserve IDs, split/merge create explicit remap metadata. Deterministic export uses stable IDs and canonical ordering; byte-identical reimports are not required to receive identical IDs.

```json
{
  "schemaVersion": "0.1.0",
  "id": "d1",
  "metadata": {"title": "Example", "language": "en", "authors": []},
  "sources": [{"id":"s1","kind":"pdf","sha256":"<source hash>","filename":"example.pdf"}],
  "chapters": [{
    "id":"c1","title":"Introduction","blocks":[
      {"id":"b1","type":"paragraph","inlines":[{"type":"text","value":"A sample paragraph."}],"provenance":[{"sourceId":"s1","page":1,"bbox":[0.1,0.1,0.9,0.2],"method":"native","confidence":1.0}]},
      {"id":"b2","type":"equation","latex":"E=mc^2","display":true,"provenance":[]}
    ]
  }],
  "assets": [],
  "diagnostics": []
}
```

Illustrative IDs and hash above are placeholders, not valid production UUID/hash values.

## Source anchors
PDF page is 1-based, bounding box normalized [left,top,right,bottom] in displayed page coordinates after orientation, origin top left. EPUB anchors use package-relative canonical path and safe DOM anchor/range; text anchors use UTF-8 byte offsets with valid code-point boundaries. Multiple provenance entries support paragraphs crossing pages. Imported, manually edited and generated content have distinct origin metadata; preserve original text snapshot or source reference. Confidence optional 0–1 and method-specific, not a guarantee. Absent means unknown. Diagnostics contain code, severity, message, block/source ID and actionable suggestion.

## Validation invariants
- Unique IDs across chapter/block/asset namespace; no dangling references.
- All asset paths relative to controlled storage, canonical hash, validated MIME; no traversal.
- No raw executable markup in canonical nodes.
- Headings 1–6; lists ordered/unordered; tables rectangular or span-aware with explicit coordinates; equation source preserved; figures have alt text field (empty only when decorative).
- Unknown kinds rejected for editing or preserved through an explicitly supported opaque extension envelope; never silently drop them.
- Ordered arrays preserve reading order; canonical renderer handles invalid URLs and escaped text safely.
- Model depth/size bounded. Schema migrations explicit and fixtures preserved; older readers fail clearly on unsupported major versions.

## Revisions and annotations
Revision stores parent revision ID, document hash, author, timestamp, reason and snapshot/patch. Annotations are separate records referencing block ID plus text quote, prefix/suffix, UTF-8 offsets and revision ID. On edits re-anchor only with unambiguous evidence; otherwise mark orphaned for manual review. Theme and reading preferences separate from document. Generated enhancements are typed overlays with model/provider, source IDs, timestamp and review status; not automatic replacements.
