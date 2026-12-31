import { type RefObject, useEffect } from "react";
import { api } from "./api.ts";

/** The picture a book page asks for, or nothing if the message is something else. */
export function wanted(data: unknown): string | null {
  const { mbb, value } = (data ?? {}) as { mbb?: unknown; value?: unknown };
  return mbb === "picture" && typeof value === "string" && /^[\w-]{1,100}$/.test(value) ? value : null;
}

/**
 * Hands pictures to the sandboxed book page. It cannot load them itself: its requests carry no
 * session, and some browsers block them.
 */
export function usePictures(frame: RefObject<HTMLIFrameElement | null>, book: string) {
  useEffect(() => {
    const listen = (e: MessageEvent<unknown>) => {
      const page = frame.current?.contentWindow;
      const id = wanted(e.data);
      if (!id || !page || e.source !== page) return;
      void fetch(api.assetUrl(book, id))
        .then(async (response) => {
          if (!response.ok) return;
          const bytes = await response.arrayBuffer();
          page.postMessage({ picture: id, type: response.headers.get("content-type") ?? "", bytes }, "*", [bytes]);
        })
        .catch(() => undefined);
    };
    addEventListener("message", listen);
    return () => removeEventListener("message", listen);
  }, [frame, book]);
}
