import { type ChildProcess, spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";
import { AxeBuilder } from "@axe-core/playwright";
import { test as base, expect, type Page } from "@playwright/test";

const ROOT = resolve(import.meta.dirname, "../../..");
export const BIN = join(ROOT, "target/debug/metabiblos");
export const fixture = (name: string) => join(ROOT, "fixtures", name);

export interface Studio {
  url: string;
  /** Whether this is the website, where the tab does the server's work and forgets everything on a reload. */
  web: boolean;
  /** Starts the page anew with the book still open. */
  reopen: () => Promise<void>;
  /** Loses every open book: the server restarts, or the tab reloads. */
  restart: () => Promise<void>;
}

export const DIST = join(ROOT, "apps/web/dist");
const TYPES: Record<string, string> = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".wasm": "application/wasm", ".txt": "text/plain" };

/** The headers of `_headers` for one path, as Cloudflare Pages reads that file. */
function hosted(path: string): Record<string, string> {
  const out: Record<string, string> = {};
  let on = false;
  for (const line of readFileSync(join(DIST, "_headers"), "utf8").split("\n")) {
    if (line.startsWith("/")) on = line.endsWith("*") ? path.startsWith(line.slice(0, -1)) : path === line;
    const [, name, value] = /^ +([\w-]+): (.+)$/.exec(line) ?? [];
    if (on && name && value) out[name] = value;
  }
  return out;
}

/** The built website on a plain file server, in a folder as on GitHub Pages. */
async function host(headers: boolean): Promise<{ url: string; stop: () => void }> {
  const server = createServer((request, response) => {
    const path = (request.url ?? "").replace(/\?.*/, "").replace(/^\/books/, "");
    const file = join(DIST, path.endsWith("/") ? `${path}index.html` : path);
    if (request.method !== "GET" || !file.startsWith(DIST) || !existsSync(file)) return void response.writeHead(404).end();
    response
      .writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream", ...(headers ? hosted(path) : {}) })
      .end(readFileSync(file));
  });
  await new Promise<void>((ok) => server.listen(0, "127.0.0.1", ok));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("no port");
  return { url: `http://127.0.0.1:${address.port}/books/`, stop: () => void server.close() };
}

async function launch(temp: string): Promise<{ child: ChildProcess; url: string }> {
  const child = spawn(BIN, ["serve", "--bind", "127.0.0.1:0"], {
    env: { ...process.env, TMPDIR: temp, TMP: temp, TEMP: temp, METABIBLOS_STUDIO_DIR: join(ROOT, "apps/studio/dist") },
    stdio: ["ignore", "pipe", "ignore"],
  });
  const url = await new Promise<string>((ok, fail) => {
    let text = "";
    child.stdout?.on("data", (d: Buffer) => {
      text += d.toString();
      const found = /http:\S+/.exec(text);
      if (found) ok(found[0]);
    });
    child.on("exit", () => fail(new Error("server exited")));
  });
  return { child, url };
}

const stop = (child: ChildProcess) =>
  new Promise<void>((done) => {
    child.on("exit", () => done());
    child.kill("SIGINT");
  });

export const test = base.extend<{ studio: Studio; tmp: string; web: "no" | "plain" | "headers" }>({
  /** Set per project: the local Studio, or the website on a host that ignores or applies `_headers`. */
  web: ["no", { option: true }],
  // eslint-disable-next-line no-empty-pattern
  tmp: async ({}, use) => {
    const dir = mkdtempSync(join(tmpdir(), "mbb-e2e-"));
    await use(dir);
    rmSync(dir, { recursive: true, force: true });
  },
  studio: async ({ page, tmp, web }, use) => {
    const problems: string[] = [];
    page.on("pageerror", (e) => problems.push(e.message));
    page.on("console", (m) => {
      if (/Content.Security.Policy/i.test(m.text())) problems.push(m.text());
    });
    if (web !== "no") {
      const site = await host(web === "headers");
      // Books never leave the computer: nothing but the site's own files is ever requested.
      const foreign: string[] = [];
      page.on("request", (r) => {
        if (/^(blob|data):/.test(r.url())) return;
        const own = r.method() === "GET" && r.postData() === null && /^(|index\.html|reader\/\?\d+|assets\/[\w./-]+)$/.test(r.url().replace(site.url, "").replace(/#.*/, ""));
        if (!r.url().startsWith(site.url) || !own) foreign.push(`${r.method()} ${r.url()}`);
      });
      // Reloading with changes asks first.
      page.on("dialog", (d) => void d.accept());
      await page.goto(site.url);
      await use({
        url: site.url,
        web: true,
        reopen: async () => {
          const [, id, tab] = /^#\/book\/([\w-]+)\/(\w+)$/.exec(new URL(page.url()).hash) ?? [];
          await page.getByRole("link", { name: "New book" }).click();
          await page.locator(`a[href="#/book/${id}/edit"]`).click();
          await page.getByRole("navigation").getByRole("link", { name: { read: "Read", design: "Design" }[tab ?? ""] ?? "Edit", exact: true }).click();
        },
        restart: async () => {
          await page.goto("about:blank");
          await page.goto(site.url);
        },
      });
      site.stop();
      expect(foreign, "requests that are not for the site's own files").toEqual([]);
      expect(problems, "page errors and policy violations").toEqual([]);
      return;
    }
    let running = await launch(tmp);
    await page.goto(running.url);
    const studio: Studio = {
      url: running.url,
      web: false,
      reopen: async () => void (await page.reload()),
      restart: async () => {
        await stop(running.child);
        running = await launch(tmp);
        studio.url = running.url;
        await page.goto(running.url);
      },
    };
    await use(studio);
    await stop(running.child);
    expect(problems, "page errors and policy violations").toEqual([]);
  },
});

export async function importBook(page: Page, name: string) {
  await page.getByLabel("Book file").setInputFiles(fixture(name));
  await expect(page.getByRole("textbox", { name: "Chapter title" })).toBeVisible();
}

export async function expectAccessible(page: Page) {
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
  const serious = violations.filter((v) => v.impact === "critical" || v.impact === "serious");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}

export const noSidewaysScroll = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth);

export { expect };
