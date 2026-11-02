import type { RefObject } from "react";
import type { QuickReply } from "../types";
import { appendQuickReply } from "../quick-replies";

export function QuickReplies({ replies, textareaRef, onInsert }: {
  replies?: QuickReply[];
  textareaRef: RefObject<HTMLTextAreaElement | null>;
  onInsert: (value: string) => void;
}) {
  if (!replies?.length) return null;
  return <div className="quick-replies" role="group" aria-label="Quick replies">
    {replies.map((reply, index) => <button key={index} type="button" title={reply.body}
      onMouseDown={(event) => event.preventDefault()}
      onClick={() => {
        const textarea = textareaRef.current;
        if (!textarea) return;
        const value = appendQuickReply(textarea.value, reply.body);
        onInsert(value);
        // Focus within the tap to keep the soft keyboard available on iOS.
        textarea.focus();
        requestAnimationFrame(() => {
          if (textareaRef.current === textarea) textarea.setSelectionRange(value.length, value.length);
        });
      }}>{reply.label}</button>)}
  </div>;
}
