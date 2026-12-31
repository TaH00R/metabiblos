import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { BIN, expect, expectAccessible, fixture, importBook, noSidewaysScroll, test } from "./server.ts";

test("convert, edit, undo, reload and download", async ({ page, studio, tmp }) => {
  expect(studio.url).toBeTruthy();
  await importBook(page, "sample.epub");
  await expect(page.getByRole("navigation", { name: "Chapters" }).getByRole("button")).toHaveText(["The Harbour", "The Tide"]);

  const first = page.getByRole("textbox", { name: "Paragraph text" }).first();
  await first.click();
  await page.keyboard.press("Control+Home");
  await page.keyboard.type("Long ago, ");
  await expect(first).toContainText("Long ago, The harbour lay quiet");
  await expect(page.getByText("Edited here after import")).toBeVisible();
  await expect(page.getByText("OEBPS/text/one.xhtml", { exact: false })).toBeVisible();
  await expect(page.getByText("Up to date")).toBeVisible();

  // Undo and redo reach text, and formatting around the edit survives.
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(first).toHaveText(/^The harbour/);
  await page.getByRole("button", { name: "Redo" }).click();
  await expect(first.locator("em")).toHaveText("quiet");

  // Enter splits; the new paragraph takes the keyboard.
  await first.click();
  await page.keyboard.press("Control+End");
  await page.keyboard.press("Enter");
  await page.keyboard.type("A new line.");
  await expect(page.getByRole("textbox", { name: "Paragraph text" }).nth(1)).toHaveText("A new line.");

  await page.getByLabel("Chapter title").fill("The Old Harbour");
  await page.keyboard.press("Control+s");
  await expect(page.getByText("Up to date")).toBeVisible();

  await studio.reopen();
  await expect(page.getByLabel("Chapter title")).toHaveValue("The Old Harbour");
  await expect(page.getByRole("textbox", { name: "Paragraph text" }).first()).toContainText("Long ago,");

  await page.getByRole("link", { name: "Download", exact: true }).click();
  await page.getByRole("button", { name: "Prepare download" }).click();
  const download = page.waitForEvent("download");
  await page.getByRole("link", { name: /^Download .*html/ }).click();
  const file = join(tmp, "book.html");
  await (await download).saveAs(file);
  const html = readFileSync(file, "utf8");
  expect(html).toContain("The Old Harbour");
  expect(html).toContain("A new line.");
});

test("formatting and links", async ({ page, studio }) => {
  expect(studio.url).toContain("127.0.0.1");
  await importBook(page, "sample.txt");
  const first = page.getByRole("textbox", { name: "Paragraph text" }).first();
  await first.click();
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Control+b");
  await expect(first.locator("strong")).toHaveText("It was a plain afternoon.");
  await page.getByRole("button", { name: "Link", exact: true }).click();
  const address = page.getByLabel("Link address");
  await address.fill("javascript:alert(1)");
  await expect(page.getByRole("button", { name: "Apply" })).toBeDisabled();
  await address.fill("https://example.org/");
  await page.getByRole("button", { name: "Apply" }).click();
  await expect(first.locator(".link")).toHaveAttribute("title", "https://example.org/");
  await page.getByLabel("Block type").first().selectOption("h2");
  await expect(page.getByRole("textbox", { name: "Heading 2 text" })).toBeVisible();
  await expect(page.getByText("Up to date")).toBeVisible();
});

test("import problems are explained and recoverable", async ({ page, studio }) => {
  expect(studio.url).toBeTruthy();
  await page.getByLabel("Book file").setInputFiles(fixture("scan-only.pdf"));
  await expect(page.getByRole("alert")).toContainText("This PDF is a scan");
  await expect(page.getByRole("button", { name: "Try again" })).toBeVisible();
  await importBook(page, "sample.pdf");
  await expect(page.getByText("No readable text on page 4; shown as pictures", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "The Second Light" }).click();
  await expect(page.getByRole("img", { name: "Page 4 of the original" })).toBeVisible();
});

