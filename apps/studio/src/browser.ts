import { type Api, ApiError } from "./backend.ts";
import { Engine } from "./engine.ts";
import type { Book, Job, Theme } from "./types.ts";
import type { Converted, Made } from "./worker.ts";

/** Opening more closes the one unused for longest. */
const KEEP_BOOKS = 5;
const KEEP_DOWNLOADS = 5;
const MEGABYTES = 200;

interface Open {
  book: Book;
  theme: Theme;
  revision: string;
  pictures: Map<string, Blob>;
  used: number;
  /** Changed since the last download. */
  changed: boolean;
}

interface Running {
  job: Job;
  tell: Set<(job: Job) => void>;
  stop: () => void;
}

// Everything lives in this tab's memory and goes with it.
const books = new Map<string, Open>();
const jobs = new Map<string, Running>();
const downloads = new Map<string, string>();
const engine = new Engine();
let uses = 0;

function get(id: string): Open {
  const open = books.get(id);
  if (!open)
    throw new ApiError(
      404,
      "BOOK_CLOSED",
      "This book is no longer open. Books stay open until this tab is closed or reloaded. Convert the file again.",
    );
  open.used = ++uses;
  return open;
}

let list: Promise<{ default: Theme; themes: Theme[] }> | null = null;
const themes = () =>
  (list ??= engine.ask<{ default: Theme; themes: Theme[] }>({ ask: "themes" }).catch((e: unknown) => {
    list = null;
    throw e;
  }));

function start(projectId: string | null, stop: () => void, work: (update: (change: Partial<Job>) => void) => Promise<Partial<Job>>): string {
  const id = crypto.randomUUID();
  const job: Job = { id, state: "running", phase: "starting", progress: 0, projectId, diagnostics: [], artifact: null, error: null };
  const running: Running = { job, tell: new Set(), stop };
  jobs.set(id, running);
  const update = (change: Partial<Job>) => {
    running.job = { ...running.job, ...change };
    for (const tell of running.tell) tell(running.job);
  };
  work(update).then(
    (result) => update({ state: "succeeded", phase: "done", progress: 1, ...result }),
    (e: unknown) => {
      const { code, message } = e instanceof ApiError ? e : { code: "INTERNAL", message: "Something went wrong in this page." };
      update({ state: code === "CANCELED" ? "canceled" : "failed", phase: "stopped", error: { code, message } });
    },
  );
  return id;
}

function add({ book, pictures }: Converted, theme: Theme) {
  books.set(book.id, { book, theme, pictures, revision: crypto.randomUUID(), used: ++uses, changed: false });
  while (books.size > KEEP_BOOKS) {
    // Edits that were never downloaded are the last to go.
    const [oldest] = [...books].sort(([, a], [, b]) => Number(a.changed) - Number(b.changed) || a.used - b.used);
    if (!oldest) break;
    books.delete(oldest[0]);
  }
}

function expect(open: Open, revision: string) {
  if (open.revision !== revision) throw new ApiError(412, "STALE_REVISION", "The book was changed elsewhere since it was loaded.");
}

function changed(open: Open): string {
  open.changed = true;
  open.revision = crypto.randomUUID();
  return open.revision;
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

addEventListener("beforeunload", (e) => {
  if ([...books.values()].some((b) => b.changed)) e.preventDefault();
});

let pages = 0;

export const api: Api = {
  place: "browser",
  megabytes: MEGABYTES,
  open: () =>
    Promise.resolve(
      [...books].sort(([, a], [, b]) => b.used - a.used).map(([id, { book }]) => ({ id, title: book.metadata.title })),
    ),
  async project(id) {
    const { book, revision, theme } = get(id);
    return { id, title: book.metadata.title, revision, theme };
  },
  async document(id) {
    const { book, revision } = get(id);
    return { book, revision };
  },
  async saveDocument(id, book, revision) {
    expect(get(id), revision);
    await engine.ask({ ask: "check", book });
    const open = get(id);
    // Checked again: the book may have changed while this waited.
    expect(open, revision);
    if (book.id !== open.book.id || !same(book.sources, open.book.sources) || !same(book.assets, open.book.assets))
      throw new ApiError(422, "INVALID_MODEL", "The book's identity, sources and images cannot be changed by an edit.");
    open.book = book;
    return changed(open);
  },
  async saveTheme(id, theme, revision) {
    expect(get(id), revision);
    await engine.ask({ ask: "check", theme });
    const open = get(id);
    expect(open, revision);
    open.theme = theme;
    return changed(open);
  },
  themes: async () => (await themes()).themes,
  async preview(id, theme) {
    const page = await engine.ask<string>({ ask: "page", book: get(id).book, theme });
    return { url: `reader/?${++pages}`, page };
  },
  previewStyle: (_, theme) => engine.ask({ ask: "style", theme }),
  async picture(project, asset) {
    const blob = get(project).pictures.get(asset);
    if (!blob) throw new ApiError(404, "NOT_FOUND", "There is no such picture.");
    return blob;
  },
  async upload(file) {
    if (file.size > MEGABYTES * 1024 * 1024)
      throw new ApiError(413, "INPUT_TOO_LARGE", `The file is larger than the ${MEGABYTES} MB limit.`);
    // A worker of its own, so that it can be stopped and gives its memory back at the end.
    const own = new Engine();
    return start(null, () => own.stop(), async (update) => {
      try {
        const made = await own.ask<Converted>({ ask: "convert", file, name: file.name }, (phase, progress) => update({ phase, progress }));
        add(made, (await themes()).default);
        return { projectId: made.book.id, diagnostics: made.book.diagnostics };
      } finally {
        own.stop();
      }
    });
  },
  async export(id, format) {
    const { book, theme, pictures, revision } = get(id);
    return start(id, () => undefined, async (update) => {
      update({ phase: "render", progress: 0.2 });
      const { name, file } = await engine.ask<Made>({ ask: "download", book, theme, format, pictures });
      const exportId = crypto.randomUUID();
      downloads.set(exportId, URL.createObjectURL(file));
      for (const [old, url] of [...downloads].slice(0, -KEEP_DOWNLOADS)) {
        URL.revokeObjectURL(url);
        downloads.delete(old);
      }
      const open = books.get(id);
      if (open?.revision === revision) open.changed = false;
      return { artifact: { exportId, filename: name, size: file.size } };
    });
  },
  async cancel(id) {
    jobs.get(id)?.stop();
  },
  downloadUrl: (id) => downloads.get(id) ?? "",
  follow: (id, onUpdate) =>
    new Promise((done, fail) => {
      const running = jobs.get(id);
      if (!running) return fail(new ApiError(404, "NOT_FOUND", "There is no such job."));
      const tell = (job: Job) => {
        onUpdate(job);
        if (job.state === "queued" || job.state === "running") return;
        jobs.delete(id);
        done(job);
      };
      running.tell.add(tell);
      tell(running.job);
    }),
};
