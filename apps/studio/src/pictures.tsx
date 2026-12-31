import { type RefObject, useEffect, useRef, useState } from "react";
import { api, type Preview } from "./api.ts";

/** The picture a book page asks for, or nothing if the message is something else. */
export function wanted(data: unknown): string | null {
  const { mbb, value } = (data ?? {}) as { mbb?: unknown; value?: unknown };
  return mbb === "picture" && typeof value === "string" && /^[\w-]{1,100}$/.test(value) ? value : null;
}

/**
 * Serves the sandboxed book page: its text if the frame starts empty, and its pictures. It cannot
 * load them itself: its requests carry no session, and some browsers block them.
 */
export function useBookPage(frame: RefObject<HTMLIFrameElement | null>, book: string, view: Preview | null) {
  useEffect(() => {
    const listen = (e: MessageEvent<unknown>) => {
      const page = frame.current?.contentWindow;
      if (!page || e.source !== page) return;
      // The sandboxed page has no origin to name.
      if ((e.data as { mbb?: unknown } | null)?.mbb === "empty" && view?.page !== undefined) {
        page.postMessage({ page: view.page }, "*");
        return;
      }
      const id = wanted(e.data);
      if (!id) return;
      void api
        .picture(book, id)
        .then(async (blob) => {
          const bytes = await blob.arrayBuffer();
          page.postMessage({ picture: id, type: blob.type, bytes }, "*", [bytes]);
        })
        .catch(() => undefined);
    };
    addEventListener("message", listen);
    return () => removeEventListener("message", listen);
  }, [frame, book, view]);
}

/** A picture of the book, loaded when it comes near the screen. */
export function Picture({ project, asset, alt }: { project: string; asset: string; alt: string }) {
  const image = useRef<HTMLImageElement>(null);
  const [url, setUrl] = useState<string>();
  useEffect(() => {
    if (!image.current) return;
    let made: string | null = null;
    let gone = false;
    const near = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        near.disconnect();
        api.picture(project, asset).then(
          (blob) => {
            if (gone) return;
            made = URL.createObjectURL(blob);
            setUrl(made);
          },
          () => undefined,
        );
      },
      { rootMargin: "1200px" },
    );
    near.observe(image.current);
    return () => {
      gone = true;
      near.disconnect();
      if (made) URL.revokeObjectURL(made);
    };
  }, [project, asset]);
  return <img ref={image} src={url} alt={alt} />;
}
