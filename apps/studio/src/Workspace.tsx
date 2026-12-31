import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError, api } from "./api.ts";
import { Design } from "./Design.tsx";
import { type History, problem, record, redo, startHistory, undo } from "./edit.ts";
import { Editor } from "./Editor.tsx";
import { ExportPanel } from "./ExportPanel.tsx";
import { Read } from "./Read.tsx";
import type { Book, Theme } from "./types.ts";

type Status = { kind: "saved" | "dirty" | "saving" } | { kind: "blocked" | "failed" | "conflict"; message: string };

export type Edit = (change: (book: Book) => Book, key?: string) => void;

export function Workspace({ id, tab }: { id: string; tab: string }) {
  const [history, setHistory] = useState<History | null>(null);
  const [theme, setTheme] = useState<Theme | null>(null);
  const [status, setStatus] = useState<Status>({ kind: "saved" });
  const [loadError, setLoadError] = useState<string | null>(null);
  // What the server has. Saves run one at a time, each based on the revision the last one returned.
  const server = useRef<{ book: Book; theme: Theme; revision: string } | null>(null);
  const latest = useRef<{ book: Book; theme: Theme } | null>(null);
  const running = useRef<Promise<boolean> | null>(null);

  const load = useCallback(async () => {
    try {
      // The document's revision is the one edits are based on.
      const [{ book, revision }, project] = await Promise.all([api.document(id), api.project(id)]);
      server.current = { book, theme: project.theme, revision };
      latest.current = { book, theme: project.theme };
      setHistory(startHistory(book));
      setTheme(project.theme);
      setStatus({ kind: "saved" });
      setLoadError(null);
    } catch (e) {
      setLoadError((e as Error).message);
    }
  }, [id]);
  useEffect(() => {
    void load();
  }, [load]);

  const book = history?.present ?? null;
  useEffect(() => {
    if (book && theme) latest.current = { book, theme };
  }, [book, theme]);
  useEffect(() => {
    if (book) document.title = `${book.metadata.title} · METABIBLOS`;
  }, [book]);

  /** Saves everything outstanding. Resolves to whether the server now has the latest state. */
  const save = useCallback(async (): Promise<boolean> => {
    if (running.current) await running.current;
    const work = async (): Promise<boolean> => {
      for (;;) {
        const base = server.current;
        const want = latest.current;
        if (!base || !want) return false;
        const newBook = want.book !== base.book;
        const newTheme = want.theme !== base.theme;
        if (!newBook && !newTheme) {
          setStatus({ kind: "saved" });
          return true;
        }
        const blocked = newBook ? problem(want.book) : null;
        if (blocked) {
          setStatus({ kind: "blocked", message: blocked });
          return false;
        }
        setStatus({ kind: "saving" });
        try {
          if (newBook) {
            const revision = await api.saveDocument(id, want.book, base.revision);
            server.current = { ...base, book: want.book, revision };
          } else {
            const revision = await api.saveTheme(id, want.theme, base.revision);
            server.current = { ...base, theme: want.theme, revision };
          }
        } catch (e) {
          const conflict = e instanceof ApiError && e.code === "STALE_REVISION";
          setStatus({ kind: conflict ? "conflict" : "failed", message: (e as Error).message });
          return false;
        }
      }
    };
    const run = work().finally(() => {
      running.current = null;
    });
    running.current = run;
    return run;
  }, [id]);

  const touch = useCallback(
    () => setStatus((s) => (s.kind === "conflict" ? s : { kind: "dirty" })),
    [],
  );
  const edit: Edit = useCallback(
    (change, key) => {
      setHistory((h) => (h ? record(h, change(h.present), key ?? null, Date.now()) : h));
      touch();
    },
    [touch],
  );
  const step = useCallback(
    (move: (h: History) => History) => {
      setHistory((h) => (h ? move(h) : h));
      touch();
    },
    [touch],
  );
  const changeTheme = useCallback(
    (next: Theme) => {
      setTheme(next);
      touch();
    },
    [touch],
  );

  // Autosave shortly after the last change.
  useEffect(() => {
    if (status.kind !== "dirty") return;
    const timer = setTimeout(() => void save(), 1200);
    return () => clearTimeout(timer);
  }, [status, book, theme, save]);

  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      const key = e.key.toLowerCase();
      if (key === "s") {
        e.preventDefault();
        void save();
      } else if (key === "z" || key === "y") {
        e.preventDefault();
        step(key === "y" || e.shiftKey ? redo : undo);
      }
    };
    const leave = (e: BeforeUnloadEvent) => {
      if (server.current?.book !== latest.current?.book || server.current?.theme !== latest.current?.theme)
        e.preventDefault();
    };
    addEventListener("keydown", keys);
    addEventListener("beforeunload", leave);
    return () => {
      removeEventListener("keydown", keys);
      removeEventListener("beforeunload", leave);
      // Moving to another screen keeps the page alive, so finish saving.
      void save();
    };
  }, [save, step]);

  const overwrite = async () => {
    try {
      const { revision } = await api.document(id);
      if (server.current) server.current = { ...server.current, revision };
      // Force a write even if only one of the two parts changed here.
      await save();
    } catch (e) {
      setStatus({ kind: "failed", message: (e as Error).message });
    }
  };

  if (loadError)
    return (
      <main className="centered">
        <div className="notice error" role="alert">
          <strong>This book could not be opened.</strong> {loadError}
        </div>
        <p>
          <a href="#/">Back to the library</a>
        </p>
      </main>
    );
  if (!history || !book || !theme)
    return (
      <main className="centered">
        <p role="status">Opening…</p>
      </main>
    );

  const tabs = [
    ["read", "Read"],
    ["edit", "Edit"],
    ["design", "Design"],
    ["export", "Export"],
  ] as const;
  const label = {
    saved: "All changes saved",
    dirty: "Unsaved changes",
    saving: "Saving…",
    blocked: "Not saved",
    failed: "Not saved",
    conflict: "Not saved",
  }[status.kind];

  return (
    <div className="workspace">
      <header className="topbar">
        <a href="#/" className="home">
          Library
        </a>
        <h1>{book.metadata.title || "Untitled"}</h1>
        <nav aria-label="Workspace">
          {tabs.map(([name, text]) => (
            <a key={name} href={`#/book/${id}/${name}`} aria-current={tab === name ? "page" : undefined}>
              {text}
            </a>
          ))}
        </nav>
        <div className="actions">
          <span role="status" className="status">
            {label}
          </span>
          <button type="button" onClick={() => step(undo)} disabled={!history.past.length}>
            Undo
          </button>
          <button type="button" onClick={() => step(redo)} disabled={!history.future.length}>
            Redo
          </button>
          <button type="button" onClick={() => void save()} disabled={status.kind === "saved" || status.kind === "saving"}>
            Save
          </button>
        </div>
      </header>
      {"message" in status && (
        <div className="notice error" role="alert">
          {status.message}{" "}
          {status.kind === "failed" && (
            <button type="button" onClick={() => void save()}>
              Try again
            </button>
          )}
          {status.kind === "conflict" && (
            <>
              <button type="button" onClick={() => void load()}>
                Load the newer version
              </button>{" "}
              <button type="button" onClick={() => void overwrite()}>
                Keep mine instead
              </button>
            </>
          )}
        </div>
      )}
      {tab === "read" ? (
        <Read id={id} theme={theme} save={save} />
      ) : tab === "design" ? (
        <Design id={id} theme={theme} onChange={changeTheme} save={save} />
      ) : tab === "export" ? (
        <ExportPanel id={id} theme={theme} save={save} />
      ) : (
        <Editor id={id} book={book} edit={edit} />
      )}
    </div>
  );
}
