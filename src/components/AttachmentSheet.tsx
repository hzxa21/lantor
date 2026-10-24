import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { Copy, Download, FileText, RotateCcw, Share, WrapText } from "lucide-react";
import { downloadAttachment, isTauriRuntime, saveTextDownload } from "../apiClient";
import {
  attachmentFileUrl,
  attachmentPreviewKind,
  decodeAttachmentText,
  isTextAttachment,
  TEXT_PREVIEW_LIMIT_BYTES,
  closeAttachmentSheet,
  useOpenAttachmentSheetItem,
  type AttachmentSheetDelivery,
  type AttachmentSheetItem,
} from "../attachment-sheet";
import type { MessageAttachment } from "../types";
import { formatByteSize } from "../ui-utils";
import { DialogHeader } from "./DialogHeader";
import { DialogSurface } from "./DialogSurface";
import { useFileDelivery } from "./FileDelivery";
import { copyText } from "../clipboard";
import { MessageMarkdown } from "./MessageMarkdown";

type LoadState =
  | { status: "loading" }
  | { status: "ready"; file: File; url: string; downloadUrl: string; text: string | null; previewError: string | null }
  | { status: "error"; message: string };

function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error || "Unknown error");
}

function sheetFileInfo(item: AttachmentSheetItem) {
  return item.kind === "stored"
    ? { name: item.attachment.original_name, mimeType: item.attachment.mime_type, sizeBytes: item.attachment.size_bytes }
    : { name: item.file.name, mimeType: item.file.type, sizeBytes: item.file.size };
}

async function fetchStoredFile(attachment: MessageAttachment, signal: AbortSignal) {
  const source = attachmentFileUrl(attachment);
  const response = await fetch(source, { signal });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  const blob = await response.blob();
  return new File([blob], attachment.original_name, { type: blob.type || attachment.mime_type });
}

/** Mounted once per app. Only one file is open at a time. */
export function AttachmentSheetHost() {
  const item = useOpenAttachmentSheetItem();
  if (!item) return null;
  return <AttachmentSheet key={item.id} item={item} onClose={closeAttachmentSheet} />;
}

