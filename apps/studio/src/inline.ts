// Converts between MDM inline runs and ProseMirror documents.
import { type Mark, type Node, Schema } from "prosemirror-model";
import type { Inline } from "./types.ts";

export function isSafeHref(href: string): boolean {
  // eslint-disable-next-line no-control-regex
  return /^(https?:\/\/|mailto:|tel:)[^\s\x00-\x1f]+$/i.test(href) && href.length <= 4096;
}

const tag = (name: string) => ({ toDOM: () => [name, 0] as [string, 0] });

export const schema = new Schema({
  nodes: {
    doc: { content: "inline*" },
    text: { group: "inline" },
    lineBreak: { group: "inline", inline: true, selectable: false, parseDOM: [{ tag: "br" }], toDOM: () => ["br"] },
    math: {
      group: "inline",
      inline: true,
      atom: true,
      attrs: { latex: {} },
      toDOM: (n) => ["span", { class: "chip math", title: "Formula (TeX)" }, n.attrs.latex as string],
    },
    footnoteRef: {
      group: "inline",
      inline: true,
      atom: true,
      attrs: { target: {} },
      toDOM: () => ["span", { class: "chip", title: "Footnote reference" }, "note"],
    },
  },
  // Outermost first: this order decides nesting when runs are written back.
  marks: {
    link: {
      attrs: { href: {} },
      inclusive: false,
      parseDOM: [{ tag: "a[href]", getAttrs: (el) => ({ href: el.getAttribute("href") }) }],
      // Not a live link: a click while editing should place the cursor.
      toDOM: (m) => ["span", { class: "link", title: m.attrs.href as string }, 0],
    },
    strong: { parseDOM: [{ tag: "strong" }, { tag: "b" }], ...tag("strong") },
    emphasis: { parseDOM: [{ tag: "em" }, { tag: "i" }], ...tag("em") },
    strikethrough: { parseDOM: [{ tag: "s" }, { tag: "del" }], ...tag("s") },
    superscript: { parseDOM: [{ tag: "sup" }], excludes: "superscript subscript", ...tag("sup") },
    subscript: { parseDOM: [{ tag: "sub" }], ...tag("sub") },
    code: { parseDOM: [{ tag: "code" }], ...tag("code") },
  },
});

export function toNode(run: Inline[]): Node {
  const nodes: Node[] = [];
  const add = (inlines: Inline[], marks: readonly Mark[]) => {
    for (const inline of inlines) {
      switch (inline.type) {
        case "text":
          if (inline.value) nodes.push(schema.text(inline.value, marks));
          break;
        case "code":
          if (inline.value) nodes.push(schema.text(inline.value, schema.mark("code").addToSet(marks)));
          break;
        case "math":
          nodes.push(schema.node("math", { latex: inline.latex }, undefined, marks));
          break;
        case "footnoteRef":
          nodes.push(schema.node("footnoteRef", { target: inline.target }, undefined, marks));
          break;
        case "lineBreak":
          nodes.push(schema.node("lineBreak", null, undefined, marks));
          break;
        case "link":
          add(inline.children, schema.mark("link", { href: inline.href }).addToSet(marks));
          break;
        default:
          add(inline.children, schema.mark(inline.type).addToSet(marks));
      }
    }
  };
  add(run, []);
  return schema.node("doc", null, nodes);
}

export function fromNode(doc: Node): Inline[] {
  const leaves: { marks: readonly Mark[]; leaf: Inline }[] = [];
  doc.forEach((node) => {
    const isCode = node.marks.some((m) => m.type.name === "code");
    // Pasted links are held to the same rule as everything else.
    const marks = node.marks.filter((m) => {
      if (m.type.name === "code") return false;
      const href = m.attrs.href as string | undefined;
      return m.type.name !== "link" || (href !== undefined && (href.startsWith("#") || isSafeHref(href)));
    });
    let leaf: Inline;
    if (node.isText) leaf = { type: isCode ? "code" : "text", value: node.text ?? "" };
    else if (node.type.name === "math") leaf = { type: "math", latex: node.attrs.latex as string };
    else if (node.type.name === "footnoteRef") leaf = { type: "footnoteRef", target: node.attrs.target as string };
    else leaf = { type: "lineBreak" };
    leaves.push({ marks, leaf });
  });
  const build = (items: typeof leaves, depth: number): Inline[] => {
    const out: Inline[] = [];
    for (let i = 0; i < items.length; ) {
      const item = items[i];
      if (!item) break;
      const mark = item.marks[depth];
      if (!mark) {
        const last = out.at(-1);
        if (last?.type === "text" && item.leaf.type === "text")
          out[out.length - 1] = { type: "text", value: last.value + item.leaf.value };
        else out.push(item.leaf);
        i++;
        continue;
      }
      let end = i + 1;
      while (end < items.length && items[end]?.marks[depth]?.eq(mark)) end++;
      const children = build(items.slice(i, end), depth + 1);
      const name = mark.type.name;
      if (name === "link") out.push({ type: "link", href: mark.attrs.href as string, children });
      else
        out.push({
          type: name as "strong" | "emphasis" | "strikethrough" | "superscript" | "subscript",
          children,
        });
      i = end;
    }
    return out;
  };
  return build(leaves, 0);
}
