import { useEffect, useRef, useState } from "react";
import { api } from "./api.ts";
import logo from "./logo.svg";
import type { Job } from "./types.ts";

const PHASES: Record<string, string> = {
  queued: "Waiting for a free worker",
  starting: "Starting",
  probe: "Checking the file",
  open: "Opening the book",
  parse: "Reading chapters",
  extract: "Extracting text from pages",
  reconstruct: "Rebuilding structure",
  pictures: "Cutting out pictures and formulas",
  validate: "Checking the result",
};

type Upload =
  | { state: "idle" }
  | { state: "busy"; file: File; phase: string; progress: number }
  | { state: "failed"; file: File; message: string };

const size = (bytes: number) =>
  bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;

const here = api.place === "browser";

export function Home() {
  const [upload, setUpload] = useState<Upload>({ state: "idle" });
  const [dragging, setDragging] = useState(false);
  const [open, setOpen] = useState<{ id: string; title: string }[]>([]);
  const picker = useRef<HTMLInputElement>(null);
  const abort = useRef<AbortController | null>(null);
  // Not part of the state: a click may come before the next time the screen is drawn.
  const job = useRef<string | null>(null);

  useEffect(() => {
    document.title = "Metabiblos";
    // Converting works without this list, so a failure is not worth a message.
    api.open().then(setOpen, () => undefined);
  }, []);

  const start = async (file: File) => {
    const controller = new AbortController();
    abort.current = controller;
    job.current = null;
    setUpload({ state: "busy", file, phase: here ? "Loading the converter" : "Uploading", progress: 0 });
    try {
      const id = await api.upload(file, controller.signal);
      job.current = id;
      const ended = await api.follow(id, (j: Job) =>
        setUpload({ state: "busy", file, phase: PHASES[j.phase] ?? j.phase, progress: j.progress }),
      );
      if (ended.state === "succeeded" && ended.projectId) {
        location.hash = `#/book/${ended.projectId}/edit`;
        return;
      }
      if (ended.state === "canceled") setUpload({ state: "idle" });
      else setUpload({ state: "failed", file, message: ended.error?.message ?? "The conversion failed." });
    } catch (e) {
      if (controller.signal.aborted) setUpload({ state: "idle" });
      else setUpload({ state: "failed", file, message: (e as Error).message });
    }
  };

  const cancel = () => {
    if (upload.state !== "busy") return;
    if (job.current) void api.cancel(job.current).catch(() => undefined);
    else abort.current?.abort();
  };

  return (
    <div className="home-screen">
      <header className="masthead">
        <img src={logo} alt="" width="64" height="64" />
        <div>
          <h1>Metabiblos</h1>
          <p>Any book. Your design. The web.</p>
        </div>
      </header>
      <main>
        <section
          className={dragging ? "drop over" : "drop"}
          aria-label="Convert a book"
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
              <progress max={1} value={upload.progress} aria-label="Conversion progress" />
              <button type="button" onClick={cancel}>
                Cancel
              </button>
            </div>
          ) : (
            <>
              {upload.state === "failed" && (
                <div className="notice error" role="alert">
                  <strong>{upload.file.name} was not converted.</strong> {upload.message}{" "}
                  <button type="button" onClick={() => void start(upload.file)}>
                    Try again
                  </button>
                </div>
              )}
              <button type="button" className="primary" onClick={() => picker.current?.click()}>
                Convert a book
              </button>
              <p>
                or drop a file here. EPUB, Markdown, plain text, or PDF with selectable text, up to {api.megabytes} MB.
              </p>
              <p>
                Check the result, change its look, then download it as a web page. Files stay on this computer
                {here ? ": this page does the work itself and uploads nothing" : ""}, and nothing is kept after{" "}
                {here ? "you close or reload this tab" : "Metabiblos stops"}. Convert only books you have the right to use.
              </p>
            </>
          )}
        </section>
        {open.length > 0 && (
          <section aria-labelledby="open-books">
            <h2 id="open-books">Open now</h2>
            <p className="quiet">These stay open until {here ? "you close or reload this tab" : "Metabiblos stops"}.</p>
            <ul className="open-books">
              {open.map((b) => (
                <li key={b.id}>
                  <a href={`#/book/${b.id}/edit`}>{b.title || "Untitled"}</a>
                </li>
              ))}
            </ul>
          </section>
        )}
      </main>
      {here && (
        <footer className="quiet">
          <a href="https://github.com/TaH00R/metabiblos" rel="noreferrer">
            Source code
          </a>{" "}
          · <a href="licenses.txt">Licenses</a>
        </footer>
      )}
    </div>
  );
}
