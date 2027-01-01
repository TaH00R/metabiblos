import { ApiError } from "./backend.ts";
import type { Question } from "./worker.ts";

/** Set by the website build to the folder of the compiled converter. */
const FOLDER = (import.meta.env.VITE_CONVERTER as string | undefined) ?? "converter";
const at = (name: string) => new URL(`${FOLDER}/${name}`, document.baseURI).href;

let compiled: Promise<WebAssembly.Module> | null = null;

/** Downloads the converter once, when a book is first opened. */
function converter(): Promise<WebAssembly.Module> {
  compiled ??= (async () => {
    const response = await fetch(at("metabiblos_web_bg.wasm"));
    if (!response.ok) throw new Error(`status ${response.status}`);
    return WebAssembly.compile(await response.arrayBuffer());
  })().catch(() => {
    compiled = null;
    throw new ApiError(0, "OFFLINE", "The converter could not be loaded. Check your connection, then try again.");
  });
  return compiled;
}

type Answer =
  | { id: number; value: unknown }
  | { id: number; phase: string; fraction: number }
  | { id: number; error: { code: string; message: string }; broken: boolean };

interface Waiting {
  done: (value: unknown) => void;
  fail: (e: Error) => void;
  progress?: (phase: string, fraction: number) => void;
}

/** One Web Worker with the converter. A new one starts by itself after a crash. */
export class Engine {
  #worker: Worker | null = null;
  #waiting = new Map<number, Waiting>();
  #count = 0;

  ask<T>(question: Question, progress?: (phase: string, fraction: number) => void): Promise<T> {
    return new Promise<T>((done, fail) => {
      const id = ++this.#count;
      // Waiting begins before the converter is there, so that `stop` ends this as well.
      this.#waiting.set(id, { done: done as (value: unknown) => void, fail, ...(progress ? { progress } : {}) });
      converter()
        .then((module) => {
          if (this.#waiting.has(id)) (this.#worker ?? this.#start(module)).postMessage({ id, question });
        })
        .catch((e: unknown) => {
          this.#waiting.delete(id);
          fail(e as Error);
        });
    });
  }

  /** Ends the work and frees its memory. */
  stop(reason = new ApiError(0, "CANCELED", "The work was canceled.")) {
    this.#worker?.terminate();
    this.#worker = null;
    const waiting = [...this.#waiting.values()];
    this.#waiting.clear();
    for (const { fail } of waiting) fail(reason);
  }

  #start(module: WebAssembly.Module): Worker {
    const worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
    this.#worker = worker;
    const broken = () =>
      this.stop(new ApiError(0, "WORKER_CRASHED", "The converter stopped. The browser may not have enough memory for this book."));
    worker.addEventListener("error", broken);
    worker.addEventListener("message", ({ data }: MessageEvent<Answer>) => {
      const waiting = this.#waiting.get(data.id);
      if ("phase" in data) return waiting?.progress?.(data.phase, data.fraction);
      this.#waiting.delete(data.id);
      if ("value" in data) return waiting?.done(data.value);
      waiting?.fail(new ApiError(422, data.error.code, data.error.message));
      // After a panic the converter's memory cannot be trusted.
      if (data.broken) broken();
    });
    worker.postMessage({ script: at("metabiblos_web.js"), module });
    return worker;
  }
}
