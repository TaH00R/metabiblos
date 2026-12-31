import { type ChildProcess, spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { AxeBuilder } from "@axe-core/playwright";
import { test as base, expect, type Page } from "@playwright/test";

const ROOT = resolve(import.meta.dirname, "../../..");
export const BIN = join(ROOT, "target/debug/metabiblos");
export const fixture = (name: string) => join(ROOT, "fixtures", name);

export interface Studio {
  url: string;
  restart: () => Promise<void>;
}

async function launch(data: string): Promise<{ child: ChildProcess; url: string }> {
  const child = spawn(BIN, ["serve", "--bind", "127.0.0.1:0", "--data-dir", data], {
    env: { ...process.env, METABIBLOS_STUDIO_DIR: join(ROOT, "apps/studio/dist") },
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

export const test = base.extend<{ studio: Studio; tmp: string }>({
  // eslint-disable-next-line no-empty-pattern
  tmp: async ({}, use) => {
    const dir = mkdtempSync(join(tmpdir(), "mbb-e2e-"));
    await use(dir);
    rmSync(dir, { recursive: true, force: true });
  },
  studio: async ({ page, tmp }, use) => {
    let running = await launch(join(tmp, "data"));
    const problems: string[] = [];
    page.on("pageerror", (e) => problems.push(e.message));
    page.on("console", (m) => {
      if (/Content.Security.Policy/i.test(m.text())) problems.push(m.text());
    });
    await page.goto(running.url);
    const studio: Studio = {
      url: running.url,
      restart: async () => {
        await stop(running.child);
        running = await launch(join(tmp, "data"));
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
