import { defineConfig, devices } from "@playwright/test";

// Every test starts its own server on a free port with its own data directory.
export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  workers: 4,
  timeout: 45_000,
  expect: { timeout: 8_000 },
  reporter: "list",
  use: { trace: "retain-on-failure" },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"] } },
    // The Studio is exercised in one engine; exported books must open in all of them.
    { name: "firefox", testMatch: /export|web/, use: { ...devices["Desktop Firefox"] } },
    // Playwright's WebKit needs system libraries that only some distributions have.
    ...(process.env.E2E_WEBKIT ? [{ name: "webkit", testMatch: /export/, use: { ...devices["Desktop Safari"] } }] : []),
  ],
});