test("theme changes preview live and are kept; unreadable colors are refused", async ({ page, studio }) => {
  expect(studio.url).toBeTruthy();
  await importBook(page, "sample.md");
  await page.getByRole("link", { name: "Design" }).click();
  const background = () =>
    page.frameLocator("iframe").locator("body").evaluate((b) => getComputedStyle(b).backgroundColor);
  await expect.poll(background).toBe("rgb(251, 248, 241)");
  await page.getByRole("button", { name: "Midnight" }).click();
  await expect.poll(background).toBe("rgb(16, 20, 31)");
  await page.getByLabel("Text", { exact: true }).fill("#223344");
  await expect(page.getByRole("alert")).toContainText("too hard to read");
  await page.getByRole("button", { name: "Reset to Midnight" }).click();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await page.getByLabel(/Text size/).fill("22");
  await expect.poll(() => page.frameLocator("iframe").locator("body").evaluate((b) => getComputedStyle(b).fontSize)).toBe("22px");
  await page.getByLabel("Alignment").selectOption("justify");
  await page.getByLabel(/Heading size/).fill("130");
  await page.getByLabel(/^Reading/).selectOption("chapters");
  await expect(page.frameLocator("iframe").locator("body")).toHaveClass(/justify.*paged|paged.*justify/);
  await expect(page.getByText("Up to date")).toBeVisible();
  await expectAccessible(page);

  // The preview lives in its own origin and cannot reach the Studio.
  const frame = page.frames().find((f) => /\/previews\/|\/reader\//.test(f.url()));
  expect(await frame?.evaluate(() => origin)).toBe("null");

  await studio.reopen();
  await expect(page.getByRole("button", { name: "Midnight", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByLabel(/Text size: 22/)).toBeVisible();
});

test("the preview keeps its size and place while the theme changes", async ({ page, studio }) => {
  expect(studio.url).toBeTruthy();
  await importBook(page, "sample.md");
  await page.getByRole("link", { name: "Design" }).click();
  await expect(page.frameLocator("iframe").locator("h1").first()).toBeVisible();
  const frame = page.frames().find((f) => /\/previews\/|\/reader\//.test(f.url()));
  if (!frame) throw new Error("no preview frame");
  let reloads = 0;
  page.on("framenavigated", () => reloads++);

  // The page is wider than its pane here, so it is scaled. Its height must not feed back into the pane.
  const heights = new Set<number>();
  for (let i = 0; i < 12; i++) {
    heights.add(await frame.evaluate(() => innerHeight));
    await page.waitForTimeout(50);
  }
  expect([...heights]).toHaveLength(1);
  expect([...heights][0]).toBeLessThan(2000);

  await frame.evaluate(() => scrollTo({ top: 500, behavior: "instant" }));
  const before = await frame.evaluate(() => scrollY);
  expect(before).toBeGreaterThan(100);
  await page.getByRole("button", { name: "Midnight" }).click();
  await expect.poll(() => frame.evaluate(() => getComputedStyle(document.body).backgroundColor)).toBe("rgb(16, 20, 31)");
  expect(await frame.evaluate(() => scrollY)).toBeGreaterThan(100);
  expect(reloads).toBe(0);
});

test("read in the Studio: chapters, pictures and place are kept", async ({ page, studio }) => {
  expect(studio.url).toBeTruthy();
  await importBook(page, "academic.pdf");
  // The book page must not ask the server for anything itself: Brave blocks that from a sandboxed frame.
  const asked: string[] = [];
  page.on("request", (r) => {
    if (r.frame() !== page.mainFrame() && !r.isNavigationRequest() && r.url().startsWith("http")) asked.push(r.url());
  });
  await page.getByRole("link", { name: "Read", exact: true }).click();
  const book = page.frameLocator('iframe[title="Book"]');
  await expect(book.getByRole("heading", { level: 1 })).toBeVisible();
  // Pictures load inside the sandbox.
  const picture = book.locator("figure img").first();
  await picture.scrollIntoViewIfNeeded();
  await expect.poll(() => picture.evaluate((i: HTMLImageElement) => (i.src.startsWith("blob:") ? i.naturalWidth : 0))).toBeGreaterThan(50);
  await page.getByRole("link", { name: "Design", exact: true }).click();
  const designed = page.frameLocator('iframe[title="Book preview"]').locator("figure img").first();
  await designed.scrollIntoViewIfNeeded();
  await expect.poll(() => designed.evaluate((i: HTMLImageElement) => (i.src.startsWith("blob:") ? i.naturalWidth : 0))).toBeGreaterThan(50);
  expect(asked).toEqual([]);
  await page.getByRole("link", { name: "Read", exact: true }).click();

  await book.getByRole("button", { name: "Text", exact: true }).click();
  await book.getByRole("button", { name: "Larger text" }).click();
  await book.locator("#mode").click();
  await page.keyboard.press("Escape");
  await book.locator('.pager a[rel="next"]').click();
  const shown = () => book.locator(".chapter.here .chapter-title").textContent();
  const title = await shown();
  expect(title).toBeTruthy();
  await expectAccessible(page);

  // The same place, size and mode come back.
  await page.getByRole("link", { name: "New book" }).click();
  await expect(page.getByRole("button", { name: "Convert a book" })).toBeVisible();
  await expectAccessible(page);
  await page.getByRole("link", { name: "Light and Sound" }).click();
  await page.getByRole("link", { name: "Read", exact: true }).click();
  await studio.reopen();
  await expect(book.locator("body")).toHaveClass(/paged/);
  expect(await shown()).toBe(title);
  expect(await book.locator("html").evaluate((h) => h.style.getPropertyValue("--zoom"))).toBe("1.1");
});

test("chapters can be split, joined and grouped into parts", async ({ page, studio }) => {
  expect(studio.url).toBeTruthy();
  await importBook(page, "academic.pdf");
  const chapters = page.getByRole("navigation", { name: "Chapters" });
  await expect(chapters.locator(".part").first()).toHaveText("Part I: Light");
  await chapters.getByRole("button", { name: "2 Lenses" }).click();
  await chapters.getByRole("button", { name: "Bending", exact: true }).click();
  await page.getByRole("button", { name: "Start chapter here" }).click();
  await expect(page.getByLabel("Chapter title")).toHaveValue("Bending");
  await page.getByLabel("Part that begins here").fill("Part Ib");
  await expect(chapters.getByText("Part Ib")).toBeVisible();
  await expect(page.getByRole("button", { name: "Join to previous chapter" })).toBeDisabled();
  await page.getByLabel("Part that begins here").fill("");
  await expect(page.getByText("Up to date")).toBeVisible();
  await page.getByRole("button", { name: "Join to previous chapter" }).click();
  await expect(chapters.getByRole("list", { name: "Sections" }).getByRole("button", { name: "Bending", exact: true })).toBeVisible();
  await expect(page.getByText("Up to date")).toBeVisible();
});

test("a second window cannot silently overwrite the first", async ({ page, studio, context }) => {
  test.skip(studio.web, "every tab of the website has books of its own");
  await importBook(page, "sample.md");
  const other = await context.newPage();
  await other.goto(page.url());
  await other.getByLabel("Chapter title").fill("From the other window");
  await expect(other.getByText("Up to date")).toBeVisible();
  await page.getByLabel("Chapter title").fill("From this window");
  await expect(page.getByRole("alert")).toContainText("changed elsewhere");
  await page.getByRole("button", { name: "Keep mine instead" }).click();
  await expect(page.getByText("Up to date")).toBeVisible();
  await other.reload();
  await expect(other.getByLabel("Chapter title")).toHaveValue("From this window");
});

test("refused edits say why, and deletes repair links", async ({ page, studio }) => {
  expect(studio.url).toBeTruthy();
  await importBook(page, "sample.epub");
  await page.getByLabel("Chapter title").fill("");
  await expect(page.getByRole("alert")).toContainText("Every chapter needs a title");
  await page.getByLabel("Chapter title").fill("Harbour");
  await expect(page.getByText("Up to date")).toBeVisible();
  // Chapter two is linked from chapter one.
  await page.getByRole("button", { name: "The Tide" }).click();
  await page.getByRole("button", { name: "Delete chapter" }).click();
  await expect(page.getByText("Up to date")).toBeVisible();
  await expect(page.getByText("the tide tables")).toBeVisible();
});

test("nothing is kept after the server stops or the tab reloads", async ({ page, studio }) => {
  await importBook(page, "sample.txt");
  const book = new URL(page.url()).hash;
  await studio.restart();
  await expect(page.getByRole("button", { name: "Convert a book" })).toBeVisible();
  await page.evaluate((hash) => void (location.hash = hash), book);
  await expect(page.getByRole("alert")).toContainText("no longer open");
  await page.getByRole("link", { name: "Convert a book" }).click();
  await importBook(page, "sample.txt");
});

test("keyboard only: open, edit, choose a theme, download", async ({ page, studio }) => {
  expect(studio.url).toBeTruthy();
  await importBook(page, "sample.txt");
  const tabTo = async (name: RegExp) => {
    for (let i = 0; i < 80; i++) {
      await page.keyboard.press("Tab");
      const label = await page.evaluate(() => {
        const e = document.activeElement as HTMLElement | null;
        return e?.getAttribute("aria-label") ?? e?.textContent ?? "";
      });
      if (name.test(label.trim())) return;
    }
    throw new Error(`could not reach ${name}`);
  };
  await tabTo(/^Paragraph text$/);
  await page.keyboard.type("Typed. ");
  await expect(page.getByText("Up to date")).toBeVisible();
  // Leaving the text editor with Tab must work, or it would be a keyboard trap.
  await tabTo(/^Add paragraph at end$/);
  // Back to the top. Firefox does not start over after the last control.
  await page.getByRole("link", { name: "New book" }).focus();
  await tabTo(/^Design$/);
  await page.keyboard.press("Enter");
  await tabTo(/^Sepia$/);
  await page.keyboard.press("Space");
  await expect(page.getByRole("button", { name: "Sepia", exact: true })).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("link", { name: "Download", exact: true }).focus();
  await page.keyboard.press("Enter");
  await tabTo(/^Prepare download$/);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("link", { name: /Download sample.html/ })).toBeVisible();
});

test("screens are accessible and fit at 360, 768 and 1440", async ({ page, studio }) => {
  expect(studio.url).toBeTruthy();
  await expectAccessible(page);
  await importBook(page, "sample.epub");
  await page.getByRole("textbox", { name: "Paragraph text" }).first().click();
  const base = page.url().replace(/\/edit$/, "");
  for (const scheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    await expectAccessible(page);
  }
  for (const width of [360, 768, 1440]) {
    await page.setViewportSize({ width, height: 800 });
    for (const tab of ["read", "edit", "design", "export"]) {
      await page.evaluate((to) => void (location.href = to), `${base}/${tab}`);
      await expect(page.getByRole("link", { name: "New book" })).toBeVisible();
      if (tab === "design" || tab === "read") await expect(page.locator("iframe")).toBeVisible();
      expect(await noSidewaysScroll(page), `${tab} at ${width}`).toBe(true);
      await page.screenshot({ path: `test-results/shots/studio-${tab}-${width}.png` });
    }
  }
  await page.setViewportSize({ width: 360, height: 800 });
  await page.evaluate((to) => void (location.href = to), `${base}/edit`);
  await page.getByRole("button", { name: "Chapters" }).click();
  await page.getByRole("button", { name: "The Tide" }).click();
  await expect(page.getByLabel("Chapter title")).toHaveValue("The Tide");
});

test("the CLI reads a project the same way", () => {
  expect(execFileSync(BIN, ["themes"]).toString().trim().split("\n")).toHaveLength(10);
});

test("the logo is shown on the start page and in the browser tab", async ({ page, studio }) => {
  expect(studio.url).toBeTruthy();
  await expect(page).toHaveTitle("Metabiblos");
  await expect(page.getByRole("heading", { name: "Metabiblos", exact: true })).toBeVisible();
  await expect.poll(() => page.locator(".masthead img").evaluate((i: HTMLImageElement) => i.naturalWidth)).toBeGreaterThan(0);
  const icon = await page.locator('link[rel="icon"]').evaluate((l: HTMLLinkElement) => l.href);
  const response = await page.request.get(icon);
  expect(response.headers()["content-type"]).toBe("image/svg+xml");
});
