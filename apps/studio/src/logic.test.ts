import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import * as edit from "./edit.ts";
import { fromNode, isSafeHref, toNode } from "./inline.ts";
import { wanted } from "./pictures.tsx";
import { readSaved, remember } from "./Read.tsx";
import type { Block, Book, Inline } from "./types.ts";

const load = (name: string) =>
  JSON.parse(readFileSync(`../../fixtures/golden/${name}.json`, "utf8")) as Book;
const NAMES = ["sample.md", "sample.epub", "sample.pdf", "sample.txt", "academic.pdf"];

const all = (book: Book) => {
  const out: Block[] = [];
  for (const c of book.chapters) edit.walk(c.blocks, (b) => out.push(b));
  return out;
};
const runs = (b: Block): Inline[][] =>
  "inlines" in b ? [b.inlines] : b.type === "figure" ? [b.caption] : b.type === "table" ? [b.caption, ...b.rows.flat().map((c) => c.inlines)] : [];

describe("documents from the Rust converters", () => {
  it.each(NAMES)("%s: every inline run survives the editor unchanged", (name) => {
    let count = 0;
    for (const run of all(load(name)).flatMap(runs)) {
      expect(fromNode(toNode(run))).toEqual(run);
      count++;
    }
    expect(count).toBeGreaterThan(0);
  });

  it("only contain block kinds the Studio knows", () => {
    const known = ["paragraph", "heading", "quote", "list", "code", "equation", "figure", "table", "footnote", "thematicBreak", "section", "pageFallback"];
    for (const name of NAMES) for (const b of all(load(name))) expect(known).toContain(b.type);
  });
});

describe("inline conversion", () => {
  it("normalizes nesting without losing marks or text", () => {
    const run: Inline[] = [
      { type: "emphasis", children: [{ type: "strong", children: [{ type: "text", value: "both" }] }, { type: "text", value: " one" }] },
    ];
    const once = fromNode(toNode(run));
    expect(edit.plainText(once)).toBe("both one");
    expect(fromNode(toNode(once))).toEqual(once);
  });

  it("drops unsafe links but keeps their text", () => {
    expect(fromNode(toNode([{ type: "link", href: "javascript:alert(1)", children: [{ type: "text", value: "x" }] }]))).toEqual([
      { type: "text", value: "x" },
    ]);
    expect(["https://a.b", "mailto:a@b", "javascript:x", "data:x", "//a", "https://a b"].map(isSafeHref)).toEqual([true, true, false, false, false, false]);
  });
});

describe("reading position", () => {
  it("accepts only what the book page sends", () => {
    expect(remember({}, "size", 2)).toEqual({ size: 2 });
    expect(remember({ size: 2 }, "place:abc", "id-1")).toEqual({ size: 2, place: "id-1" });
    const same = { mode: "scroll" };
    for (const [name, value] of [["size", "9"], ["mode", "x"], ["place:a", "<b>"], ["other", 1], [null, null]]) expect(remember(same, name, value)).toBe(same);
    expect(readSaved("not json")).toEqual({});
    expect(readSaved(null)).toEqual({});
  });
});

