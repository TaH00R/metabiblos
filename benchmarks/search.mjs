// Search latency inside an exported book. Usage: node benchmarks/search.mjs <book.html>
// Times input event to rendered results and subtracts the reader's fixed 80 ms typing delay.
import { createRequire } from "node:module";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
const { chromium } = createRequire(new URL("../apps/studio/package.json", import.meta.url))("@playwright/test");
// Another Chromium can be named where the test one is not installed.
const executablePath = process.env.METABIBLOS_CHROMIUM;
const browser = await chromium.launch(executablePath ? { executablePath } : {});
const page = await browser.newPage();
const start = performance.now();
await page.goto(pathToFileURL(resolve(process.argv[2])).href);
const load = performance.now() - start;
const times = await page.evaluate(async () => {
  const input = document.getElementById("q");
  const results = document.getElementById("search-status");
  const words = ["river", "stone", "copper evening", "lan", "harbour ledger", "zzz", "winter morning", "e", "signal", "ship paper"];
  const out = [];
  for (let i = 0; i < 100; i++) {
    input.value = words[i % words.length] + (i % 3 ? "" : " ");
    const from = performance.now();
    const done = new Promise((r) => {
      const o = new MutationObserver(() => { o.disconnect(); r(); });
      o.observe(results, { childList: true, characterData: true, subtree: true });
    });
    input.dispatchEvent(new Event("input"));
    await done;
    out.push(performance.now() - from - 80);
  }
  return out;
});
const first = times[0];
times.sort((a, b) => a - b);
console.log(`${browser.version()} load ${load.toFixed(0)} ms; first search ${first.toFixed(1)} ms; p50 ${times[50].toFixed(1)} ms; p95 ${times[95].toFixed(1)} ms`);
await browser.close();
