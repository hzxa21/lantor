import { useEffect, useRef, useState } from "react";
import { MessageMarkdown } from "./MessageMarkdown";

type Preview = { path: string; name: string; content: string | null; truncated: boolean };

export function LocalFilePreview() {
  const params = new URLSearchParams(window.location.search);
  const path = params.get("path") ?? "";
  const requestedLine = Number(params.get("line"));
  const line = Number.isSafeInteger(requestedLine) && requestedLine > 0 ? requestedLine : null;
  const [file, setFile] = useState<Preview | null>(null);
  const [error, setError] = useState("");
  const [source, setSource] = useState(Boolean(line));
  const focusedLine = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const controller = new AbortController();
    async function load() {
      try {
        const response = await fetch(`/api/local-file?${new URLSearchParams({ path })}`, { signal: controller.signal });
        if (!(response.headers.get("content-type") ?? "").includes("application/json")) {
          throw new Error("File preview is unavailable on this server. Update the Lantor backend first.");
        }
        const data = await response.json();
        if (!response.ok) throw new Error(data.message || "Could not open file");
        setFile(data);
      } catch (err) {
        if (!controller.signal.aborted) setError(err instanceof Error ? err.message : String(err));
      }
    }
    void load();
    return () => controller.abort();
  }, [path]);
  useEffect(() => { focusedLine.current?.scrollIntoView({ block: "center" }); }, [file, source]);
  const markdown = /\.(md|markdown)$/i.test(file?.name ?? "");
  const lines = file?.content?.split("\n");
  return <main className="local-file-page">
    <header className="local-file-header">
      <a href="/">Lantor</a>
      <h1>{file?.name ?? "File preview"}</h1>
      {file && <a href={`/api/local-file/download?${new URLSearchParams({ path: file.path })}`} download>Download</a>}
      {markdown && <button type="button" onClick={() => setSource(!source)}>{source ? "Rendered Markdown" : "Source"}</button>}
    </header>
    <p className="local-file-path">{file?.path ?? path}</p>
    {error ? <p role="alert">{error}</p> : !file ? <p role="status">Loading file…</p> : <>
      {file.truncated && <p role="status">Preview limited to 256 KiB. Download the complete file.</p>}
      {line && lines && line > lines.length && <p role="status">Line {line} is outside this preview.</p>}
      {file.content === null ? <p>This file cannot be previewed as text. Use Download to open it.</p> :
        markdown && !source ? <MessageMarkdown body={file.content} enableLantorLinks={false} localFileBasePath={file.path} /> :
          <div className="local-file-code" aria-label="File source">{lines?.map((text, i) =>
            <div key={i} id={`L${i + 1}`} ref={line === i + 1 ? focusedLine : undefined} className={line === i + 1 ? "local-file-line selected" : "local-file-line"}>
              <a href={`#L${i + 1}`} aria-label={`Line ${i + 1}`}>{i + 1}</a><code>{text || " "}</code>
            </div>)}
          </div>}
    </>}
  </main>;
}
