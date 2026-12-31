import { useState } from "react";
import { api } from "./api.ts";
import type { Job, Theme } from "./types.ts";

export function ExportPanel({ id, theme, save }: { id: string; theme: Theme; save: () => Promise<boolean> }) {
  const [format, setFormat] = useState<"html" | "site">("html");
  const [job, setJob] = useState<Job | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const run = async () => {
    setBusy(true);
    setError(null);
    setJob(null);
    try {
      if (!(await save())) throw new Error("Your latest changes are not applied yet. Fix that first, then try again.");
      const done = await api.follow(await api.export(id, format), setJob);
      if (done.state !== "succeeded") setError(done.error?.message ?? "The export failed.");
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const file = job?.state === "succeeded" ? job.artifact : null;
  return (
    <main className="export">
      <h2>Download this book</h2>
      <fieldset disabled={busy}>
        <legend>Format</legend>
        <label className="check">
          <input type="radio" name="format" checked={format === "html"} onChange={() => setFormat("html")} />
          <span>
            <strong>Single HTML file</strong>
            <span className="quiet"> One file with images inside. Open it by double-clicking or send it by email.</span>
          </span>
        </label>
        <label className="check">
          <input type="radio" name="format" checked={format === "site"} onChange={() => setFormat("site")} />
          <span>
            <strong>Website (ZIP)</strong>
            <span className="quiet"> One page per chapter. Unzip it and open index.html, or upload it to any web host.</span>
          </span>
        </label>
      </fieldset>
      <p>
        Uses the {theme.name} theme. Contents, search and images work without a connection. The original source file is not
        included.
      </p>
      <p className="quiet">
        Nothing is kept after {api.place === "browser" ? "you close or reload this tab" : "Metabiblos stops"}, so download the book before you finish. Downloading does not publish
        anything. Before you share a book, make sure you have the right to distribute it.
      </p>
      <button type="button" className="primary" disabled={busy} onClick={() => void run()}>
        {busy ? "Preparing…" : "Prepare download"}
      </button>
      <div role="status">
        {file && (
          <p>
            Ready:{" "}
            <a href={api.downloadUrl(file.exportId)} download={file.filename}>
              Download {file.filename}
            </a>{" "}
            ({Math.max(1, Math.round(file.size / 1024))} KB)
          </p>
        )}
      </div>
      {error && (
        <div className="notice error" role="alert">
          {error}
        </div>
      )}
    </main>
  );
}