function AttachmentSheet({ item, onClose }: { item: AttachmentSheetItem; onClose: () => void }) {
  const titleId = useId();
  const info = sheetFileInfo(item);
  const kind = attachmentPreviewKind({ mime_type: info.mimeType, original_name: info.name, size_bytes: info.sizeBytes });
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<LoadState>({ status: "loading" });
  const [copyNotice, setCopyNotice] = useState<{ kind: "success" | "error"; message: string } | null>(null);
  const [source, setSource] = useState(false);
  const [wrap, setWrap] = useState(false);

  const textFile = isTextAttachment({ mime_type: info.mimeType, original_name: info.name });
  const tooLarge = textFile && (info.sizeBytes > TEXT_PREVIEW_LIMIT_BYTES
    || (state.status === "ready" && state.file.size > TEXT_PREVIEW_LIMIT_BYTES));
  // Only server URLs get opened directly: active content retains the server's
  // attachment disposition instead of executing from a same-origin blob URL.
  const originalUrl = item.kind === "stored" && !item.attachment.local_url && !isTauriRuntime()
    ? attachmentFileUrl(item.attachment) : null;

  // Share needs the bytes up front: iOS only opens the share sheet if
  // navigator.share runs synchronously within the tap.
  useEffect(() => {
    const controller = new AbortController();
    let objectUrl: string | null = null;
    let downloadUrl: string | null = null;
    setState({ status: "loading" });
    (async () => {
      const file = item.kind === "generated" ? item.file : await fetchStoredFile(item.attachment, controller.signal);
      let text: string | null = null;
      let previewError: string | null = null;
      if (kind === "markdown" || kind === "text") {
        if (file.size > TEXT_PREVIEW_LIMIT_BYTES) previewError = "This file is too large to preview. Download the original to read it.";
        else {
          try { text = decodeAttachmentText(await file.arrayBuffer(), file.type); }
          catch (error) { previewError = errorMessage(error); }
        }
      }
      if (controller.signal.aborted) return;
      objectUrl = URL.createObjectURL(file);
      // A browser that ignores the download attribute must not execute HTML/SVG
      // with the app's origin. Keep original bytes, use an inert download type.
      downloadUrl = URL.createObjectURL(new Blob([file], { type: "application/octet-stream" }));
      setState({ status: "ready", file, url: objectUrl, downloadUrl, text, previewError });
    })().catch((error) => {
      if (!controller.signal.aborted) setState({ status: "error", message: errorMessage(error) });
    });
    return () => {
      controller.abort();
      if (objectUrl) URL.revokeObjectURL(objectUrl);
      if (downloadUrl) URL.revokeObjectURL(downloadUrl);
    };
  }, [item, kind, attempt]);

  // A back gesture leaves the sheet, like the image lightbox.
  useEffect(() => {
    window.addEventListener("popstate", onClose);
    return () => window.removeEventListener("popstate", onClose);
  }, [onClose]);

  const ready = state.status === "ready" ? state : null;
  // Generated files are text (SVG); stored attachments are copied by path.
  const { delivery, saving, sharing, download, deliver, notice, hasError } = useFileDelivery(ready, async (file) => item.kind === "stored"
    ? downloadAttachment(item.attachment.storage_path, info.name)
    : saveTextDownload(info.name, await file.text()));

  return <DialogSurface label={info.name} labelledBy={titleId} className={`modal-card attachment-sheet${kind === "markdown" || kind === "text" ? " attachment-sheet-reader" : ""}`}
    onClose={onClose}>
    <DialogHeader className="attachment-sheet-head" title={info.name} titleId={titleId}
      subtitle={[info.mimeType || "file", formatByteSize(info.sizeBytes)].join(" · ")} onClose={onClose}
      actions={<div className="attachment-sheet-actions">
        {delivery === "share" && <button type="button" className="attachment-sheet-share" disabled={!ready} onClick={download}>
          <Download size={16} /><span>Download</span>
        </button>}
        <button type="button" className="attachment-sheet-share" disabled={!ready || saving || sharing} onClick={() => { void deliver(); }}>
        {delivery === "share" ? <Share size={16} /> : <Download size={16} />}
        <span>{delivery === "share" ? sharing ? "Sharing…" : "Share" : saving ? "Saving…" : "Download"}</span>
      </button></div>} />
    <div className="modal-body attachment-sheet-body">
      {notice}
      {copyNotice && <p className={copyNotice.kind === "error" ? "attachment-sheet-error" : "attachment-sheet-notice"} role={copyNotice.kind === "error" ? "alert" : "status"}>{copyNotice.message}</p>}
      {state.status === "loading" && <p className="attachment-sheet-status" role="status">Loading…</p>}
      {state.status === "error" && <div className="attachment-sheet-status" role="alert">
        <p>Could not load this file: {state.message}</p>
        <button type="button" className="attachment-sheet-retry" onClick={() => setAttempt((value) => value + 1)}>
          <RotateCcw size={15} /> Retry
        </button>
      </div>}
      {tooLarge && <p className="attachment-sheet-status" role="status">
        This file is {formatByteSize(state.status === "ready" ? state.file.size : info.sizeBytes)}. Text preview is limited to {formatByteSize(TEXT_PREVIEW_LIMIT_BYTES)}. Download the original to read it.
      </p>}
      {ready?.previewError && !tooLarge && <p className="attachment-sheet-error" role="alert">{ready.previewError}</p>}
      {ready && ready.text !== null && <div className="attachment-reader-toolbar" aria-label="Reader controls">
        {kind === "markdown" && <div className="attachment-reader-tabs" role="group" aria-label="Markdown view">
          <button type="button" aria-pressed={!source} onClick={() => setSource(false)}>Preview</button>
          <button type="button" aria-pressed={source} onClick={() => setSource(true)}>Source</button>
        </div>}
        <span className="attachment-reader-count">{ready.text.split("\n").length.toLocaleString()} lines</span>
        {(source || kind === "text") && <button type="button" aria-pressed={wrap} onClick={() => setWrap(!wrap)}><WrapText size={15} /> Wrap</button>}
        <button type="button" onClick={() => {
          void copyText(ready.text!).then(() => setCopyNotice({ kind: "success", message: "Copied source" }))
            .catch((error) => setCopyNotice({ kind: "error", message: errorMessage(error) }));
        }}><Copy size={15} /> Copy</button>
      </div>}
      {originalUrl && (tooLarge || kind === "none" || state.status === "error" || hasError) && <p className="attachment-sheet-status">
        <a href={originalUrl} target="_blank" rel="noopener noreferrer">Open original file</a>
        <br /><small>This may switch to your browser or download the file.</small>
      </p>}
      {ready && !tooLarge && <AttachmentPreview kind={kind} name={info.name} url={ready.url} text={ready.text} delivery={delivery} source={source} wrap={wrap} /> }
    </div>
  </DialogSurface>;
}

