import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { BIN, DIST, expect, fixture, importBook, test } from "./server.ts";

// What only the website does. `studio.spec.ts` runs against it as well.

test("the converter is loaded with the first book, and a crash or cancel does no harm", async ({ page, studio }) => {
  expect(studio.web).toBe(true);
  const loaded = () => page.evaluate(() => performance.getEntriesByType("resource").some((r) => r.name.endsWith(".wasm")));
  await expect(page.getByText("uploads nothing", { exact: false })).toBeVisible();
  expect(await loaded()).toBe(false);
  for (const [name, says] of [["bad-encrypted.pdf", /password|encrypt|protect/i], ["bad-drm.epub", /protect|DRM/i], ["bad-truncated.epub", /./]] as const) {
    await page.getByLabel("Book file").setInputFiles(fixture(name));
    await expect(page.getByRole("alert")).toContainText(says);
    await expect(page.getByRole("alert")).toContainText(name);
  }
  expect(await loaded()).toBe(true);
  await importBook(page, "sample.txt");
  const licenses = await page.request.get(`${studio.url}licenses.txt`);
  expect(await licenses.text()).toContain("hayro");
});

test("canceling a conversion returns to the start", async ({ page, studio }) => {
  expect(studio.web).toBe(true);
  // Long enough to be caught in the middle.
  const text = `# Book\n\n${"A line of *text* with [a link](https://example.org/).\n\n".repeat(400_000)}`;
  await page.getByLabel("Book file").setInputFiles({ name: "long.md", mimeType: "text/markdown", buffer: Buffer.from(text) });
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("button", { name: "Convert a book" })).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await importBook(page, "sample.txt");
});

test("canceling works while the converter is still loading", async ({ page, studio }) => {
  expect(studio.web).toBe(true);
  let arrive = () => {};
  const gate = new Promise<void>((done) => (arrive = done));
  await page.route(/\.wasm$/, async (route) => {
    await gate;
    await route.continue();
  });
  await page.getByLabel("Book file").setInputFiles(fixture("sample.txt"));
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("button", { name: "Convert a book" })).toBeVisible();
  arrive();
  await importBook(page, "sample.txt");
});

test("leaving asks first when there are changes that were not downloaded", async ({ page, studio }) => {
  expect(studio.web).toBe(true);
  let asked = 0;
  page.on("dialog", () => asked++);
  await importBook(page, "sample.txt");
  await page.reload();
  expect(asked).toBe(0);
  await page.getByRole("link", { name: "Convert a book" }).click();
  await importBook(page, "sample.txt");
  await page.getByLabel("Chapter title").fill("Changed");
  await expect(page.getByText("Up to date")).toBeVisible();
  await page.getByRole("link", { name: "Download", exact: true }).click();
  await page.getByRole("button", { name: "Prepare download" }).click();
  await expect(page.getByRole("link", { name: /^Download .*html/ })).toBeVisible();
  await page.getByRole("link", { name: "Edit", exact: true }).click();
  await page.getByLabel("Chapter title").fill("Changed again");
  await expect(page.getByText("Up to date")).toBeVisible();
  await page.reload();
  expect(asked).toBe(1);
});

test("the browser gives the same document as the command line", async ({ page, studio }, info) => {
  // Picture bytes may differ in the last bit of a color, so their hashes and sizes are left out.
  const plain = (text: string) => {
    const ids = new Map<string, string>();
    return text
      .replace(/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/g, (id) => ids.get(id) ?? (ids.set(id, `id${ids.size}`), `id${ids.size - 1}`))
      .replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "time")
      .replace(/[0-9a-f]{64}/g, "hash")
      .replace(/"size":\d+/g, '"size":0');
  };
  await importBook(page, "sample.txt");
  const wasm = await page.evaluate(() => performance.getEntriesByType("resource").find((r) => r.name.endsWith(".wasm"))?.name ?? "");
  expect(wasm.startsWith(studio.url)).toBe(true);
  for (const name of ["academic.pdf", "textbook.pdf", "columns.pdf", "sample.epub", "sample.txt"]) {
    const here = await page.evaluate(
      async ([bytes, name, wasm]) => {
        const c = await import(wasm.replace("_bg.wasm", ".js"));
        await c.default({ module_or_path: wasm });
        return new c.Converted(new Uint8Array(bytes), name, () => undefined).document() as string;
      },
      [[...readFileSync(fixture(name))], name, wasm] as const,
    );
    const project = info.outputPath(`${name}.mbb`);
    execFileSync(BIN, ["import", "--project", project, fixture(name)], { stdio: "ignore" });
    const there = execFileSync(BIN, ["inspect", project, "--json"], { encoding: "utf8", maxBuffer: 1 << 28 });
    expect(JSON.parse(plain(here)), name).toEqual(JSON.parse(plain(JSON.stringify(JSON.parse(there)))));
  }
});

test("a file that is missing during an update cannot get stuck in a browser", async ({ page, studio }) => {
  expect(studio.web).toBe(true);
  // Without this page, Cloudflare Pages answers with the start page and status 200.
  expect(readFileSync(join(DIST, "404.html"), "utf8")).toContain("nothing at this address");
  const ages = readFileSync(join(DIST, "_headers"), "utf8").match(/max-age=\d+|immutable/g) ?? [];
  expect(ages.filter((a) => a !== "max-age=0")).toEqual([]);
  await expect(page.getByRole("button", { name: "Convert a book" })).toBeVisible();
});
