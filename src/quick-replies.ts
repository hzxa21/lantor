import type { QuickReply } from "./types";

export const MAX_QUICK_REPLIES = 12;

export function quickRepliesError(replies: QuickReply[]): string | null {
  if (replies.length > MAX_QUICK_REPLIES) return "A channel can have at most 12 quick replies.";
  for (const reply of replies) {
    const labelLength = Array.from(reply.label.trim()).length;
    const bodyLength = Array.from(reply.body.trim()).length;
    if (!labelLength || labelLength > 40) return "Each button needs a label of 1–40 characters.";
    if (!bodyLength || bodyLength > 2000) return "Each reply needs text of 1–2000 characters.";
  }
  return null;
}

export function appendQuickReply(draft: string, body: string): string {
  return draft + (draft && !draft.endsWith("\n") ? "\n" : "") + body;
}
