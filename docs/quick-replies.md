# Channel quick replies

Open a regular channel's Settings and use **Quick replies** to add, edit, remove, or reorder buttons. Each entry has a short button label and its own reply text. Configuration is shared by that channel's main composer and all of its thread composers, and is persisted on the server for other clients to receive through the existing channel refresh events. New channels start without presets. Direct-message settings are unchanged.

Selecting a button appends its text to the current draft on a new line, preserving existing text, mentions, references, and attachments. It focuses the input for editing. Sending remains an explicit action; choosing a quick reply does not send a message or approve a decision card. Mention the intended agent in the template when needed.

Limits are 12 replies per channel, 40 Unicode characters per trimmed label, and 2,000 per trimmed reply. Empty entries cannot be saved. Removing every entry hides the buttons. A failed save keeps the editor and its unsaved content open. Closing without saving discards quick reply edits.

`channels.quick_replies_json` is added by the idempotent database migration, with an empty-array default for existing channels. `update_channel` accepts optional `quickReplies`; omission/null preserves the stored list for older clients, and `[]` clears it. Validation and the existing channel-update transaction apply before publishing the refresh event. Channel responses include `quick_replies`. Deploy the backend and frontend together; older backends do not persist this setting.

Validation: `npm test`, `npm run test:quick-replies` (real settings, channel and thread components with fixture persistence; Chromium desktop/mobile), `npm run build`, `cargo test --manifest-path src-tauri/Cargo.toml`, and Clippy. Backend tests cover migration, validation rollback, channel isolation, persistence across migration and old-client preservation. Safari device behavior is not covered by the Chromium mobile viewport test.
