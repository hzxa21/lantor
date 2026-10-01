// Build into a temporary directory: never replace the running service's dist.
import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { build, preview } from 'vite';
import { chromium } from 'playwright';

const output = await mkdtemp(join(tmpdir(), 'lantor-files-e2e-'));
let server, browser;
const channelId = '00000000-0000-4000-8000-000000000001';
const message = {
  id: '00000000-0000-4000-8000-000000000002', seq: 1, channel_id: channelId,
  thread_root_id: null, sender_agent_id: null, sender_name: 'Test', sender_role: 'owner',
  body: '[Code](</project/My Files/code.rs:42>) [Report](file:///project/report.md) [Website](https://example.com/)',
  is_task: false, thread_followed: false, delivery_state: 'complete', stream_key: '',
  attachments: [], artifacts: [], created_at: '2026-01-01T00:00:00Z', updated_at: '2026-01-01T00:00:00Z',
};
const snapshot = {
  db_url: 'synthetic://local-files', web_base_url: null,
  owner_profile: { display_name: 'Test', avatar: 'T', description: '' },
  channels: [{ id: channelId, name: 'files', description: '', kind: 'channel', dm_agent_id: null, unread_count: 0 }],
  messages: [message], channel_message_history: [{ channel_id: channelId, before_seq: null, has_more: false }],
  thread_activities: [], channel_members: [], agents: [], saved_messages: [], dismissed_inbox_items: {}, read_inbox_items: {},
  artifacts: [], tasks: [], reminders: [], agent_schedules: [], agent_runs: [], agent_work_items: [], agent_activities: [],
  supervisor: { pid: null, status: 'stopped', updated_at: null },
  launch_agent: { label: '', plist_path: '', installed: false, loaded: false }, ui_event_cursor: 0,
};
try {
  await build({ logLevel: 'error', build: { outDir: output, emptyOutDir: true } });
  server = await preview({ plugins: [{ name: 'test-download', configurePreviewServer(server) {
    server.middlewares.use((req, res, next) => {
      if (!req.url.startsWith('/api/local-file/download?')) return next();
      res.setHeader('Content-Type', 'application/octet-stream');
      res.setHeader('Content-Disposition', 'attachment; filename="report.md"');
      res.end('# Complete report\n');
    });
  } }], logLevel: 'error', build: { outDir: output }, preview: { host: '127.0.0.1', port: 0, strictPort: true } });
  const origin = `http://127.0.0.1:${server.httpServer.address().port}`;
  browser = await chromium.launch({ headless: true });
  for (const viewport of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
    const context = await browser.newContext({ viewport, serviceWorkers: 'block', acceptDownloads: true });
    await context.addInitScript(() => { window.EventSource = class extends EventTarget { close() {} }; });
    const errors = [];
    context.on('page', page => page.on('pageerror', err => errors.push(err.message)));
    await context.route('**/*', async route => {
      const url = new URL(route.request().url());
      if (url.origin !== origin) return route.abort();
      if (!url.pathname.startsWith('/api/')) return route.continue();
      let data = { ok: true };
      if (url.pathname === '/api/bootstrap') data = snapshot;
      if (url.pathname === '/api/load_channel_messages') data = { messages: [message], next_before_seq: null, has_more: false };
      if (url.pathname === '/api/local-file') {
        const path = url.searchParams.get('path');
        if (path === '/denied') return route.fulfill({ status: 400, json: { message: 'File is outside the allowed workspaces and project directories.' } });
        data = { path, name: path.split('/').pop(), truncated: false,
          content: path.endsWith('.md') ? '# Rendered report\n\n[Relative source](./My%20Files/code.rs:42)\n\n<script>window.pwned = true</script>' :
            Array.from({ length: 70 }, (_, i) => `source line ${i + 1}`).join('\n') };
      }
      if (url.pathname === '/api/local-file/download') return route.fulfill({
        contentType: 'application/octet-stream', headers: { 'content-disposition': 'attachment; filename="report.md"' }, body: '# Complete report\n',
      });
      return route.fulfill({ json: data });
    });
    const page = await context.newPage();
    await page.goto(origin);
    const code = page.getByRole('link', { name: 'Code', exact: true });
    await code.waitFor();
    assert.equal(await code.getAttribute('href'), '/file-preview?path=%2Fproject%2FMy+Files%2Fcode.rs&line=42');
    const opened = context.waitForEvent('page');
    await code.click();
    const previewPage = await opened;
    await previewPage.locator('#L42.selected').waitFor();
    assert.equal(await previewPage.locator('#L42 code').textContent(), 'source line 42');
    const box = await previewPage.locator('#L42').boundingBox();
    assert.ok(box.y >= 0 && box.y < viewport.height, JSON.stringify(box));
    assert.equal(await page.getByRole('link', { name: 'Website', exact: true }).getAttribute('href'), 'https://example.com/');
    await previewPage.goto(`${origin}/file-preview?path=%2Fproject%2Freport.md`);
    await previewPage.getByRole('heading', { name: 'Rendered report', exact: true }).waitFor();
    assert.equal(await previewPage.evaluate(() => window.pwned), undefined);
    assert.equal(await previewPage.getByRole('link', { name: 'Relative source' }).getAttribute('href'), '/file-preview?path=%2Fproject%2F.%2FMy+Files%2Fcode.rs&line=42');
    await previewPage.getByRole('button', { name: 'Source', exact: true }).click();
    await previewPage.locator('.local-file-code').waitFor();
    const download = previewPage.waitForEvent('download');
    await previewPage.getByRole('link', { name: 'Download', exact: true }).click();
    assert.equal((await download).suggestedFilename(), 'report.md');
    await previewPage.goto(`${origin}/file-preview?path=%2Fdenied`);
    await previewPage.getByRole('alert').waitFor();
    assert.match(await previewPage.getByRole('alert').textContent(), /outside the allowed/);
    assert.deepEqual(errors, []);
    await context.close();
    console.log(`PASS local file preview ${viewport.width}px: message click, line focus, Markdown, relative links, download, denied path`);
  }
} finally {
  await browser?.close();
  if (server) await new Promise(resolve => server.httpServer.close(resolve));
  await rm(output, { recursive: true, force: true });
}
