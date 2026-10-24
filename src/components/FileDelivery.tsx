import { useState } from "react";
import { revealInFileManager } from "../apiClient";
import {
  attachmentSheetDelivery,
  displaySavedPath,
  revealActionLabel,
  triggerBrowserDownload,
  type AttachmentSheetDelivery,
} from "../attachment-sheet";

type DeliveryNotice = { kind: "success" | "error"; message: string; savedPath?: string };

export type ReadyFile = { file: File; url: string; downloadUrl?: string };

function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error || "Unknown error");
}

function canShareFile(file: File) {
  try {
    return typeof navigator.share === "function" && navigator.canShare?.({ files: [file] }) === true;
  } catch {
    return false;
  }
}

export function deliveryLabel(delivery: AttachmentSheetDelivery, saving: boolean) {
  if (delivery === "share") return "Share";
  return saving ? "Saving…" : "Download";
}

/**
 * The share, download or save button of the file sheet and the report reader
 * (see attachmentSheetDelivery). `saveToDownloads` writes the file in the
 * desktop app and returns where it went.
 */
export function useFileDelivery(ready: ReadyFile | null, saveToDownloads: (file: File) => Promise<string>) {
  const [notice, setNotice] = useState<DeliveryNotice | null>(null);
  const [saving, setSaving] = useState(false);
  const [sharing, setSharing] = useState(false);
  const delivery = attachmentSheetDelivery({ shareable: ready ? canShareFile(ready.file) : true });

  async function save(file: File) {
    setSaving(true);
    try {
      const path = await saveToDownloads(file);
      setNotice({ kind: "success", message: `Saved to ${displaySavedPath(path)}`, savedPath: path });
    } catch (error) {
      setNotice({ kind: "error", message: `Couldn’t save: ${errorMessage(error)}` });
    } finally {
      setSaving(false);
    }
  }

  async function reveal(path: string) {
    try {
      await revealInFileManager(path);
    } catch (error) {
      setNotice({ kind: "error", message: `Couldn’t show this file: ${errorMessage(error)}` });
    }
  }

  function download() {
    if (!ready) return;
    setNotice(null);
    if (delivery === "save") void save(ready.file);
    else triggerBrowserDownload(ready.downloadUrl ?? ready.url, ready.file.name);
  }

  // Invoke share before any await so the user's tap still authorizes sharing.
  async function deliver() {
    if (!ready) return;
    setNotice(null);
    if (delivery !== "share") {
      download();
      return;
    }
    setSharing(true);
    try {
      await navigator.share({ files: [ready.file] });
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") return;
      setNotice({ kind: "error", message: "This file could not be shared. Try Download instead." });
    } finally {
      setSharing(false);
    }
  }

  function showError(message: string, error: unknown) {
    setNotice({ kind: "error", message: `${message}: ${errorMessage(error)}` });
  }

  const savedPath = notice?.savedPath;
  const noticeView = notice && <p className={notice.kind === "error" ? "attachment-sheet-error" : "attachment-sheet-notice"}
    role={notice.kind === "error" ? "alert" : "status"}>
    <span>{notice.message}</span>
    {savedPath && <button type="button" className="attachment-sheet-reveal"
      onClick={() => void reveal(savedPath)}>{revealActionLabel()}</button>}
  </p>;

  return { delivery, saving, sharing, download, deliver, hasError: notice?.kind === "error", notice: noticeView, clearNotice: () => setNotice(null), showError };
}
