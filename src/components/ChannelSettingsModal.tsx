import { useLayoutEffect, useState } from "react";
import { MAX_QUICK_REPLIES, quickRepliesError } from "../quick-replies";
import { Channel, QuickReply } from "../types";
import { Modal } from "./Modal";

type ChannelSettingsModalProps = {
  open: boolean;
  channel: Channel | null;
  nameDraft: string;
  descriptionDraft: string;
  onNameChange: (value: string) => void;
  onDescriptionChange: (value: string) => void;
  onCancel: () => void;
  onSave: (replies: QuickReply[]) => Promise<void>;
};

export function ChannelSettingsModal({
  open,
  channel,
  nameDraft,
  descriptionDraft,
  onNameChange,
  onDescriptionChange,
  onCancel,
  onSave,
}: ChannelSettingsModalProps) {
  const [replies, setReplies] = useState<QuickReply[]>([]);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  useLayoutEffect(() => {
    if (!open) return;
    setReplies((channel?.quick_replies ?? []).map((reply) => ({ ...reply })));
    setSaveError(null);
  // Snapshot when opening; background refreshes must not replace unsaved edits.
  }, [open, channel?.id]);
  const validationError = quickRepliesError(replies);
  function updateReply(index: number, field: keyof QuickReply, value: string) {
    setReplies((current) => current.map((reply, i) => i === index ? { ...reply, [field]: value } : reply));
  }
  function moveReply(index: number, delta: number) {
    setReplies((current) => {
      const next = [...current];
      [next[index], next[index + delta]] = [next[index + delta], next[index]];
      return next;
    });
  }
  async function save() {
    if (saving || validationError) return;
    setSaving(true);
    setSaveError(null);
    try { await onSave(replies.map(({ label, body }) => ({ label: label.trim(), body: body.trim() }))); }
    catch (error) { setSaveError(error instanceof Error ? error.message : "Could not save channel settings. Try again."); }
    finally { setSaving(false); }
  }
  return (
    <Modal
      open={open}
      title={channel ? `#${channel.name} Settings` : "Edit channel"}
      onClose={onCancel}
      width={560}
    >
      {channel && (
        <div className="modal-form">
          <label>
            <span>Channel name</span>
            <input
              value={nameDraft}
              onChange={(event) => onNameChange(event.target.value)}
              placeholder="channel-name"
            />
          </label>
          <label>
            <span>Description</span>
            <textarea
              value={descriptionDraft}
              onChange={(event) => onDescriptionChange(event.target.value)}
              placeholder="What’s this channel for?"
            />
          </label>
          <fieldset className="quick-reply-settings" disabled={saving}>
            <legend>Quick replies</legend>
            <p>These buttons appear in this channel and its threads. Tap to add text to your draft, then edit and send.</p>
            {replies.map((reply, index) => <div className="quick-reply-editor" key={index}>
              <label><span>Button {index + 1}</span><input aria-label={`Quick reply ${index + 1} label`}
                value={reply.label} placeholder="Continue" onChange={(event) => updateReply(index, "label", event.target.value)} /></label>
              <label><span>Reply text</span><textarea aria-label={`Quick reply ${index + 1} text`}
                value={reply.body} placeholder="Please continue and report the result."
                onChange={(event) => updateReply(index, "body", event.target.value)} /></label>
              <div className="quick-reply-editor-actions">
                <button type="button" aria-label={`Move quick reply ${index + 1} up`} disabled={index === 0} onClick={() => moveReply(index, -1)}>Move up</button>
                <button type="button" aria-label={`Move quick reply ${index + 1} down`} disabled={index === replies.length - 1} onClick={() => moveReply(index, 1)}>Move down</button>
                <button type="button" aria-label={`Remove quick reply ${index + 1}`} onClick={() => setReplies((current) => current.filter((_, i) => i !== index))}>Remove</button>
              </div>
            </div>)}
            <button type="button" disabled={replies.length >= MAX_QUICK_REPLIES}
              onClick={() => setReplies((current) => [...current, { label: "", body: "" }])}>Add quick reply</button>
            <small>{replies.length} / {MAX_QUICK_REPLIES} replies · Labels up to 40 characters; text up to 2,000.</small>
            {validationError && <p role="alert">{validationError}</p>}
          </fieldset>
          {saveError && <p role="alert">{saveError}</p>}
          <div className="modal-actions">
            <button type="button" className="primary" disabled={!nameDraft.trim() || Boolean(validationError) || saving} onClick={() => { void save(); }}>{saving ? "Saving…" : "Save"}</button>
          </div>
        </div>
      )}
    </Modal>
  );
}
