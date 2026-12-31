import { Fragment, type ReactNode, memo, useCallback, useEffect, useState } from "react";
import { api } from "./api.ts";
import * as ops from "./edit.ts";
import { InlineEditor } from "./InlineEditor.tsx";
import type { Block, BlockContent, Book, Provenance } from "./types.ts";
import type { Edit } from "./Workspace.tsx";

const NAMES: Record<Block["type"], string> = {
  paragraph: "Paragraph",
  heading: "Heading",
  quote: "Quote",
  list: "List",
  code: "Code",
  equation: "Equation",
  figure: "Image",
  table: "Table",
  footnote: "Footnote",
  thematicBreak: "Divider",
  section: "Section",
  pageFallback: "Missing page",
};

/** Long chapters are shown in parts to keep typing fast. */
const PART = 150;

export function Editor({ id, book, edit }: { id: string; book: Book; edit: Edit }) {
  const [chapterId, setChapterId] = useState(book.chapters[0]?.id ?? "");
  const [selected, setSelected] = useState<string | null>(null);
  const [focus, setFocus] = useState<string | null>(null);
  const [limit, setLimit] = useState(PART);
  const [split, setSplit] = useState<{ from: string; block: string; added: string } | null>(null);
  const [goal, setGoal] = useState<string | null>(null);
  const [panel, setPanel] = useState<"chapters" | "details" | null>(null);
  const index = Math.max(0, book.chapters.findIndex((c) => c.id === chapterId));
  const chapter = book.chapters[index];

  useEffect(() => {
    if (!panel) return;
    const close = (e: KeyboardEvent) => e.key === "Escape" && setPanel(null);
    addEventListener("keydown", close);
    return () => removeEventListener("keydown", close);
  }, [panel]);

  const current = chapter?.id;
  const startChapter = useCallback(
    (block: string) => {
      if (!current) return;
      const added = crypto.randomUUID();
      edit((b) => ops.splitChapter(b, current, block, added));
      setSplit({ from: current, block, added });
    },
    [current, edit],
  );
  // Go to the new chapter once it exists.
  const made = split && book.chapters[index + 1];
  useEffect(() => {
    if (!split || !made || (made.id !== split.added && made.id !== split.block)) return;
    setSplit(null);
    setChapterId(made.id);
    setLimit(PART);
    setSelected(null);
    scrollTo(0, 0);
  }, [split, made]);
  // Go to a section picked from the list once it is on the page.
  useEffect(() => {
    if (!goal) return;
    document.querySelector(`[data-block="${CSS.escape(goal)}"]`)?.scrollIntoView({ block: "center" });
    setGoal(null);
  }, [goal]);

  if (!chapter) return null;
  const sections = chapter.blocks.flatMap((b, i) => (b.type === "heading" ? [{ id: b.id, level: b.level, at: i, text: ops.plainText(b.inlines) }] : []));
  const top = Math.min(...sections.map((s) => s.level));
  const open = (next: string) => {
    setChapterId(next);
    setLimit(PART);
    setSelected(null);
    setPanel(null);
    scrollTo(0, 0);
  };
  const shift = (by: -1 | 1) => edit((b) => ops.moveChapter(b, index, by));
  const hidden = chapter.blocks.length - limit;

  return (
    <div className={`editor ${panel ? `show-${panel}` : ""}`}>
      <div className="drawer-buttons">
        <button type="button" aria-expanded={panel === "chapters"} onClick={() => setPanel(panel === "chapters" ? null : "chapters")}>
          Chapters
        </button>
        <button type="button" aria-expanded={panel === "details"} onClick={() => setPanel(panel === "details" ? null : "details")}>
          Source and warnings
        </button>
      </div>
      <nav className="chapters" aria-label="Chapters">
        <ol>
          {book.chapters.map((c) => (
            <Fragment key={c.id}>
              {c.part && <li className="part">{c.part}</li>}
              <li>
                <button type="button" aria-current={c.id === chapter.id ? "true" : undefined} onClick={() => open(c.id)}>
                  {c.title || "Untitled chapter"}
                </button>
                {c.id === chapter.id && sections.length > 0 && (
                  <ol className="sections" aria-label="Sections">
                    {sections.map((s) => (
                      <li key={s.id} className={s.level > top ? "deep" : undefined}>
                        <button
                          type="button"
                          onClick={() => {
                            setLimit(Math.max(limit, s.at + PART));
                            setSelected(s.id);
                            setPanel(null);
                            setGoal(s.id);
                          }}
                        >
                          {s.text || "Untitled section"}
                        </button>
                      </li>
                    ))}
                  </ol>
                )}
              </li>
            </Fragment>
          ))}
        </ol>
      </nav>
      <main className="page">
        <div className="chapter-head">
          <input
            className="chapter-title"
            aria-label="Chapter title"
            value={chapter.title}
            onChange={(e) => {
              const title = e.target.value;
              edit(
                (b) => ({ ...b, chapters: b.chapters.map((c) => (c.id === chapter.id ? { ...c, title } : c)) }),
                `title:${chapter.id}`,
              );
            }}
          />
          <div className="row">
            <button type="button" disabled={index === 0} onClick={() => shift(-1)}>
              Move chapter up
            </button>
            <button type="button" disabled={index === book.chapters.length - 1} onClick={() => shift(1)}>
              Move chapter down
            </button>
            <button
              type="button"
              disabled={index === 0 || !!chapter.part}
              title={chapter.part ? "This chapter begins a part. Clear the part title first." : undefined}
              onClick={() => {
                const previous = book.chapters[index - 1];
                edit((b) => ops.mergeChapter(b, chapter.id));
                if (previous) open(previous.id);
              }}
            >
              Join to previous chapter
            </button>
            <button
              type="button"
              disabled={book.chapters.length < 2}
              onClick={() => {
                const neighbor = book.chapters[index + 1] ?? book.chapters[index - 1];
                edit((b) => ops.deleteChapter(b, chapter.id));
                if (neighbor) open(neighbor.id);
              }}
            >
              Delete chapter
            </button>
          </div>
          <label className="part-title">
            Part that begins here, if any
            <input
              value={chapter.part ?? ""}
              placeholder="Part I: Foundations"
              onChange={(e) => {
                const part = e.target.value;
                edit((b) => ops.setPart(b, chapter.id, part), `part:${chapter.id}`);
              }}
            />
          </label>
        </div>
        {chapter.blocks.length === 0 && <p className="quiet">This chapter is empty.</p>}
        <Blocks
          blocks={hidden > 0 ? chapter.blocks.slice(0, limit) : chapter.blocks}
          project={id}
          edit={edit}
          selected={selected}
          onSelect={setSelected}
          focus={focus}
          onFocus={setFocus}
          onChapter={startChapter}
        />
        {hidden > 0 && (
          <button type="button" onClick={() => setLimit(limit + PART)}>
            Show more ({hidden} blocks left)
          </button>
        )}
        <button
          type="button"
          onClick={() => {
            const block = ops.newParagraph();
            setLimit(chapter.blocks.length + PART);
            setFocus(block.id);
            edit((b) => ({
              ...b,
              chapters: b.chapters.map((c) => (c.id === chapter.id ? { ...c, blocks: [...c.blocks, block] } : c)),
            }));
          }}
        >
          Add paragraph at end
        </button>
      </main>
      <Inspector book={book} selected={selected} edit={edit} />
    </div>
  );
}

