// Runs the converter away from the page, so that the page stays responsive and can end the work.
import type { Book, Theme } from "./types.ts";

export type Question =
  | { ask: "convert"; file: Blob; name: string }
  | { ask: "check"; book?: Book; theme?: Theme }
  | { ask: "themes" }
  | { ask: "page"; book: Book; theme: Theme }
  | { ask: "style"; theme: Theme }
  | { ask: "download"; book: Book; theme: Theme; format: "html" | "site"; pictures: Map<string, Blob> };

export interface Converted {
  book: Book;
  pictures: Map<string, Blob>;
}

export interface Made {
  name: string;
  file: Blob;
}

/** What `wasm-bindgen` makes of `apps/web/src/lib.rs`. */
interface Converter {
  default: (options: { module_or_path: WebAssembly.Module }) => Promise<unknown>;
  Converted: new (bytes: Uint8Array, name: string, progress: (phase: string, fraction: number) => void) => {
    document: () => string;
    take_picture: (id: string) => Uint8Array<ArrayBuffer> | undefined;
    free: () => void;
  };
  Download: new (document: string, theme: string, format: string, picture: (id: string) => Uint8Array | undefined) => {
    name: () => string;
    take_bytes: () => Uint8Array<ArrayBuffer>;
    free: () => void;
  };
  theme_list: () => string;
  check_document: (document: string) => void;
  check_theme: (theme: string) => void;
  page: (document: string, theme: string) => string;
  page_style: (theme: string) => string;
}

type Request = { script: string; module: WebAssembly.Module } | { id: number; question: Question };

let ready: Promise<Converter> | null = null;

async function load(script: string, module: WebAssembly.Module): Promise<Converter> {
  const converter = (await import(/* @vite-ignore */ script)) as Converter;
  await converter.default({ module_or_path: module });
  return converter;
}

async function answer(c: Converter, q: Question, progress: (phase: string, fraction: number) => void): Promise<unknown> {
  switch (q.ask) {
    case "convert": {
      const made = new c.Converted(new Uint8Array(await q.file.arrayBuffer()), q.name, progress);
      const book = JSON.parse(made.document()) as Book;
      const pictures = new Map<string, Blob>();
      for (const { id, mime } of book.assets) {
        const bytes = made.take_picture(id);
        if (bytes) pictures.set(id, new Blob([bytes], { type: mime }));
      }
      made.free();
      return { book, pictures } satisfies Converted;
    }
    case "check":
      if (q.book) c.check_document(JSON.stringify(q.book));
      if (q.theme) c.check_theme(JSON.stringify(q.theme));
      return null;
    case "themes":
      return JSON.parse(c.theme_list()) as unknown;
    case "page":
      return c.page(JSON.stringify(q.book), JSON.stringify(q.theme));
    case "style":
      return JSON.parse(c.page_style(JSON.stringify(q.theme))) as unknown;
    case "download": {
      const bytes = new Map<string, Uint8Array>();
      for (const [id, blob] of q.pictures) bytes.set(id, new Uint8Array(await blob.arrayBuffer()));
      const made = new c.Download(JSON.stringify(q.book), JSON.stringify(q.theme), q.format, (id) => bytes.get(id));
      // Never text/html: opened in a tab, it would run on the Studio's origin.
      const file = new Blob([made.take_bytes()], { type: "application/octet-stream" });
      const name = made.name();
      made.free();
      return { name, file } satisfies Made;
    }
  }
}

addEventListener("message", ({ data }: MessageEvent<Request>) => {
  if ("script" in data) {
    ready = load(data.script, data.module);
    ready.catch(() => undefined);
    return;
  }
  const { id, question } = data;
  void (async () => {
    try {
      if (!ready) throw new Error("not started");
      const value = await answer(await ready, question, (phase, fraction) => postMessage({ id, phase, fraction }));
      postMessage({ id, value });
    } catch (e) {
      // The converter's own errors are JSON. Anything else is a crash.
      const known = typeof e === "string";
      const error = known
        ? (JSON.parse(e) as unknown)
        : { code: "WORKER_CRASHED", message: "The converter stopped on something in this file, or ran out of memory." };
      postMessage({ id, error, broken: !known });
    }
  })();
});
