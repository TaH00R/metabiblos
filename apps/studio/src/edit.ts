// Pure document edits. Nothing here mutates its input, so undo is just keeping old documents.
import type { Block, BlockContent, Book, Inline } from "./types.ts";

/** Rewrites the block with this ID, wherever it is nested. Return [] to delete it. */
export function mapBlock(blocks: Block[], id: string, change: (block: Block) => Block[]): Block[] {
  let changed = false;
  const next = blocks.flatMap((block) => {
    if (block.id === id) {
      changed = true;
      return change(block);
    }
    const child = mapChildren(block, (inner) => mapBlock(inner, id, change));
    if (child !== block) changed = true;
    return [child];
  });
  return changed ? next : blocks;
}

function mapChildren(block: Block, change: (blocks: Block[]) => Block[]): Block {
  if (block.type === "quote" || block.type === "footnote" || block.type === "section") {
    const blocks = change(block.blocks);
    return blocks === block.blocks ? block : { ...block, blocks };
  }
  if (block.type === "list") {
    const items = block.items.map((item) => {
      const blocks = change(item.blocks);
      return blocks === item.blocks ? item : { blocks };
    });
    if (items.every((item, i) => item === block.items[i])) return block;
    // An emptied item disappears with its last block.
    return { ...block, items: items.filter((item) => item.blocks.length > 0) };
  }
  return block;
}

export function inBook(book: Book, change: (blocks: Block[]) => Block[]): Book {
  const chapters = book.chapters.map((chapter) => {
    const blocks = change(chapter.blocks);
    return blocks === chapter.blocks ? chapter : { ...chapter, blocks };
  });
  return chapters.every((c, i) => c === book.chapters[i]) ? book : { ...book, chapters };
}

/** Replaces a block's content, keeping its identity and source, and records that a person changed it. */
export function updateBlock(book: Book, id: string, content: BlockContent): Book {
  return inBook(book, (blocks) =>
    mapBlock(blocks, id, (old) => [
      { ...content, id: old.id, provenance: old.provenance, origin: old.origin === "authored" ? "authored" : "edited" },
    ]),
  );
}

export function newParagraph(inlines: Inline[] = []): Block {
  return { type: "paragraph", id: crypto.randomUUID(), origin: "authored", provenance: [], inlines };
}

export function insertAfter(book: Book, id: string, block: Block): Book {
  return inBook(book, (blocks) => mapBlock(blocks, id, (old) => [old, block]));
}

/** Splits a paragraph in two. The first half keeps the ID, so links to it still work. */
export function splitParagraph(book: Book, id: string, before: Inline[], after: Inline[], newId: string): Book {
  return inBook(book, (blocks) =>
    mapBlock(blocks, id, (old) => {
      if (old.type !== "paragraph") return [old];
      const origin = old.origin === "authored" ? "authored" : "edited";
      return [
        { ...old, inlines: before, origin },
        { ...old, id: newId, inlines: after, origin },
      ];
    }),
  );
}

export function deleteBlock(book: Book, id: string): Book {
  return repairReferences(inBook(book, (blocks) => mapBlock(blocks, id, () => [])));
}

/** Moves a block among its siblings. */
export function moveBlock(book: Book, id: string, by: -1 | 1): Book {
  const move = (blocks: Block[]): Block[] => {
    const at = blocks.findIndex((b) => b.id === id);
    if (at >= 0) return swap(blocks, at, at + by);
    const next = blocks.map((b) => mapChildren(b, move));
    return next.every((b, i) => b === blocks[i]) ? blocks : next;
  };
  return inBook(book, move);
}

export function swap<T>(items: T[], a: number, b: number): T[] {
  const first = items[a];
  const second = items[b];
  if (first === undefined || second === undefined) return items;
  return items.map((item, i) => (i === a ? second : i === b ? first : item));
}

export function deleteChapter(book: Book, id: string): Book {
  if (book.chapters.length < 2) return book;
  return repairReferences({ ...book, chapters: book.chapters.filter((c) => c.id !== id) });
}

export function walk(blocks: Block[], visit: (block: Block) => void): void {
  for (const block of blocks) {
    visit(block);
    if ("blocks" in block) walk(block.blocks, visit);
    if (block.type === "list") for (const item of block.items) walk(item.blocks, visit);
  }
}

