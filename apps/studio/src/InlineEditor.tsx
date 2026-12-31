import { baseKeymap, toggleMark } from "prosemirror-commands";
import { keymap } from "prosemirror-keymap";
import { type Command, EditorState, TextSelection } from "prosemirror-state";
import { EditorView } from "prosemirror-view";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import { fromNode, isSafeHref, schema, toNode } from "./inline.ts";
import type { Inline } from "./types.ts";

const { strong, emphasis, code, link } = schema.marks;

const lineBreak: Command = (state, dispatch) => {
  dispatch?.(state.tr.replaceSelectionWith(schema.node("lineBreak")).scrollIntoView());
  return true;
};

// Done as a command because ProseMirror ignores native caret jumps to the start of the text for
// 200 ms after focus, and the next letters would land in the old place.
const toStart: Command = (state, dispatch) => {
  dispatch?.(state.tr.setSelection(TextSelection.create(state.doc, 0)).scrollIntoView());
  return true;
};

interface Props {
  value: Inline[];
  onChange: (value: Inline[]) => void;
  label: string;
  className?: string;
  /** Called on Enter with the text on either side of the cursor. */
  onSplit?: (before: Inline[], after: Inline[]) => void;
  autoFocus?: boolean;
}

export function InlineEditor({ value, onChange, label, className, onSplit, autoFocus }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  // The value this editor last reported, to tell its own echo from an outside change such as undo.
  const known = useRef(value);
  const [href, setHref] = useState<string | null>(null);

  const report = useEffectEvent((next: Inline[]) => {
    known.current = next;
    onChange(next);
  });
  const enter = useEffectEvent((state: EditorState): boolean => {
    if (!onSplit) return true;
    const { from, to } = state.selection;
    const before = fromNode(state.doc.cut(0, from));
    known.current = before;
    onSplit(before, fromNode(state.doc.cut(to)));
    return true;
  });
  const setup = useEffectEvent((element: HTMLElement) => {
    const state = EditorState.create({
      doc: toNode(value),
      plugins: [
        keymap({
          "Mod-b": toggleMark(strong),
          "Mod-i": toggleMark(emphasis),
          "Mod-e": toggleMark(code),
          "Mod-k": () => {
            openLink();
            return true;
          },
          "Mod-Home": toStart,
          "Shift-Enter": lineBreak,
          Enter: (s) => enter(s),
        }),
        keymap(baseKeymap),
      ],
    });
    return new EditorView(element, {
      state,
      attributes: { "aria-label": label, role: "textbox", "aria-multiline": "true", spellcheck: "true" },
      dispatchTransaction(this: EditorView, tr) {
        this.updateState(this.state.apply(tr));
        if (tr.docChanged && !tr.getMeta("outside")) report(fromNode(this.state.doc));
      },
    });
  });

  useEffect(() => {
    if (!host.current) return;
    const editor = setup(host.current);
    view.current = editor;
    if (autoFocus) editor.focus();
    return () => {
      view.current = null;
      editor.destroy();
    };
  }, [autoFocus]);

  useEffect(() => {
    const editor = view.current;
    if (!editor || value === known.current) return;
    known.current = value;
    const doc = toNode(value);
    if (doc.eq(editor.state.doc)) return;
    const tr = editor.state.tr.replaceWith(0, editor.state.doc.content.size, doc.content);
    const at = Math.min(editor.state.selection.from, tr.doc.content.size);
    editor.dispatch(tr.setSelection(TextSelection.create(tr.doc, at)).setMeta("outside", true));
  }, [value]);

  const run = (command: Command) => {
    const editor = view.current;
    if (!editor) return;
    command(editor.state, editor.dispatch);
    editor.focus();
  };

  function openLink() {
    const editor = view.current;
    if (!editor) return;
    const { from, to, $from } = editor.state.selection;
    const current = link.isInSet($from.marksAcross(editor.state.doc.resolve(to)) ?? $from.marks());
    if (from === to && !current) return setHref("");
    setHref((current?.attrs.href as string | undefined) ?? "https://");
  }

  const applyLink = () => {
    const editor = view.current;
    if (!editor || href === null) return;
    const { from, to } = editor.state.selection;
    const tr = editor.state.tr.removeMark(from, to, link);
    if (href) tr.addMark(from, to, link.create({ href }));
    editor.dispatch(tr);
    setHref(null);
    editor.focus();
  };

  const allowed = href === "" || href?.startsWith("#") || isSafeHref(href ?? "");
  const empty = view.current ? view.current.state.selection.empty : true;
  return (
    <div className={`inline-editor ${className ?? ""}`}>
      <div ref={host} />
      <div className="format" role="group" aria-label="Formatting">
        <button type="button" aria-label="Bold" onMouseDown={(e) => e.preventDefault()} onClick={() => run(toggleMark(strong))}>
          <b>B</b>
        </button>
        <button type="button" aria-label="Italic" onMouseDown={(e) => e.preventDefault()} onClick={() => run(toggleMark(emphasis))}>
          <i>I</i>
        </button>
        <button type="button" aria-label="Code" onMouseDown={(e) => e.preventDefault()} onClick={() => run(toggleMark(code))}>
          <code>{"<>"}</code>
        </button>
        <button type="button" onMouseDown={(e) => e.preventDefault()} onClick={openLink}>
          Link
        </button>
        {href !== null && (
          <span className="link-form">
            {empty ? (
              <span>Select the words to link first.</span>
            ) : (
              <>
                <input
                  aria-label="Link address"
                  autoFocus
                  value={href}
                  onChange={(e) => setHref(e.target.value.trim())}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && allowed) {
                      e.preventDefault();
                      applyLink();
                    }
                    if (e.key === "Escape") setHref(null);
                  }}
                  aria-invalid={!allowed}
                />
                <button type="button" onClick={applyLink} disabled={!allowed}>
                  {href ? "Apply" : "Remove link"}
                </button>
              </>
            )}
            <button type="button" onClick={() => setHref(null)}>
              Close
            </button>
          </span>
        )}
      </div>
    </div>
  );
}
