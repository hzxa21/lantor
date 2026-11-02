import { useState } from "react";
import { createRoot } from "react-dom/client";
import { Conversation } from "../../../src/components/Conversation";
import { ThreadPanel } from "../../../src/components/ThreadPanel";
import { ChannelSettingsModal } from "../../../src/components/ChannelSettingsModal";
import type { Channel, Message } from "../../../src/types";
import "../../../src/styles.css";
const noop = () => {};
const initial: Channel[] = ["alpha", "beta"].map((name, index) => ({ id: name, name, description: "", kind: "channel", dm_agent_id: null,
  unread_count: 0, github_unread_count: 0, github_review_synced_at: null,
  quick_replies: index ? [{ label: "其他频道", body: "Only beta" }] : [] }));
const rootMessage: Message = { id: "root", channel_id: "alpha", thread_root_id: null, seq: 1, sender_role: "owner", sender_name: "Owner", sender_agent_id: null,
  body: "Review this change", is_task: false, thread_followed: false, delivery_state: "complete", stream_key: "", task_number: null, task_status: null,
  attachments: [], artifacts: [], created_at: "2026-11-03T00:00:00Z", updated_at: "2026-11-03T00:00:00Z" };
function Fixture() {
  const [channels, setChannels] = useState<Channel[]>(() => JSON.parse(localStorage.getItem("quick-fixture") || "null") || initial);
  const [selected, setSelected] = useState(0);
  const [thread, setThread] = useState(false);
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState("");
  const [reply, setReply] = useState("");
  const [name, setName] = useState("alpha");
  const [description, setDescription] = useState("");
  const [sent, setSent] = useState<string[]>([]);
  const [fail, setFail] = useState(false);
  const channel = channels[selected];
  const root = { ...rootMessage, id: `root-${channel.id}`, channel_id: channel.id };
  const shared = { channel, channels, agents: [], channelAgents: [], ownerProfile: { display_name: "Owner", avatar: "O", description: "" },
    agentActivities: [], agentRuns: [], agentWorkItems: [], messages: [root], activeRoot: root, taskTitleDrafts: {},
    setTaskTitleDraft: noop, saveTaskTitle: noop, claimTask: noop, updateTaskStatus: noop,
    openAgentDetail: noop, openArtifact: noop, onReferenceMessageJump: noop, onReferenceThreadJump: noop,
    shareBaseUrl: null, savedMessageIds: new Set<string>(), focusedMessageId: null, showImageThumbnails: false, onToggleMessageSaved: noop };
  function settings() {setName(channel.name);setDescription(channel.description);setOpen(true);}
  return <main style={{display:"flex",flexDirection:"column",height:"100dvh"}}>
    <nav style={{display:"flex",gap:8,flexWrap:"wrap"}}>
      <button onClick={settings}>Edit quick replies</button>
      <button onClick={() => {setSelected(1-selected);setDraft("");setReply("");}}>Switch channel</button>
      <button onClick={() => setThread(!thread)}>Toggle thread</button>
      <button onClick={() => setFail(!fail)}>Toggle save failure</button>
      <button onClick={() => setChannels(structuredClone(channels))}>Background refresh</button>
      <output aria-label="Sent count">{sent.length}</output>
    </nav>
    <style>{`.fixture-view > .conversation, .fixture-view > .thread { position: relative; inset: auto; transform: none; grid-column: 1; grid-row: 1; width: 100%; height: 100%; }`}</style>
    <div className="fixture-view" style={{minHeight:0,flex:1,display:"grid"}}>
      {!thread && <Conversation {...shared} activeTab="chat" rootMessages={[root]} threadReplyCounts={{}} threadUnreadCounts={{}} threadReplySummaries={{}}
        visibleTasks={[]} draft={draft} draftAttachments={[]} setActiveTab={noop} setActiveThreadId={noop} openMobileSidebar={noop}
        canNavigateBack={false} canNavigateForward={false} navigateBack={noop} navigateForward={noop}
        openChannelSettingsModal={settings} deleteChannel={noop} openChannelAgentsModal={noop} taskForMessage={() => null} openTask={noop}
        createGithubReviewTask={async () => {throw Error("unused");}} createGithubIssueTask={async () => {throw Error("unused");}}
        setDraft={setDraft} addDraftAttachments={noop} removeDraftAttachment={noop}
        sendRootMessage={(_, body) => {setSent([...sent,body || ""]);setDraft("");}}
        hasMoreRootMessages={false} isLoadingOlderRootMessages={false} onLoadOlderRootMessages={async () => {}} />}
      {thread && <ThreadPanel {...shared} activeTask={null} replies={[]} unreadCount={0} replyDraft={reply} replyAttachments={[]}
        onClose={noop} setReplyDraft={setReply} addReplyAttachments={noop} removeReplyAttachment={noop}
        sendReply={(body) => {setSent([...sent,body || ""]);setReply("");}} onLocateRoot={noop} onResizeStart={noop} />}
    </div>
    <ChannelSettingsModal open={open} channel={channel} nameDraft={name} descriptionDraft={description}
      onNameChange={setName} onDescriptionChange={setDescription} onCancel={() => setOpen(false)} onSave={async (quick_replies) => {
        if(fail)throw Error("Server unavailable");
        const updated = channels.map((c,i) => i === selected ? {...c,name,description,quick_replies} : c);
        setChannels(updated);localStorage.setItem("quick-fixture",JSON.stringify(updated));setOpen(false);
      }} />
  </main>;
}
createRoot(document.getElementById("root")!).render(<Fixture />);