/** After a deletion, turns links to missing places into plain text and drops their footnote marks. */
export function repairReferences(book: Book): Book {
  const targets = new Set<string>();
  const notes = new Set<string>();
  for (const chapter of book.chapters) {
    targets.add(chapter.id);
    walk(chapter.blocks, (b) => {
      targets.add(b.id);
      if (b.type === "footnote") notes.add(b.id);
    });
  }
  const fix = (run: Inline[]): Inline[] => {
    let changed = false;
    const next = run.flatMap((inline): Inline[] => {
      if (inline.type === "footnoteRef" && !notes.has(inline.target)) {
        changed = true;
        return [];
      }
      if (!("children" in inline)) return [inline];
      const children = fix(inline.children);
      if (inline.type === "link" && inline.href.startsWith("#") && !targets.has(inline.href.slice(1))) {
        changed = true;
        return children;
      }
      if (children === inline.children) return [inline];
      changed = true;
      return [{ ...inline, children }];
    });
    return changed ? next : run;
  };
  const visit = (blocks: Block[]): Block[] => {
    const next = blocks.map((old) => {
      const block = mapChildren(old, visit);
      if (block.type === "paragraph" || block.type === "heading") {
        const inlines = fix(block.inlines);
        return inlines === block.inlines ? block : { ...block, inlines };
      }
      if (block.type === "figure") {
        const caption = fix(block.caption);
        return caption === block.caption ? block : { ...block, caption };
      }
      if (block.type === "table") {
        const caption = fix(block.caption);
        const rows = block.rows.map((row) => {
          const cells = row.map((cell) => {
            const inlines = fix(cell.inlines);
            return inlines === cell.inlines ? cell : { ...cell, inlines };
          });
          return cells.every((c, i) => c === row[i]) ? row : cells;
        });
        const same = caption === block.caption && rows.every((r, i) => r === block.rows[i]);
        return same ? block : { ...block, caption, rows };
      }
      return block;
    });
    return next.every((b, i) => b === blocks[i]) ? blocks : next;
  };
  return inBook(book, visit);
}

/** The first reason the server would refuse this document, in words for the person editing. */
export function problem(book: Book): string | null {
  if (!book.metadata.title.trim()) return "The book needs a title.";
  if (!/^[A-Za-z0-9-]*$/.test(book.metadata.language)) return "The language must be a code such as en or pt-BR.";
  for (const chapter of book.chapters) {
    if (!chapter.title.trim()) return "Every chapter needs a title.";
    let found: string | null = null;
    walk(chapter.blocks, (b) => {
      if (b.type === "figure" && !b.alt.trim() && !b.decorative)
        found ??= `An image in "${chapter.title}" needs a description, or mark it decorative.`;
    });
    if (found) return found;
  }
  return null;
}

export function plainText(run: Inline[]): string {
  return run
    .map((i) =>
      "children" in i ? plainText(i.children) : "value" in i ? i.value : "latex" in i ? i.latex : i.type === "lineBreak" ? " " : "",
    )
    .join("");
}

/** Undo history. Quick edits to the same field collapse into one step. */
export interface History {
  past: Book[];
  present: Book;
  future: Book[];
  key: string | null;
  at: number;
}

const LIMIT = 200;
const BURST_MS = 1000;

export function startHistory(book: Book): History {
  return { past: [], present: book, future: [], key: null, at: 0 };
}

export function record(h: History, next: Book, key: string | null, now: number): History {
  if (next === h.present) return h;
  const merge = key !== null && key === h.key && now - h.at < BURST_MS && h.past.length > 0;
  return { past: merge ? h.past : [...h.past, h.present].slice(-LIMIT), present: next, future: [], key, at: now };
}

export function undo(h: History): History {
  const previous = h.past.at(-1);
  if (!previous) return h;
  return { past: h.past.slice(0, -1), present: previous, future: [h.present, ...h.future], key: null, at: 0 };
}

export function redo(h: History): History {
  const [next, ...future] = h.future;
  if (!next) return h;
  return { past: [...h.past, h.present], present: next, future, key: null, at: 0 };
}