function AttachmentPreview({ kind, name, url, text, delivery, source, wrap }: {
  kind: ReturnType<typeof attachmentPreviewKind>;
  name: string;
  url: string;
  text: string | null;
  delivery: AttachmentSheetDelivery;
  source: boolean;
  wrap: boolean;
}) {
  if (kind === "image" && /\.svg$/i.test(name)) return <SvgPreview url={url} name={name} />;
  if (kind === "image") return <img className="attachment-sheet-media" src={url} alt={name} />;
  if (kind === "video") return <video className="attachment-sheet-media" src={url} controls playsInline />;
  if (kind === "audio") return <audio className="attachment-sheet-audio" src={url} controls />;
  if (kind === "markdown" && text !== null && !source) return <div className="attachment-sheet-markdown"><MessageMarkdown body={text} enableLantorLinks={false} /></div>;
  if ((kind === "text" || kind === "markdown") && text !== null) return <SourcePreview text={text} wrap={wrap} />;
  return <div className="attachment-sheet-placeholder">
    <FileText size={36} />
    <p>No preview for this file here.</p>
    <p>{delivery === "share" ? "Use Share to open it in another app, or Download to save it." : "Use Download to save it."}</p>
  </div>;
}

function SourcePreview({ text, wrap }: { text: string; wrap: boolean }) {
  const lines = text.split("\n");
  return <>
  {lines.length > 10000 && <p role="status">Showing the first 10,000 lines. Copy or download to get the complete source.</p>}
  <div className={`attachment-source${wrap ? " wrap" : ""}`} aria-label="File source">
    {lines.slice(0, 10000).map((line, index) => <div className="attachment-source-line" key={index}>
      <span className="attachment-line-number" aria-hidden="true">{index + 1}</span><code>{line || " "}</code>
    </div>)}
  </div></>;
}

/**
 * WebKit (iPhone, and the macOS desktop app) paints an SVG's foreignObject
 * content unscaled when the <img> is laid out smaller than its intrinsic size,
 * so a narrow sheet clipped thread exports, which are HTML in a foreignObject.
 * Lay the image out at its intrinsic size and fit it with a transform instead.
 */
function SvgPreview({ url, name }: { url: string; name: string }) {
  const frameRef = useRef<HTMLDivElement>(null);
  const [natural, setNatural] = useState<{ width: number; height: number } | null>(null);
  const [frameWidth, setFrameWidth] = useState(0);

  useLayoutEffect(() => {
    const frame = frameRef.current;
    if (!frame) return;
    setFrameWidth(frame.clientWidth);
    const observer = new ResizeObserver(() => setFrameWidth(frame.clientWidth));
    observer.observe(frame);
    return () => observer.disconnect();
  }, []);

  const scale = natural && natural.width > 0 && frameWidth > 0 ? Math.min(1, frameWidth / natural.width) : 1;
  return <div ref={frameRef} className="attachment-sheet-svg-frame"
    style={natural ? { height: natural.height * scale } : undefined}>
    <img className="attachment-sheet-media attachment-sheet-svg" src={url} alt={name}
      style={natural
        ? { width: natural.width, height: natural.height, transform: `scale(${scale})` }
        : { visibility: "hidden" }}
      onLoad={(event) => setNatural({ width: event.currentTarget.naturalWidth, height: event.currentTarget.naturalHeight })} />
  </div>;
}
