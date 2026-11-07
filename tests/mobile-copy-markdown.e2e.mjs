import assert from "node:assert/strict";
import { mkdtemp, mkdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { build, preview } from "vite";
import react from "@vitejs/plugin-react";
import { chromium, devices } from "playwright";

const directory = await mkdtemp(join(tmpdir(), "lantor-mobile-copy-"));
const id = n => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const markdown = "## 中文标题\n\n**Bold** and [link](https://example.com).\n\n```js\nconst value = 42;\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |";
let server, browser;
try {
  const config = { configFile: false, logLevel: "silent", root: resolve("tests/fixtures/message-rows"), publicDir: false,
    plugins: [react()], build: { outDir: directory } };
  await build(config);
  server = await preview({ ...config, preview: { host: "127.0.0.1", port: 0 } });
  browser = await chromium.launch();
  for (const width of [390, 320, 820]) {
    const context = await browser.newContext({ ...devices["iPhone 14"], viewport: { width, height: 844 }, permissions: ["clipboard-read", "clipboard-write"] });
    const page = await context.newPage();page.setDefaultTimeout(10000);
    const errors = [];page.on("pageerror", error => errors.push(error.message));
    await page.addInitScript(() => { window.__rowProbe = { events: [], parentCommits: 0 }; });
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}`);
    // Show one real panel at a time, as the mobile shell does in production.
    await page.addStyleTag({ content: `#root > div { grid-template-columns: 1fr !important; }
      .conversation, .thread { position: relative !important; inset: auto !important; transform: none !important; width: 100% !important; height: 100% !important; grid-area: 1 / 1 !important; }
      body:not(.test-thread) .thread, body.test-thread .conversation { display: none !important; }` });
    await page.evaluate(body => {
      window.__rowProbe.edit(30, { body, sender_name: "Hancock", sender_role: "agent", sender_agent_id: "00000000-0000-4000-8000-000000002000" });
      window.__rowProbe.edit(110, { body, sender_name: "Hancock", sender_role: "agent", sender_agent_id: "00000000-0000-4000-8000-000000002000" });
      window.__rowProbe.edit(1, { body });
      window.__rowProbe.edit(4, { body: body.repeat(20) });
    }, markdown);
    const row = (panel, n) => page.locator(`${panel} article[data-message-id="${id(n)}"]`);
    const open = async target => {
      const trigger = target.getByRole("button", { name: "Message actions", exact: true });
      await trigger.tap();
      const box = await page.getByRole("menu").boundingBox();
      assert.ok(box.x >= 0 && box.y >= 0 && box.x + box.width <= width && box.y + box.height <= 844, "menu fits the viewport");
    };
    const copy = async (target, expected = markdown) => {
      await open(target);
      await page.getByRole("button", { name: "Copy markdown", exact: true }).tap();
      await page.getByRole("menu").waitFor({ state: "detached" });
      const text = await page.evaluate(() => navigator.clipboard.readText());
      assert.match(text, /Surface: (Thread in )?#render-test/);
      assert.ok(text.endsWith(expected), "copy preserves the complete Markdown syntax and Chinese source");
    };
    await row(".conversation", 30).locator(".mobile-message-menu-trigger").waitFor();
    assert.ok((await row(".conversation", 30).getAttribute("class")).includes("compact"));
    await copy(row(".conversation", 30));
    assert.equal(await row(".conversation", 4).locator(".message-long-preview.collapsed").count(), 1);
    await copy(row(".conversation", 4), markdown.repeat(20));
    // Opening a channel menu must not also open a different thread.
    assert.equal(await page.locator(`.thread .thread-root[data-message-id="${id(1)}"]`).count(), 1);
    await page.evaluate(() => document.body.classList.add("test-thread"));
    await copy(row(".thread", 1));
    await copy(row(".thread", 110));
    // HTTP / older WebViews may have no Clipboard API at all.
    await page.evaluate(() => {
      window.__nativeClipboard = navigator.clipboard;
      Object.defineProperty(navigator, "clipboard", { configurable: true, value: undefined });
    });
    await open(row(".thread", 110));
    await page.getByRole("button", { name: "Copy markdown", exact: true }).tap();
    await page.getByRole("menu").waitFor({ state: "detached" });
    assert.ok((await page.evaluate(() => window.__nativeClipboard.readText())).endsWith(markdown));
    await page.evaluate(() => { Object.defineProperty(navigator, "clipboard", { configurable: true, value: window.__nativeClipboard }); });
    assert.ok((await row(".thread", 110).getAttribute("class")).includes("compact"));
    // Native API rejection must still copy through the DOM fallback.
    await page.evaluate(() => {
      navigator.clipboard.writeText = async () => { throw new Error("Permission denied"); };
      window.__originalExecCommand = document.execCommand.bind(document);
    });
    await copy(row(".thread", 110));
    await page.evaluate(() => { document.execCommand = () => false; });
    await open(row(".thread", 110));
    await page.getByRole("button", { name: "Copy markdown", exact: true }).tap();
    await page.getByRole("alert").filter({ hasText: "Could not copy" }).waitFor();
    const errorBox = await page.getByRole("menu").boundingBox();
    assert.ok(errorBox.y + errorBox.height <= 844, "error remains visible within the viewport");
    assert.equal(await page.locator("body > textarea").count(), 0, "fallback textarea is cleaned up on failure");
    await page.evaluate(() => { document.execCommand = window.__originalExecCommand; });
    await page.getByRole("button", { name: "Copy markdown", exact: true }).tap();
    await page.getByRole("menu").waitFor({ state: "detached" });
    // Save remains reachable through the same touch menu.
    await open(row(".thread", 110));
    await page.getByRole("menu").getByRole("button", { name: "Save message", exact: true }).tap();
    await page.getByRole("menu").waitFor({ state: "detached" });
    assert.ok((await row(".thread", 110).getAttribute("class")).includes("saved"));
    await open(row(".thread", 110));
    if (process.env.LANTOR_UI_SCREENSHOTS) {
      await mkdir(process.env.LANTOR_UI_SCREENSHOTS, { recursive: true });
      await page.screenshot({ path: join(process.env.LANTOR_UI_SCREENSHOTS, `mobile-copy-${width}.png`) });
    }
    await page.keyboard.press("Escape");
    await page.getByRole("menu").waitFor({ state: "detached" });
    await page.evaluate(() => window.__rowProbe.edit(110, { body: "短消息" }));
    await row(".thread", 110).getByText("短消息", { exact: true }).waitFor();
    const shortBox = await row(".thread", 110).boundingBox();
    const triggerBox = await row(".thread", 110).getByRole("button", { name: "Message actions", exact: true }).boundingBox();
    assert.ok(triggerBox.y >= shortBox.y && triggerBox.y + triggerBox.height <= shortBox.y + shortBox.height, "short compact rows contain the entire touch target");
    assert.deepEqual(errors, []);
    console.log(`${width}px touch: channel, root, compact reply, real clipboard, fallback, failure/retry, save and menu bounds passed`);
    await context.close();
  }
} finally {
  await browser?.close();
  if (server) await new Promise(done => server.httpServer.close(done));
  await rm(directory, { recursive: true, force: true });
}
