import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError, api } from "./api.ts";
import type { Job, ProjectSummary } from "./types.ts";

const PHASES: Record<string, string> = {
  queued: "Waiting for a free worker",
  starting: "Starting",
  probe: "Checking the file",
  open: "Opening the book",
  parse: "Reading chapters",
  extract: "Extracting text from pages",
  reconstruct: "Rebuilding structure",
  validate: "Checking the result",
  save: "Saving the project",
};

type Upload =
  | { state: "idle" }
  | { state: "busy"; file: File; phase: string; progress: number; job: string | null }
  | { state: "failed"; file: File; message: string };

const size = (bytes: number) =>
  bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;

export function Library() {
  const [projects, setProjects] = useState<ProjectSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [upload, setUpload] = useState<Upload>({ state: "idle" });
  const [dragging, setDragging] = useState(false);
  const [doomed, setDoomed] = useState<ProjectSummary | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  const abort = useRef<AbortController | null>(null);

  const refresh = useCallback(async () => {
    try {
      setProjects(await api.projects());
      setError(null);
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);
  useEffect(() => {
    document.title = "Library · METABIBLOS";
    void refresh();
  }, [refresh]);

  const start = async (file: File) => {
    const controller = new AbortController();
    abort.current = controller;
    setUpload({ state: "busy", file, phase: "Uploading", progress: 0, job: null });
    try {
      const id = await api.upload(file, controller.signal);
      const job = await api.follow(id, (j: Job) =>
        setUpload({ state: "busy", file, phase: PHASES[j.phase] ?? j.phase, progress: j.progress, job: id }),
      );
      if (job.state === "succeeded" && job.projectId) {
        location.hash = `#/book/${job.projectId}/edit`;
        return;
      }
      if (job.state === "canceled") setUpload({ state: "idle" });
      else setUpload({ state: "failed", file, message: job.error?.message ?? "The import failed." });
    } catch (e) {
      if (controller.signal.aborted) setUpload({ state: "idle" });
      else setUpload({ state: "failed", file, message: (e as Error).message });
    }
  };

  const cancel = () => {
    if (upload.state !== "busy") return;
    if (upload.job) void api.cancel(upload.job).catch(() => undefined);
    else abort.current?.abort();
  };

  const remove = async (project: ProjectSummary) => {
    setDoomed(null);
    try {
      await api.remove(project.id);
    } catch (e) {
      if (!(e instanceof ApiError && e.status === 404)) setError((e as Error).message);
    }
    await refresh();
  };

  const needle = query.trim().toLowerCase();
  const shown = projects?.filter((p) => `${p.title} ${p.authors}`.toLowerCase().includes(needle));

  return (
    <div className="library">
      <header className="masthead">
        <h1>METABIBLOS</h1>
        <p>Any book. Your design. The web.</p>
      </header>
      <main>
        <section
          className={dragging ? "drop over" : "drop"}
          aria-label="Import a book"
          onDragOver={(e) => {
            e.preventDefault();
            setDragging(true);
          }}
          onDragLeave={() => setDragging(false)}
          onDrop={(e) => {
            e.preventDefault();
            setDragging(false);
            const file = e.dataTransfer.files[0];
            if (file && upload.state !== "busy") void start(file);
          }}
        >
          <input
            ref={picker}
            type="file"
            aria-label="Book file"
            accept=".epub,.md,.markdown,.txt,.pdf"
            hidden
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = "";
              if (file) void start(file);
            }}
          />
          {upload.state === "busy" ? (
            <div className="progress">
              <p role="status">
                <strong>{upload.file.name}</strong> ({size(upload.file.size)}): {upload.phase}
              </p>
              <progress max={1} value={upload.progress} aria-label="Import progress" />
              <button type="button" onClick={cancel}>
                Cancel
              </button>
            </div>
          ) : (
            <>
              {upload.state === "failed" && (
                <div className="notice error" role="alert">
                  <strong>{upload.file.name} was not imported.</strong> {upload.message}{" "}
                  <button type="button" onClick={() => void start(upload.file)}>
                    Try again
                  </button>
                </div>
              )}
              <button type="button" className="primary" onClick={() => picker.current?.click()}>
                Import a book
              </button>
              <p>
                or drop a file here. EPUB, Markdown, plain text, or PDF with selectable text, up to 50 MB. Files stay on
                this computer. Import only books you have the right to use.
              </p>
            </>
          )}
        </section>
        {error && (
          <div className="notice error" role="alert">
            {error}{" "}
            <button type="button" onClick={() => void refresh()}>
              Reload
            </button>
          </div>
        )}
        <section aria-labelledby="books">
          <div className="row">
            <h2 id="books">Your books</h2>
            {!!projects?.length && (
              <input
                type="search"
                aria-label="Filter books"
                placeholder="Filter by title or author"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
            )}
          </div>
          {!projects && !error && <p role="status">Loading…</p>}
          {projects?.length === 0 && <p className="quiet">No books yet. Import one to start.</p>}
          {!!projects?.length && !shown?.length && <p className="quiet">No book matches “{query}”.</p>}
          <ul className="books">
            {shown?.map((p) => (
              <li key={p.id}>
                <a href={`#/book/${p.id}/edit`}>
                  <span className="book-title">{p.title}</span>
                  <span className="quiet">
                    {[p.authors, `${p.chapters} ${p.chapters === 1 ? "chapter" : "chapters"}`, p.sourceKind]
                      .filter(Boolean)
                      .join(" · ")}
                  </span>
                  <span className="quiet">
                    Changed {new Date(p.updatedAt).toLocaleString()}
                    {p.warnings > 0 && ` · ${p.warnings} ${p.warnings === 1 ? "warning" : "warnings"} from import`}
                  </span>
                </a>
                <a className="read-link" href={`#/book/${p.id}/read`} aria-label={`Read ${p.title}`}>
                  Read
                </a>
                <button type="button" aria-label={`Delete ${p.title}`} onClick={() => setDoomed(p)}>
                  Delete
                </button>
              </li>
            ))}
          </ul>
        </section>
      </main>
      {doomed && (
        <Confirm
          title={`Delete “${doomed.title}”?`}
          text="This removes the project, its edits and the stored copy of the source file. It cannot be undone."
          action="Delete book"
          onConfirm={() => void remove(doomed)}
          onCancel={() => setDoomed(null)}
        />
      )}
    </div>
  );
}

export function Confirm(props: {
  title: string;
  text: string;
  action: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  return (
    <dialog ref={dialog} aria-labelledby="confirm-title" onClose={props.onCancel}>
      <h2 id="confirm-title">{props.title}</h2>
      <p>{props.text}</p>
      <div className="row end">
        <button type="button" onClick={props.onCancel}>
          Cancel
        </button>
        <button type="button" className="primary" onClick={props.onConfirm}>
          {props.action}
        </button>
      </div>
    </dialog>
  );
}
