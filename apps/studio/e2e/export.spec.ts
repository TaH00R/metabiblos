import { execFileSync } from "node:child_process";
import { createReadStream, existsSync, mkdirSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { extname, join } from "node:path";
import { pathToFileURL } from "node:url";
import type { Page } from "@playwright/test";
import { BIN, expect, expectAccessible, fixture, noSidewaysScroll, test } from "./server.ts";

const THEMES = ["paper", "midnight", "academic", "terminal", "sepia", "minimal"];

function convert(tmp: string, source: string, format: "html" | "site", theme = "paper"): string {
  const out = join(tmp, `${theme}.${format === "html" ? "html" : "zip"}`);
  execFileSync(BIN, ["convert", fixture(source), "--format", format, "--theme", theme, "--out", out], { stdio: "pipe" });
  if (format === "html") return out;
  const dir = join(tmp, theme);
  mkdirSync(dir);
  execFileSync("python3", ["-m", "zipfile", "-e", out, dir]);
  return join(dir, "index.html");
}

/** Fails on any request that leaves the exported files, and on any script or policy error. */
function watch(page: Page, allowed: string): string[] {
  const seen: string[] = [];
  page.on("request", (r) => {
    if (!r.url().startsWith(allowed) && !r.url().startsWith("data:")) seen.push(r.url());
  });
  page.on("pageerror", (e) => seen.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") seen.push(m.text());
  });
  return seen;
}

async function search(page: Page, text: string) {
  await page.keyboard.press("/");
  await expect(page.getByRole("searchbox")).toBeFocused();
  await page.keyboard.type(text);
}

test("single file: contents, search, images and notes work offline from disk", async ({ page, context, tmp }) => {
  await context.setOffline(true);
  const seen = watch(page, "file:");
  await page.goto(pathToFileURL(convert(tmp, "sample.epub", "html")).href);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Harbour & Tide");
  expect(await page.locator("main img").evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(48);
  // Accents are optional and the match is shown as written.
  await search(page, "cafe");
  await expect(page.getByText("1 match.")).toBeVisible();
  await expect(page.locator("#results mark")).toHaveText("café");
  await page.locator("#results a").click();
  await expect(page.locator(".found")).toContainText("copper sky");
  await search(page, "zzz");
  await expect(page.getByText("No matches.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("#search")).toBeHidden();
  await page.getByRole("link", { name: "Footnote 1", exact: true }).click();
  await expect(page.getByRole("note")).toBeInViewport();
  await expectAccessible(page);
  expect(seen).toEqual([]);
});

test("site: works from disk with networking off", async ({ page, context, tmp }) => {
  await context.setOffline(true);
  const seen = watch(page, "file:");
  await page.goto(pathToFileURL(convert(tmp, "sample.epub", "site", "midnight")).href);
  expect(await page.locator("body").evaluate((b) => getComputedStyle(b).backgroundColor)).toBe("rgb(16, 20, 31)");
  await page.getByRole("link", { name: /Start/ }).click();
  expect(await page.locator("main img").evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(48);
  await page.getByRole("link", { name: "the tide tables" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("The Tide");
  await search(page, "copper");
  await page.locator("#results a").first().click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("The Harbour");
  await expect(page.locator(".found")).toContainText("copper");
  expect(seen).toEqual([]);
});

test("site: works on a static web server", async ({ page, tmp }) => {
  const index = convert(tmp, "sample.epub", "site");
  const types: Record<string, string> = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".png": "image/png" };
  const missing: string[] = [];
  const server = createServer((req, res) => {
    const path = join(index, "..", decodeURIComponent((req.url ?? "/").split("?")[0] ?? ""));
    const file = path.endsWith("/") ? join(path, "index.html") : path;
    if (!existsSync(file)) {
      if (!file.endsWith("favicon.ico")) missing.push(file);
      res.writeHead(404).end();
      return;
    }
    res.writeHead(200, { "Content-Type": types[extname(file)] ?? "application/octet-stream" });
    createReadStream(file).pipe(res);
  }).listen(0, "127.0.0.1");
  try {
    await new Promise((r) => server.once("listening", r));
    const origin = `http://127.0.0.1:${(server.address() as AddressInfo).port}/`;
    const outside: string[] = [];
    page.on("request", (r) => {
      if (!r.url().startsWith(origin)) outside.push(r.url());
    });
    await page.goto(origin);
    await search(page, "tide");
    await expect(page.locator("#results a").first()).toBeVisible();
    await page.locator("#results a").first().click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("The Tide");
    expect({ outside, missing }).toEqual({ outside: [], missing: [] });
  } finally {
    server.close();
  }
});

test("hostile book runs nothing", async ({ page, tmp }) => {
  for (const format of ["html", "site"] as const) {
    const outside: string[] = [];
    page.on("request", (r) => {
      if (!/^(file|data):/.test(r.url())) outside.push(r.url());
    });
    await page.goto(pathToFileURL(convert(tmp, "hostile.epub", format)).href);
    if (format === "site") {
      const cover = page.url();
      await page.getByRole("link", { name: /Start/ }).click();
      // Keys pressed before the chapter has loaded would go to the page being left.
      await page.waitForURL((url) => url.href !== cover);
    }
    await search(page, "safe");
    await expect(page.locator("#results a")).toHaveCount(1);
    expect(await page.evaluate(() => (window as { pwned?: number }).pwned)).toBeUndefined();
    expect(outside).toEqual([]);
  }
});

test("reader keyboard, settings and remembered place", async ({ page, tmp }) => {
  const url = pathToFileURL(convert(tmp, "sample.md", "html", "sepia")).href;
  await page.setViewportSize({ width: 700, height: 500 });
  await page.goto(url);
  await page.keyboard.press("t");
  await expect(page.locator("#toc a").first()).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("button", { name: "Contents" })).toBeFocused();
  await expect(page.locator("#toc")).toBeHidden();
  const size = () => page.locator("main").evaluate((m) => parseFloat(getComputedStyle(m).fontSize));
  const before = await size();
  await page.getByRole("button", { name: "Text", exact: true }).click();
  await page.getByRole("button", { name: "Larger text" }).click();
  expect(await size()).toBeGreaterThan(before);
  await page.keyboard.press("Escape");
  await page.evaluate(() => scrollTo(0, 600));
  await page.waitForTimeout(500);
  // Opened again at once, Chromium sometimes shows a page its storage as it was before the last visit.
  await expect(async () => {
    await page.goto("about:blank");
    await page.goto(url);
    expect(await size()).toBeGreaterThan(before);
    expect(await page.evaluate(() => scrollY)).toBeGreaterThan(400);
  }).toPass({ timeout: 15_000 });
});

test("all themes are accessible and reflow, including at 320px", async ({ page, tmp, browserName }) => {
  test.skip(browserName !== "chromium", "layout and contrast are checked in one engine");
  await page.emulateMedia({ reducedMotion: "reduce" });
  for (const theme of THEMES) {
    await page.goto(pathToFileURL(convert(tmp, "sample.md", "html", theme)).href);
    for (const width of [320, 360, 768, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      expect(await noSidewaysScroll(page), `${theme} at ${width}`).toBe(true);
    }
    await expectAccessible(page);
    await page.screenshot({ path: `test-results/shots/reader-${theme}-1440.png` });
    await page.setViewportSize({ width: 360, height: 800 });
    await page.keyboard.press("t");
    await expect(page.locator("#toc a").first()).toBeFocused();
    await expectAccessible(page);
    await page.screenshot({ path: `test-results/shots/reader-${theme}-360.png` });
  }
});
