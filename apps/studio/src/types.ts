// Mirrors schemas/mdm.schema.json. logic.test.ts checks this file against documents produced by
// the Rust converters.

export type Inline =
  | { type: "text"; value: string }
  | { type: "code"; value: string }
  | { type: "math"; latex: string }
  | { type: "lineBreak" }
  | { type: "footnoteRef"; target: string }
  | { type: "link"; href: string; children: Inline[] }
  | { type: "emphasis" | "strong" | "strikethrough" | "superscript" | "subscript"; children: Inline[] };

export interface Provenance {
  sourceId: string;
  page?: number;
  bbox?: [number, number, number, number];
  path?: string;
  anchor?: string;
  byteRange?: [number, number];
  method: string;
  confidence?: number;
}

export interface Cell {
  header: boolean;
  colSpan: number;
  rowSpan: number;
  inlines: Inline[];
}

export interface ListItem {
  blocks: Block[];
}

export type BlockContent =
  | { type: "paragraph"; inlines: Inline[] }
  | { type: "heading"; level: number; inlines: Inline[] }
  | { type: "quote"; blocks: Block[] }
  | { type: "list"; ordered: boolean; start: number; items: ListItem[] }
  | { type: "code"; language: string; text: string }
  | { type: "equation"; latex: string; display: boolean; assetId?: string; alt?: string }
  | { type: "figure"; assetId: string; alt: string; decorative: boolean; caption: Inline[] }
  | { type: "table"; caption: Inline[]; rows: Cell[][] }
  | { type: "footnote"; label: string; blocks: Block[] }
  | { type: "thematicBreak" }
  | { type: "section"; title: string; blocks: Block[] }
  | { type: "pageFallback"; page: number; reason: string };

export type Block = BlockContent & {
  id: string;
  origin: "imported" | "edited" | "authored";
  provenance: Provenance[];
};

export interface Chapter {
  id: string;
  title: string;
  /** Title of the part of the book that begins with this chapter. */
  part?: string;
  blocks: Block[];
  provenance: Provenance[];
}

export interface Diagnostic {
  code: string;
  severity: "info" | "warning" | "error";
  message: string;
  suggestion?: string;
  sourceId?: string;
  blockId?: string;
}

export interface Book {
  schemaVersion: string;
  id: string;
  metadata: {
    title: string;
    language: string;
    authors: string[];
    publisher?: string;
    rights?: string;
    description?: string;
  };
  sources: { id: string; kind: string; sha256: string; filename: string; size: number }[];
  chapters: Chapter[];
  assets: { id: string; sha256: string; mime: string; size: number; path: string; width?: number; height?: number }[];
  diagnostics: Diagnostic[];
}

export const FONTS = ["serif", "classic", "humanist", "slab", "sans", "rounded", "mono"] as const;
export type Font = (typeof FONTS)[number];

export interface Theme {
  schemaVersion: number;
  id: string;
  name: string;
  colors: Record<
    "background" | "surface" | "text" | "muted" | "accent" | "border" | "codeBackground" | "codeText",
    string
  >;
  fontBody: Font;
  fontHeading: Font;
  fontCode: Font;
  fontSize: number;
  lineHeight: number;
  contentWidth: number;
  paragraphs: "spaced" | "indented";
  headings: "plain" | "centered" | "ruled" | "prompt" | "caps";
  navigation: "sidebar" | "drawer";
  align: "start" | "justify";
  hyphenate: boolean;
  dropCaps: boolean;
  headingScale: number;
  letterSpacing: number;
  figures: "plain" | "framed" | "card";
  figureWidth: number;
  adaptPictures: boolean;
  links: "underlined" | "plain";
  titlePage: "plain" | "centered" | "band";
  reading: "scroll" | "chapters";
  contents: "sections" | "chapters";
}

export interface ProjectSummary {
  id: string;
  title: string;
  authors: string;
  sourceKind: string;
  chapters: number;
  warnings: number;
  updatedAt: string;
}

export interface Job {
  id: string;
  state: "queued" | "running" | "succeeded" | "failed" | "canceled";
  phase: string;
  progress: number;
  projectId: string | null;
  diagnostics: Diagnostic[];
  artifact: { exportId: string; filename: string; size: number } | null;
  error: { code: string; message: string } | null;
}