describe("editing", () => {
  const book = load("sample.epub");
  const find = (type: Block["type"], b = book) => all(b).find((x) => x.type === type) as Block;

  it("keeps identity and source, and marks the change", () => {
    const old = find("paragraph");
    const next = edit.updateBlock(book, old.id, { type: "heading", level: 2, inlines: [{ type: "text", value: "Hi" }] });
    const block = all(next).find((b) => b.id === old.id);
    expect(block).toMatchObject({ type: "heading", origin: "edited", provenance: old.provenance });
    expect(all(book)).toContain(old);
    expect(next.chapters[1]).toBe(book.chapters[1]);
  });

  it("starts a chapter at a heading and joins it back", () => {
    const pdf = load("academic.pdf");
    const chapter = pdf.chapters.find((c) => c.blocks.some((b, i) => i > 0 && b.type === "heading"));
    const heading = chapter?.blocks.find((b, i) => i > 0 && b.type === "heading");
    if (!chapter || heading?.type !== "heading") throw new Error("fixture has no section");
    const split = edit.splitChapter(pdf, chapter.id, heading.id, "new");
    expect(split.chapters).toHaveLength(pdf.chapters.length + 1);
    const at = split.chapters.findIndex((c) => c.id === heading.id);
    expect(split.chapters[at]?.title).toBe(edit.plainText(heading.inlines));
    // Every note is in the chapter that mentions it, and nothing is lost.
    for (const c of split.chapters)
      for (const b of c.blocks) if (b.type === "footnote") expect(JSON.stringify(c.blocks)).toContain(`"target":"${b.id}"`);
    expect(all(split)).toHaveLength(all(pdf).length - 1);
    const joined = edit.mergeChapter(split, heading.id);
    expect(joined.chapters).toHaveLength(pdf.chapters.length);
    expect(new Set(all(joined).map((b) => b.id))).toEqual(new Set(all(pdf).map((b) => b.id)));
    expect(edit.splitChapter(pdf, chapter.id, chapter.blocks[0]?.id ?? "", "new")).toBe(pdf);
  });

  it("keeps parts in place when chapters move or go", () => {
    const [a, b] = book.chapters.map((c) => c.id) as [string, string];
    const parted = edit.setPart(book, a, "Part I");
    expect(edit.moveChapter(parted, 0, 1).chapters.map((c) => [c.id, c.part])).toEqual([[b, "Part I"], [a, undefined]]);
    expect(edit.deleteChapter(parted, a).chapters.map((c) => c.part)).toEqual(["Part I"]);
    expect("part" in (edit.setPart(parted, a, "  ").chapters[0] ?? {})).toBe(false);
  });

  it("repairs references when their target is deleted", () => {
    const next = edit.deleteBlock(book, find("footnote").id);
    expect(JSON.stringify(next)).not.toContain("footnoteRef");
    const second = book.chapters[1]?.id ?? "";
    const without = edit.deleteChapter(book, second);
    expect(JSON.stringify(without)).toContain("the tide tables");
    expect(JSON.stringify(without)).not.toContain('"href":"#');
    expect(edit.deleteChapter(without, without.chapters[0]?.id ?? "")).toBe(without);
  });

  it("removes a list item with its last block, and moves among siblings only", () => {
    const list = find("list");
    if (list.type !== "list") throw new Error("fixture");
    const rope = list.items[0]?.blocks[0]?.id ?? "";
    const next = find("list", edit.deleteBlock(book, rope));
    expect(next.type === "list" && next.items.length).toBe(1);
    const first = book.chapters[0]?.blocks[0]?.id ?? "";
    expect(edit.moveBlock(book, first, -1)).toBe(book);
    expect(edit.moveBlock(book, first, 1).chapters[0]?.blocks[1]?.id).toBe(first);
  });

  it("splits a paragraph, leaving the ID on the first half", () => {
    const old = find("paragraph");
    const next = edit.splitParagraph(book, old.id, [{ type: "text", value: "a" }], [{ type: "text", value: "b" }], "new");
    expect(next.chapters[0]?.blocks.slice(0, 2).map((b) => b.id)).toEqual([old.id, "new"]);
  });

  it("explains what must be fixed before saving", () => {
    expect(edit.problem(book)).toBeNull();
    expect(edit.problem({ ...book, metadata: { ...book.metadata, title: " " } })).toMatch(/title/);
    const figure = find("figure");
    if (figure.type !== "figure") throw new Error("fixture");
    expect(edit.problem(edit.updateBlock(book, figure.id, { ...figure, alt: "" }))).toMatch(/description/);
  });

  it("undoes in steps, merging quick typing", () => {
    const named = (title: string) => ({ ...book, metadata: { ...book.metadata, title } });
    let h = edit.startHistory(book);
    h = edit.record(h, named("a"), "title", 1000);
    h = edit.record(h, named("ab"), "title", 1200);
    h = edit.record(h, named("abc"), "title", 9000);
    expect(h.past).toHaveLength(2);
    h = edit.undo(h);
    expect(h.present.metadata.title).toBe("ab");
    h = edit.undo(edit.undo(h));
    expect(h.present).toBe(book);
    h = edit.redo(h);
    expect(h.present.metadata.title).toBe("ab");
    expect(edit.record(h, named("z"), null, 1).future).toEqual([]);
  });
});

describe("pictures for the book page", () => {
  it("are found by a plain ID and nothing else", () => {
    expect(wanted({ mbb: "picture", value: "0b7c-1a" })).toBe("0b7c-1a");
    for (const value of ["../projects", "a/b", "", 7, undefined]) expect(wanted({ mbb: "picture", value })).toBeNull();
    expect(wanted({ mbb: "ready" })).toBeNull();
    expect(wanted(null)).toBeNull();
  });
});
