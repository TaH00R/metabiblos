import { defineConfig, devices } from "@playwright/test";

// Every test starts its own server on a free port with its own data directory.
export default defineConfig<{ web: "no" | "plain" | "headers" }>({
  testDir: "e2e",
  fullyParallel: true,
  workers: 4,
  timeout: 45_000,
  expect: { timeout: 8_000 },
  reporter: "list",
  use: { trace: "retain-on-failure" },
  projects: [
    { name: "chromium", testIgnore: /web\.spec/, use: { ...devices["Desktop Chrome"] } },
    // The website: the same Studio without a server. One host applies `_headers`, the other does not know it.
    { name: "web-chromium", testMatch: /(studio|web)\.spec/, use: { ...devices["Desktop Chrome"], web: "headers" } },
    { name: "web-firefox", testMatch: /(studio|web)\.spec/, use: { ...devices["Desktop Firefox"], web: "plain" } },
    // The Studio is exercised in one engine; exported books must open in all of them.
    { name: "firefox", testMatch: /export\.spec/, use: { ...devices["Desktop Firefox"] } },
    // Playwright's WebKit needs system libraries that only some distributions have.
    ...(process.env.E2E_WEBKIT ? [{ name: "webkit", testMatch: /export\.spec/, use: { ...devices["Desktop Safari"] } }] : []),
  ],
});
