import assert from "node:assert/strict";
import { test } from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { localFilePreviewUrl, localFileTarget } from "../src/local-file-links";
import { MarkdownRenderer } from "../src/components/MarkdownRenderer";

test("local file links preserve spaces, Unicode and line references", () => {
  assert.deepEqual(localFileTarget("/home/me/My%20Project/main.rs:42:5"), { path: "/home/me/My Project/main.rs", line: 42 });
  assert.deepEqual(localFileTarget("file:///home/me/%E6%8A%A5%E5%91%8A.md#L12"), { path: "/home/me/报告.md", line: 12 });
  assert.deepEqual(localFileTarget("file://localhost/tmp/demo.rs:9"), { path: "/tmp/demo.rs", line: 9 });
  const target = { path: "/tmp/has # and ?.md", line: 2 };
  const url = new URL(localFilePreviewUrl(target), "https://lantor.test");
  assert.equal(url.searchParams.get("path"), target.path);
  assert.equal(url.searchParams.get("line"), "2");
});

test("web links and application links are not treated as local files", () => {
  for (const href of ["https://github.com/a/b", "mailto:user@test.com", "javascript:alert(1)", "//example.com/a", "file://remote/path", "/api/health", "/lantor/agent/bob", "/file-preview?path=test", "#heading", "relative.md", "/bad%ZZ"])
    assert.equal(localFileTarget(href), null, href);
  assert.deepEqual(localFileTarget("../README.md", "/repo/docs/a.md"), { path: "/repo/docs/../README.md", line: undefined });
});

test("rendered message file links use preview routes without corrupting destination mentions", () => {
  const html = renderToStaticMarkup(createElement(MarkdownRenderer, {
    body: "[Source](</home/me/My Project/@bob/main.rs#L42>) and [Web](https://example.com/@bob#section) and @bob",
  }));
  assert.ok(html.includes('href="/file-preview?path=%2Fhome%2Fme%2FMy+Project%2F%40bob%2Fmain.rs&amp;line=42"'), html);
  assert.ok(html.includes('href="https://example.com/@bob#section"'), html);
  assert.ok(html.includes('href="/lantor/agent/bob"'), html);
});
