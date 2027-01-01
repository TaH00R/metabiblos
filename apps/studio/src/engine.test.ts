import { afterEach, describe, expect, it, vi } from "vitest";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

/** An engine whose converter arrives when `arrive` is called, and the questions its workers got. */
async function slow() {
  let arrive = () => {};
  const asked: unknown[] = [];
  vi.stubGlobal("fetch", () => new Promise((done) => (arrive = () => done({ ok: true, arrayBuffer: async () => new ArrayBuffer(0) }))));
  vi.stubGlobal("WebAssembly", { compile: async () => ({}) });
  vi.stubGlobal(
    "Worker",
    class {
      addEventListener() {}
      terminate() {}
      postMessage(data: object) {
        if ("question" in data) asked.push(data.question);
      }
    },
  );
  const { Engine } = await import("./engine.ts");
  const settle = () => new Promise((done) => setTimeout(done, 10));
  return { engine: new Engine(), asked, arrive: async () => (arrive(), settle()) };
}

describe("the converter's worker", () => {
  it("can be stopped while the converter is still being downloaded", async () => {
    const { engine, asked, arrive } = await slow();
    const answer = engine.ask({ ask: "themes" });
    const ended = expect(answer).rejects.toMatchObject({ code: "CANCELED" });
    engine.stop();
    await ended;
    await arrive();
    expect(asked).toEqual([]);
  });

  it("gets the question once the converter is there", async () => {
    const { engine, asked, arrive } = await slow();
    void engine.ask({ ask: "themes" });
    await arrive();
    expect(asked).toEqual([{ ask: "themes" }]);
  });
});
