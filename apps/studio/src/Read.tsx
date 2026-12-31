import { useEffect, useRef, useState } from "react";
import { api, type Preview, type PreviewStyle } from "./api.ts";
import { useBookPage } from "./pictures.tsx";
import type { Theme } from "./types.ts";

/** What a reader chose last time, per book. The sandboxed page cannot store anything itself. */
interface Saved {
  size?: number;
  leading?: number;
  mode?: string;
  place?: string;
}

const key = (id: string) => `metabiblos:reading:${id}`;

export function readSaved(text: string | null): Saved {
  try {
    const value: unknown = JSON.parse(text ?? "{}");
    return typeof value === "object" && value ? (value as Saved) : {};
  } catch {
    return {};
  }
}

/** Applies one message from the book page. Anything unexpected is ignored. */
export function remember(saved: Saved, name: unknown, value: unknown): Saved {
  if ((name === "size" || name === "leading") && typeof value === "number" && Number.isFinite(value)) return { ...saved, [name]: value };
  if (name === "mode" && (value === "chapters" || value === "scroll")) return { ...saved, mode: value };
  if (typeof name === "string" && name.startsWith("place:") && typeof value === "string" && /^[\w-]{1,100}$/.test(value))
    return { ...saved, place: value };
  return saved;
}

function load(id: string): Saved {
  try {
    return readSaved(sessionStorage.getItem(key(id)));
  } catch {
    return {};
  }
}

/** The finished book, as readers of an export see it. */
export function Read({ id, theme, save }: { id: string; theme: Theme; save: () => Promise<boolean> }) {
  const [view, setView] = useState<Preview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [stale, setStale] = useState(false);
  const [style, setStyle] = useState<PreviewStyle | null>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const box = useRef<HTMLElement>(null);
  const first = useRef(theme);
  useBookPage(frame, id, view);

  useEffect(() => {
    let current = true;
    // The page is made from the server's copy, so pending edits go first.
    void save()
      .then((saved) => {
        if (current) setStale(!saved);
        return api.preview(id, first.current);
      })
      .then(
        (next) => current && setView(next),
        (e: Error) => current && setError(e.message),
      );
    return () => {
      current = false;
    };
  }, [id, save]);

  // Undo and redo stay available here and may change the theme.
  useEffect(() => {
    if (theme === first.current) return;
    const abort = new AbortController();
    api.previewStyle(id, theme, abort.signal).then(setStyle, () => undefined);
    return () => abort.abort();
  }, [id, theme]);
  useEffect(() => {
    if (style) frame.current?.contentWindow?.postMessage(style, "*");
  }, [style]);

  useEffect(() => {
    let saved = load(id);
    const listen = (e: MessageEvent<unknown>) => {
      if (!frame.current || e.source !== frame.current.contentWindow) return;
      const { mbb, value } = (e.data ?? {}) as { mbb?: unknown; value?: unknown };
      if (mbb === "ready") {
        // The sandboxed page has no origin to name, and a reading position is not a secret.
        frame.current.contentWindow?.postMessage({ restore: saved }, "*");
        return;
      }
      const next = remember(saved, mbb, value);
      if (next === saved) return;
      saved = next;
      try {
        sessionStorage.setItem(key(id), JSON.stringify(saved));
      } catch {
        // Reading works without it.
      }
    };
    addEventListener("message", listen);
    return () => removeEventListener("message", listen);
  }, [id]);

  return (
    <main className="read" ref={box}>
      {stale && (
        <div className="notice" role="status">
          Your latest edits could not be applied, so this shows the book without them.
        </div>
      )}
      {error && (
        <div className="notice error" role="alert">
          The book could not be opened for reading. {error}
        </div>
      )}
      {view ? (
        <>
          <iframe ref={frame} title="Book" src={view.url} sandbox="allow-scripts" />
          {document.fullscreenEnabled && (
            <button
              type="button"
              className="full"
              onClick={() => void (document.fullscreenElement ? document.exitFullscreen() : box.current?.requestFullscreen())}
            >
              Full screen
            </button>
          )}
        </>
      ) : (
        !error && <p role="status">Opening the book…</p>
      )}
    </main>
  );
}
