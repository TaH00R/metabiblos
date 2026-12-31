import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, resolve } from "node:path";
import { AxeBuilder } from "@axe-core/playwright";
import { test as base, expect, type Page } from "@playwright/test";
import { BIN, fixture } from "./server.ts";

const DIST = resolve(import.meta.dirname, "../../web/dist");
const TYPES: Record<string, string> = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".txt": "text/plain" };

/** The built website on a plain file server, in a folder as on GitHub Pages. Collects what the page asks for. */
const test = base.extend<{ asked: string[] }>({
  asked: async ({ page }, use) => {
    const server = createServer((request, response) => {
      const name = (request.url ?? "").replace(/^\/books\//, "").replace(/\?.*/, "") || "index.html";
      const file = join(DIST, name);
      if (request.method !== "GET" || !file.startsWith(DIST) || !existsSync(file)) return void response.writeHead(404).end();
      response.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" }).end(readFileSync(file));
    });
    await new Promise<void>((ok) => server.listen(0, "127.0.0.1", ok));
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("no port");
    const home = `http://127.0.0.1:${address.port}/books/`;
    const asked: string[] = [];
    page.on("request", (r) => {
      if (/^(blob|data):/.test(r.url())) return;
      asked.push(r.method() === "GET" && r.url().startsWith(home) && !r.postData() ? r.url().slice(home.length) : `FOREIGN ${r.method()} ${r.url()}`);
    });
    const problems: string[] = [];
    page.on("pageerror", (e) => problems.push(e.message));
    page.on("console", (m) => {
      if (/Content.Security.Policy/i.test(m.text())) problems.push(m.text());
    });
    await page.goto(home);
    await use(asked);
    expect(problems).toEqual([]);
    // Books never leave the computer: only the site's own files are ever requested.
    const own = ["", "style.css", "app.js", "worker.js", "converter/metabiblos_web.js", "converter/metabiblos_web_bg.wasm", "reader.html"];
    expect(asked.filter((a) => !own.includes(a))).toEqual([]);
    server.close();
  },
});

const open = async (page: Page, name: string) => {
  await page.getByLabel("Choose a book").setInputFiles(fixture(name));
  await expect(page.getByRole("button", { name: "Download page" })).toBeVisible({ timeout: 20_000 });
};

const accessible = async (page: Page) => {
  const { violations } = await new AxeBuilder({ page }).exclude("iframe").analyze();
  expect(violations.map((v) => `${v.id}: ${v.nodes[0]?.html}`)).toEqual([]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
};

test("a book is converted, read and downloaded without leaving the computer", async ({ page, asked }) => {
  expect(asked.length).toBeGreaterThan(0);
  await accessible(page);
  // The converter is only loaded when a book is opened.
  expect(asked.some((a) => a.endsWith(".wasm"))).toBe(false);
  await open(page, "academic.pdf");
  await expect(page.getByRole("heading", { name: "Light and Sound" })).toBeVisible();
  const book = page.frameLocator("#reader");
  const picture = book.locator("figure img").first();
  await picture.scrollIntoViewIfNeeded();
  await expect.poll(() => picture.evaluate((i: HTMLImageElement) => (i.src.startsWith("blob:") ? i.naturalWidth : 0))).toBeGreaterThan(50);
  const color = () => book.locator("body").evaluate((b) => getComputedStyle(b).backgroundColor);
  const before = await color();
  await page.getByLabel("Theme").selectOption("slate");
  await expect.poll(color).not.toBe(before);
  await accessible(page);
  await page.setViewportSize({ width: 360, height: 740 });
  await accessible(page);

  for (const [button, name, start] of [["Download page", "light-and-sound.html", "<!DOCTYPE html>"], ["Download site (ZIP)", "light-and-sound.zip", "PK"]] as const) {
    const waiting = page.waitForEvent("download");
    await page.getByRole("button", { name: button }).click();
    const download = await waiting;
    expect(download.suggestedFilename()).toBe(name);
    expect(readFileSync(await download.path(), "latin1").startsWith(start)).toBe(true);
  }
  await page.getByRole("button", { name: "New book" }).click();
  await expect(page.getByLabel("Choose a book")).toBeFocused();
});

test("the book cannot reach the page around it", async ({ page, asked }) => {
  expect(asked.length).toBeGreaterThan(0);
  await open(page, "hostile.epub");
  const frame = page.frames().find((f) => f.url().endsWith("reader.html"));
  if (!frame) throw new Error("no book frame");
  await expect(frame.locator(".chapter").first()).toBeAttached();
  const reach = await frame.evaluate(() => {
    try {
      return String(parent.document.title);
    } catch {
      return "blocked";
    }
  });
  expect(reach).toBe("blocked");
  expect(await page.evaluate(() => "pwned" in window)).toBe(false);
});

test("files that cannot be converted say why, and another can follow", async ({ page, asked }) => {
  expect(asked.length).toBeGreaterThan(0);
  for (const [name, says] of [["bad-encrypted.pdf", /password|encrypt|protect/i], ["scan-only.pdf", /scan/i], ["bad-drm.epub", /protect|DRM/i]] as const) {
    await page.getByLabel("Choose a book").setInputFiles(fixture(name));
    await expect(page.getByRole("alert")).toHaveText(says, { timeout: 20_000 });
  }
  await open(page, "sample.txt");
});

test("the browser gives the same document as the command line", async ({ page, asked }, info) => {
  expect(asked.length).toBeGreaterThan(0);
  // Picture bytes may differ in the last bit of a color, so their hashes and sizes are left out.
  const plain = (text: string) => {
    const ids = new Map<string, string>();
    return text
      .replace(/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/g, (id) => ids.get(id) ?? (ids.set(id, `id${ids.size}`), `id${ids.size - 1}`))
      .replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "time")
      .replace(/[0-9a-f]{64}/g, "hash")
      .replace(/"size":\d+/g, '"size":0');
  };
  for (const name of ["academic.pdf", "textbook.pdf", "columns.pdf", "sample.epub", "sample.txt"]) {
    const bytes = [...readFileSync(fixture(name))];
    const here = await page.evaluate(
      ([bytes, name]) =>
        new Promise<string>((ok, fail) => {
          const worker = new Worker("worker.js", { type: "module" });
          worker.onmessage = ({ data }: MessageEvent<{ id?: number; value?: unknown; error?: { message: string } }>) => {
            if (data.error) fail(new Error(data.error.message));
            else if (data.id === 1) worker.postMessage({ id: 2, ask: "document" });
            else if (data.id === 2) ok(data.value as string);
          };
          worker.postMessage({ id: 1, ask: "convert", name, file: new File([new Uint8Array(bytes)], name) });
        }),
      [bytes, name] as const,
    );
    const project = info.outputPath(`${name}.mbb`);
    execFileSync(BIN, ["import", "--project", project, fixture(name)], { stdio: "ignore" });
    const there = execFileSync(BIN, ["inspect", project, "--json"], { encoding: "utf8", maxBuffer: 1 << 28 });
    expect(JSON.parse(plain(here)), name).toEqual(JSON.parse(plain(JSON.stringify(JSON.parse(there)))));
  }
});
