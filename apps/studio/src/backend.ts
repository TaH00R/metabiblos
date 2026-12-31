import type { Book, Job, Theme } from "./types.ts";

export class ApiError extends Error {
  readonly code: string;
  readonly status: number;
  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

export interface PreviewStyle {
  css: string;
  bodyClass: string;
}

/** The address of a book page. With `page`, the frame there is empty and is handed this HTML. */
export interface Preview {
  url: string;
  page?: string;
}

/**
 * What the screens need. `server.ts` asks the local METABIBLOS program; `browser.ts` does the work
 * in this tab. The build chooses one.
 */
export interface Api {
  /** Where books are converted and kept while open. */
  place: "server" | "browser";
  /** Largest file taken, in megabytes. */
  megabytes: number;
  /** The books open right now, the last used first. */
  open: () => Promise<{ id: string; title: string }[]>;
  project: (id: string) => Promise<{ id: string; title: string; revision: string; theme: Theme }>;
  document: (id: string) => Promise<{ book: Book; revision: string }>;
  /** Saving returns the new revision. It fails with STALE_REVISION if `revision` is not the current one. */
  saveDocument: (id: string, book: Book, revision: string) => Promise<string>;
  saveTheme: (id: string, theme: Theme, revision: string) => Promise<string>;
  themes: () => Promise<Theme[]>;
  preview: (id: string, theme: Theme) => Promise<Preview>;
  /** The theme alone, for a preview that is already open. */
  previewStyle: (id: string, theme: Theme, signal: AbortSignal) => Promise<PreviewStyle>;
  picture: (project: string, asset: string) => Promise<Blob>;
  /** Starts converting a file and returns the job's ID. */
  upload: (file: File, signal: AbortSignal) => Promise<string>;
  /** Starts making a download and returns the job's ID. */
  export: (id: string, format: "html" | "site") => Promise<string>;
  cancel: (job: string) => Promise<unknown>;
  downloadUrl: (exportId: string) => string;
  /** Reports a job's progress until it ends. */
  follow: (id: string, onUpdate: (job: Job) => void) => Promise<Job>;
}
