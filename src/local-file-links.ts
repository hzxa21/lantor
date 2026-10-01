export type LocalFileTarget = { path: string; line?: number };

export function localFileTarget(href: string, basePath?: string): LocalFileTarget | null {
  if (!href || href.startsWith("//") || href.startsWith("#")) return null;
  let path = href;
  if (/^file:\/\//i.test(path)) {
    try {
      const url = new URL(path);
      if (url.hostname && url.hostname !== "localhost") return null;
      path = url.pathname + url.hash;
    } catch { return null; }
  } else if (/^[a-z][a-z\d+.-]*:/i.test(path)) {
    return null;
  } else if (!path.startsWith("/")) {
    if (!basePath) return null;
    path = basePath.slice(0, basePath.lastIndexOf("/") + 1) + path;
  }
  if (/^\/(?:lantor|api)(?:\/|$)/.test(path) || /^\/file-preview(?:\?|$)/.test(path)) return null;
  let line: number | undefined;
  const suffix = path.match(/(?::(\d+)(?::(\d+))?|#L(\d+)(?:-L?(\d+))?)$/);
  if (suffix && suffix.slice(1).filter(Boolean).every(value => Number(value) > 0 && Number(value) <= 0xffffffff)) {
    line = Number(suffix[1] ?? suffix[3]);
    path = path.slice(0, suffix.index);
  }
  try { path = decodeURIComponent(path); } catch { return null; }
  if (!path.startsWith("/") || /[\0\r\n]/.test(path)) return null;
  return { path, line };
}

export function localFilePreviewUrl(target: LocalFileTarget) {
  const query = new URLSearchParams({ path: target.path });
  if (target.line) query.set("line", String(target.line));
  return `/file-preview?${query}`;
}
