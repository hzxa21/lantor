import { clientId } from "../client-id";
import { useEffect, useRef, useState } from "react";
import { apiInvoke, isTauriRuntime, openExternalUrl } from "../apiClient";
import type { Agent } from "../types";
import { Modal } from "./Modal";
import "./CodeReviewPanel.css";
export type ReviewSource = {
    kind: string;
    repository: string;
    base: string;
    head: string;
    label: string;
};
export type ReviewInput = {
    kind: string;
    repository: string;
    baseRef: string;
    headRef: string;
};
export type CodeReview = {
    id: string;
    logicalId: string;
    entryId?: string;
    links?: {local: string; public: string | null};
    channelId: string;
    agentId: string;
    threadRootId: string;
    source: ReviewSource;
    status: string;
    error: string | null;
    serverUrl: string | null;
    paused: boolean;
};
export function CodeReviewPanel({ channelId, agents, onClose }: {
    channelId: string;
    agents: Agent[];
    onClose: () => void;
}) {
    const [input, setInput] = useState<ReviewInput>({ kind: "local", repository: "", baseRef: "main", headRef: "HEAD" });
    const [preview, setPreview] = useState<ReviewSource | null>(null);
    const [confirmed, setConfirmed] = useState(false);
    const [agentId, setAgent] = useState(agents[0]?.id ?? "");
    const [desktopOrigin, setDesktopOrigin] = useState<string | null>(null);
    useEffect(() => { if(isTauriRuntime()) void apiInvoke("bootstrap", {}).then(data=>setDesktopOrigin(data.web_base_url)).catch(e=>setError(String(e))); },[]);
    const [sessions, setSessions] = useState<CodeReview[]>([]);
    const [previousId, setPrevious] = useState<string | null>(null);
    const [error, setError] = useState("");
    const [loadError, setLoadError] = useState("");
    const loadSequence=useRef(0);
    const [busy, setBusy] = useState(false);
    const requestId = useRef(clientId());
    const busyRef = useRef(false);
    useEffect(() => {
        let cancelled=false;
        const refresh=async()=>{
            const sequence=++loadSequence.current;
            try {
                const rows=await apiInvoke("list_code_reviews",{channelId});
                if(!cancelled && sequence===loadSequence.current){setSessions(rows);setLoadError("");}
            } catch(e) {if(!cancelled && sequence===loadSequence.current)setLoadError(String(e));}
        };
        void refresh();const timer=setInterval(()=>void refresh(),2000);
        return ()=>{cancelled=true;clearInterval(timer);};
    },[channelId]);
    const change = (patch: Partial<ReviewInput>) => { setInput({ ...input, ...patch }); setPreview(null); setConfirmed(false); requestId.current = clientId(); };
    async function execute(fn: () => Promise<void>) { if (busyRef.current)
        return; busyRef.current = true; setBusy(true); setError(""); try {
        await fn();
    }
    catch (e) {
        setError(String(e));
    }
    finally {
        busyRef.current = false;
        setBusy(false);
    } }
    return <Modal open title="Code reviews" onClose={onClose} width={920}><div className="code-review-panel">
 <p>Review a local branch or GitHub PR with an agent. Comments and follow-ups stay beside the code.</p>
 <div className="code-review-source"><label>Source<select aria-label="Review source" value={input.kind} disabled={busy} onChange={e => { change({ kind: e.target.value, repository: "" }); setPrevious(null); }}><option value="local">Local branch</option><option value="pr">GitHub PR</option></select></label>
 <label>{input.kind === "local" ? "Repository on Lantor host" : "GitHub PR URL"}<input value={input.repository} disabled={busy} placeholder={input.kind === "local" ? "/path/to/repository" : "https://github.com/owner/repo/pull/123"} onChange={e => change({ repository: e.target.value })}/></label>
 {input.kind === "local" && <><label>Base branch<input value={input.baseRef} disabled={busy} onChange={e => change({ baseRef: e.target.value })}/></label><label>Head branch<input value={input.headRef} disabled={busy} onChange={e => change({ headRef: e.target.value })}/></label></>}
 <label>Responsible agent<select aria-label="Responsible agent" value={agentId} disabled={busy} onChange={e => { setAgent(e.target.value); requestId.current = clientId(); }}>{agents.map(a => <option key={a.id} value={a.id}>{a.display_name}</option>)}</select></label>
 </div>
 {previousId && <p>Updating this review in place. Earlier discussions stay on their original commits. <button onClick={() => setPrevious(null)}>Create separate review</button></p>}
 <button disabled={busy || !input.repository.trim()} onClick={() => void execute(async () => { setPreview(await apiInvoke("preview_code_review", input)); setConfirmed(false); requestId.current = clientId(); })}>Preview comparison</button>
 {preview && <div className="code-review-confirm"><b>{preview.label}</b><p>{preview.repository}</p><code>{preview.base} → {preview.head}</code><label><input type="checkbox" checked={confirmed} onChange={e => setConfirmed(e.target.checked)}/> Review these fixed commits; exclude uncommitted changes.</label><button disabled={busy || !confirmed || !agentId} onClick={() => void execute(async () => { const s = await apiInvoke("create_code_review", { requestId: requestId.current, channelId, agentId, input, confirmed: preview, previousId }); ++loadSequence.current; setSessions(rows => [{...s, entryId: previousId ? rows.find(r=>r.id===previousId)?.entryId ?? previousId : s.id}, ...rows.filter(r => r.id !== s.id && r.id !== previousId)]); setPreview(null); setConfirmed(false); setPrevious(null); })}>{busy ? "Preparing…" : "Prepare review"}</button></div>}
 {(error || loadError) && <p role="alert" className="code-review-error">{error || loadError}</p>}
 <h3>Saved reviews</h3>{sessions.length === 0 ? <p>No reviews yet.</p> : sessions.map(s => <article className="code-review-session" key={s.id}><div><b>{s.source.label}</b><span>{s.status}{s.paused ? " · Auto-reply paused" : ""}</span></div><code>{s.source.base.slice(0, 12)} → {s.source.head.slice(0, 12)}</code>{s.error && <p role="alert" className="code-review-error">{s.error}</p>}<div className="code-review-actions">{s.status === "ready" && <a href={`${isTauriRuntime() ? desktopOrigin ?? "" : ""}/reviews/${s.entryId ?? s.id}/`} target="_blank" rel="noopener" onClick={event=>{if(isTauriRuntime()){event.preventDefault();if(!desktopOrigin){setError("Enable Lantor web access to open the code review.");return;}void openExternalUrl(`${desktopOrigin}/reviews/${s.entryId ?? s.id}/`).catch(e=>setError(String(e)));}}}>Open review ↗</a>}{s.status === "ready" && s.links && <><a href={s.links.local} target="_blank" rel="noopener" title="On the Lantor host">Local review ↗</a>{s.links.public ? <a href={s.links.public} target="_blank" rel="noopener">Public review ↗</a> : <span>Public URL not configured</span>}</>}<a href={`/#/message/${s.threadRootId}`} onClick={onClose}>Lantor conversation</a>{s.status === "failed" && <button disabled={busy} onClick={() => void execute(async () => { await apiInvoke("retry_code_review", { id: s.id }); })}>Retry preparation</button>}<button disabled={busy} onClick={() => { change({ kind: s.source.kind, repository: s.source.kind === "local" ? s.source.repository : s.source.label, headRef: s.source.kind === "local" ? s.source.label.split(" → ").slice(1).join(" → ") : "HEAD", baseRef: s.source.kind === "local" ? s.source.label.split(" → ")[0] : "main" }); setPrevious(s.id); }}>Update review</button></div></article>)}
 </div></Modal>;
}