interface Context {
  project: string;
  edit: Edit;
  selected: string | null;
  onSelect: (id: string) => void;
  focus: string | null;
  onFocus: (id: string) => void;
  /** Starts a new chapter at a block. Only for blocks directly in a chapter. */
  onChapter?: ((id: string) => void) | undefined;
}

function Blocks({ blocks, ...context }: { blocks: Block[] } & Context) {
  return blocks.map((block, i) => (
    <BlockFrame key={block.id} block={block} first={i === 0} last={i === blocks.length - 1} {...context} />
  ));
}

const BlockFrame = memo(function BlockFrame({
  block,
  first,
  last,
  ...context
}: { block: Block; first: boolean; last: boolean } & Context) {
  const { edit, selected, onSelect, onFocus, onChapter } = context;
  const isText = block.type === "paragraph" || block.type === "heading";
  return (
    <div
      className={`block ${block.type}${selected === block.id ? " selected" : ""}`}
      role="group"
      data-block={block.id}
      aria-label={NAMES[block.type]}
      onFocus={(e) => {
        e.stopPropagation();
        onSelect(block.id);
      }}
    >
      <BlockBody block={block} {...context} onChapter={undefined} />
      <div className="tools">
        {isText ? (
          <select
            aria-label="Block type"
            value={block.type === "heading" ? `h${block.level}` : "p"}
            onChange={(e) => {
              const kind = e.target.value;
              const { inlines } = block;
              const next: BlockContent =
                kind === "p" ? { type: "paragraph", inlines } : { type: "heading", level: Number(kind.slice(1)), inlines };
              edit((b) => ops.updateBlock(b, block.id, next));
            }}
          >
            <option value="p">Paragraph</option>
            {[1, 2, 3, 4, 5, 6].map((n) => (
              <option key={n} value={`h${n}`}>
                Heading {n}
              </option>
            ))}
          </select>
        ) : (
          <span className="quiet">{NAMES[block.type]}</span>
        )}
        <button type="button" disabled={first} onClick={() => edit((b) => ops.moveBlock(b, block.id, -1))}>
          Up
        </button>
        <button type="button" disabled={last} onClick={() => edit((b) => ops.moveBlock(b, block.id, 1))}>
          Down
        </button>
        <button
          type="button"
          onClick={() => {
            const added = ops.newParagraph();
            onFocus(added.id);
            edit((b) => ops.insertAfter(b, block.id, added));
          }}
        >
          Add below
        </button>
        {onChapter && !first && block.type !== "footnote" && (
          <button type="button" onClick={() => onChapter(block.id)}>
            Start chapter here
          </button>
        )}
        <button type="button" onClick={() => edit((b) => ops.deleteBlock(b, block.id))}>
          Delete
        </button>
      </div>
    </div>
  );
});

