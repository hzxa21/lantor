import { Bookmark, Copy, MessageSquare } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

type MessageActionMenuProps = {
  x: number;
  y: number;
  isSaved: boolean;
  onCopyThreadReference: () => void | Promise<void>;
  onCopyMarkdown: () => void | Promise<void>;
  onToggleSaved: () => void;
  onClose: () => void;
};

export function MessageActionMenu({
  x,
  y,
  isSaved,
  onCopyThreadReference,
  onCopyMarkdown,
  onToggleSaved,
  onClose,
}: MessageActionMenuProps) {
  const openedAtRef = useRef(Date.now());
  const menuRef = useRef<HTMLDivElement>(null);
  const [copyError, setCopyError] = useState("");
  const [copying, setCopying] = useState<"markdown" | "reference" | null>(null);
  const [position, setPosition] = useState({ left: x, top: y });

  useLayoutEffect(() => {
    const bounds = menuRef.current?.getBoundingClientRect();
    if (!bounds) return;
    setPosition({
      left: Math.max(12, Math.min(x, window.innerWidth - bounds.width - 12)),
      top: Math.max(12, Math.min(y, window.innerHeight - bounds.height - 12)),
    });
  }, [x, y, copyError]);

  async function copy(kind: "markdown" | "reference") {
    setCopyError("");
    setCopying(kind);
    try { await (kind === "markdown" ? onCopyMarkdown() : onCopyThreadReference()); }
    catch { setCopyError("Could not copy. Select the message text and copy it manually."); }
    finally { setCopying(null); }
  }

  useEffect(() => {
    function handleClose() {
      if (Date.now() - openedAtRef.current < 350) return;
      onClose();
    }

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") onClose();
    }

    window.addEventListener("click", handleClose);
    window.addEventListener("scroll", handleClose, true);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("click", handleClose);
      window.removeEventListener("scroll", handleClose, true);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [onClose]);

  return createPortal(
    <div
      ref={menuRef}
      className="message-action-menu"
      style={position}
      onPointerDown={(event) => event.stopPropagation()}
      onClick={(event) => event.stopPropagation()}
      onContextMenu={(event) => event.stopPropagation()}
      role="menu"
    >
      <button type="button" onClick={() => { void copy("reference"); }} disabled={copying !== null}>
        <MessageSquare size={18} />
        <span>{copying === "reference" ? "Copying…" : "Copy thread link"}</span>
      </button>
      <button type="button" onClick={() => { void copy("markdown"); }} disabled={copying !== null}>
        <Copy size={18} />
        <span>{copying === "markdown" ? "Copying…" : "Copy markdown"}</span>
      </button>
      <button type="button" onClick={onToggleSaved}>
        <Bookmark size={18} />
        <span>{isSaved ? "Remove from Saved" : "Save"}</span>
      </button>
      {copyError && <p className="message-copy-error" role="alert">{copyError}</p>}
    </div>, document.body
  );
}