function BlockBody({ block, ...context }: { block: Block } & Context): ReactNode {
  const { project, edit, focus, onFocus } = context;
  const update = (content: BlockContent, field: string) =>
    edit((b) => ops.updateBlock(b, block.id, content), `${block.id}:${field}`);
  switch (block.type) {
    case "paragraph":
      return (
        <InlineEditor
          value={block.inlines}
          label="Paragraph text"
          autoFocus={focus === block.id}
          onChange={(inlines) => update({ type: "paragraph", inlines }, "text")}
          onSplit={(before, after) => {
            const added = crypto.randomUUID();
            onFocus(added);
            edit((b) => ops.splitParagraph(b, block.id, before, after, added));
          }}
        />
      );
    case "heading":
      return (
        <InlineEditor
          className={`h${block.level}`}
          value={block.inlines}
          label={`Heading ${block.level} text`}
          onChange={(inlines) => update({ type: "heading", level: block.level, inlines }, "text")}
        />
      );
    case "quote":
      return (
        <blockquote>
          <Blocks blocks={block.blocks} {...context} />
        </blockquote>
      );
    case "section":
      return (
        <>
          <input
            aria-label="Section title"
            value={block.title}
            onChange={(e) => update({ type: "section", title: e.target.value, blocks: block.blocks }, "title")}
          />
          <Blocks blocks={block.blocks} {...context} />
        </>
      );
    case "footnote":
      return (
        <div className="footnote-body">
          <span className="quiet">Note {block.label}</span>
          <Blocks blocks={block.blocks} {...context} />
        </div>
      );
    case "list": {
      const items = block.items.map((item, i) => (
        <li key={item.blocks[0]?.id ?? i}>
          <Blocks blocks={item.blocks} {...context} />
        </li>
      ));
      return block.ordered ? <ol start={block.start}>{items}</ol> : <ul>{items}</ul>;
    }
    case "code":
      return (
        <textarea
          aria-label="Code"
          spellCheck={false}
          rows={block.text.split("\n").length + 1}
          value={block.text}
          onChange={(e) => update({ type: "code", language: block.language, text: e.target.value }, "text")}
        />
      );
    case "equation":
      if (block.assetId)
        return (
          <figure className="formula">
            <img loading="lazy" src={api.assetUrl(project, block.assetId)} alt={block.alt ?? ""} />
            <label>
              Text version, for screen readers and search
              <input value={block.alt ?? ""} onChange={(e) => update({ ...block, alt: e.target.value }, "alt")} />
            </label>
          </figure>
        );
      return (
        <label>
          TeX source
          <textarea
            spellCheck={false}
            rows={block.latex.split("\n").length + 1}
            value={block.latex}
            onChange={(e) => update({ type: "equation", latex: e.target.value, display: block.display }, "text")}
          />
        </label>
      );
    case "figure":
      return (
        <figure>
          <img loading="lazy" src={api.assetUrl(project, block.assetId)} alt={block.alt} />
          <label>
            Description for people who cannot see the image
            <input
              value={block.alt}
              disabled={block.decorative}
              onChange={(e) => update({ ...block, alt: e.target.value }, "alt")}
            />
          </label>
          <label className="check">
            <input
              type="checkbox"
              checked={block.decorative}
              onChange={(e) => update({ ...block, decorative: e.target.checked, alt: e.target.checked ? "" : block.alt }, "decorative")}
            />
            Decorative only
          </label>
          <InlineEditor
            value={block.caption}
            label="Caption"
            className="caption"
            onChange={(caption) => update({ ...block, caption }, "caption")}
          />
        </figure>
      );
    case "table":
      return (
        <div className="table-scroll">
          <table>
            <tbody>
              {block.rows.map((row, r) => (
                <tr key={r}>
                  {row.map((cell, c) => {
                    const Tag = cell.header ? "th" : "td";
                    return (
                      <Tag key={c} colSpan={cell.colSpan} rowSpan={cell.rowSpan}>
                        <InlineEditor
                          value={cell.inlines}
                          label={`Row ${r + 1}, column ${c + 1}`}
                          onChange={(inlines) =>
                            update(
                              {
                                ...block,
                                rows: block.rows.map((old, i) =>
                                  i === r ? old.map((x, j) => (j === c ? { ...x, inlines } : x)) : old,
                                ),
                              },
                              `cell:${r}:${c}`,
                            )
                          }
                        />
                      </Tag>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    case "thematicBreak":
      return <hr />;
    case "pageFallback":
      return (
        <p className="missing">
          Source page {block.page} is not included. {block.reason}
        </p>
      );
  }
}

function where(p: Provenance): string {
  const parts: string[] = [];
  if (p.page) parts.push(`Page ${p.page}`);
  if (p.bbox) parts.push(`${Math.round(p.bbox[1] * 100)}% down the page`);
  if (p.path) parts.push(p.path + (p.anchor ? `#${p.anchor}` : ""));
  if (p.byteRange) parts.push(`Bytes ${p.byteRange[0]}–${p.byteRange[1]}`);
  if (p.method === "layout") parts.push("inferred from page layout");
  return parts.join(", ") || "Position not recorded";
}

const ORIGIN = {
  imported: "Unchanged since import",
  edited: "Edited here after import",
  authored: "Written here; not in the source",
};

function Inspector({ book, selected, edit }: { book: Book; selected: string | null; edit: Edit }) {
  let block: Block | null = null;
  if (selected) for (const c of book.chapters) ops.walk(c.blocks, (b) => void (b.id === selected && (block = b)));
  const current = block as Block | null;
  const meta = book.metadata;
  const set = (change: Partial<Book["metadata"]>, field: string) =>
    edit((b) => ({ ...b, metadata: { ...b.metadata, ...change } }), `meta:${field}`);
  const order = { error: 0, warning: 1, info: 2 };
  const issues = [...book.diagnostics].sort((a, b) => order[a.severity] - order[b.severity]);
  return (
    <aside className="inspector" aria-label="Source and warnings">
      <section>
        <h2>Selected block</h2>
        {current ? (
          <dl>
            <dt>Type</dt>
            <dd>{NAMES[current.type]}</dd>
            <dt>Status</dt>
            <dd>{ORIGIN[current.origin]}</dd>
            {current.provenance.map((p, i) => (
              <div key={i}>
                <dt>Source</dt>
                <dd>{where(p)}</dd>
              </div>
            ))}
          </dl>
        ) : (
          <p className="quiet">Select a block to see where it came from.</p>
        )}
      </section>
      <section>
        <h2>From the import</h2>
        {issues.length === 0 && <p className="quiet">Nothing to report.</p>}
        <ul className="issues">
          {issues.map((d, i) => (
            <li key={i} className={d.severity}>
              <strong>{{ error: "Error", warning: "Warning", info: "Note" }[d.severity]}:</strong> {d.message}
              {d.suggestion && <span className="quiet"> {d.suggestion}</span>}
            </li>
          ))}
        </ul>
      </section>
      <section>
        <h2>Book details</h2>
        <label>
          Title
          <input value={meta.title} onChange={(e) => set({ title: e.target.value }, "title")} />
        </label>
        <label>
          Authors, separated by commas
          <Authors value={meta.authors} onChange={(authors) => set({ authors }, "authors")} />
        </label>
        <label>
          Language code
          <input value={meta.language} placeholder="en" onChange={(e) => set({ language: e.target.value.trim() }, "language")} />
        </label>
        <p className="quiet">
          {book.sources.map((s) => `${s.filename} (${s.kind})`).join(", ")}
        </p>
      </section>
    </aside>
  );
}

/** Keeps the raw text while typing so a trailing comma is not eaten. */
function Authors({ value, onChange }: { value: string[]; onChange: (value: string[]) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <input
      value={draft ?? value.join(", ")}
      onChange={(e) => {
        setDraft(e.target.value);
        onChange(e.target.value.split(",").map((a) => a.trim()).filter(Boolean));
      }}
      onBlur={() => setDraft(null)}
    />
  );
}
