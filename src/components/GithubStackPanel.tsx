import { useEffect, useRef, useState } from "react";
import { clientId } from "../client-id";
import { apiInvoke } from "../apiClient";
import type { Agent, GithubStackPull, GithubStackReview, GithubStackSummary } from "../types";
import { MessageMarkdown } from "./MessageMarkdown";
import "./GithubStackPanel.css";

type Props = { channelId: string; repository: string; agents: Agent[]; selected: number[]; onOpenThread: (id: string) => void };
export function GithubStackPanel({ channelId, repository, agents, selected, onOpenThread }: Props) {
  const [numbers, setNumbers] = useState(selected.join(", "));
  const [agentId, setAgentId] = useState(agents[0]?.id ?? "");
  const [pulls, setPulls] = useState<GithubStackPull[] | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [stacks, setStacks] = useState<GithubStackSummary[]>([]);
  const [details, setDetails] = useState<Record<string, GithubStackReview>>({});
  const [activeId, setActiveId] = useState<string | null>(null);
  const [reportIndex, setReportIndex] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const requestId = useRef(clientId());
  const panelRef = useRef<HTMLElement>(null);
  useEffect(() => { panelRef.current?.scrollIntoView({ block: "start" }); }, [activeId]);
  const mounted = useRef(true);
  const lock = useRef(false);
  const active = activeId ? details[activeId] : undefined;
  useEffect(() => {
    mounted.current = true;
    let stale = false;
    async function refresh() {
      try {
        const loaded = await apiInvoke("list_github_stacks", { channelId });
        const detail = activeId ? await apiInvoke("load_github_stack", { id: activeId }) : null;
        if (!stale && detail) setDetails(old => ({ ...old, [detail.id]: old[detail.id]?.revision > detail.revision ? old[detail.id] : detail }));
        if (!stale) { setLoadError(null); setStacks(previous => loaded.map(next => previous.find(old => old.id === next.id && old.revision > next.revision) ?? next)); }
      } catch (e) { if (!stale) setLoadError(String(e)); }
    }
    void refresh();
    const timer = window.setInterval(() => void refresh(), 5000);
    return () => { stale = true; mounted.current = false; window.clearInterval(timer); };
  }, [channelId, activeId]);
  function edit(value: string) { setNumbers(value); setPulls(null); setConfirmed(false); requestId.current = clientId(); }
  function newDraft() { setActiveId(null); setReportIndex(0); setPulls(null); setConfirmed(false); requestId.current = clientId(); }
  async function run(work: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true; setBusy(true); setError(null);
    try { await work(); } catch (e) { if (mounted.current) setError(String(e)); }
    finally { lock.current = false; if (mounted.current) setBusy(false); }
  }
  function update(stack: GithubStackReview) {
    if (!mounted.current) return;
    setDetails(old => ({ ...old, [stack.id]: stack }));
    setStacks(old => [stack, ...old.filter(s => s.id !== stack.id)]);
    setActiveId(stack.id);
  }
  const preview = () => run(async () => {
    const values = numbers.trim().split(/[\s,→]+/).filter(Boolean).map(Number);
    if (values.length < 2 || values.length > 20 || values.some(n => !Number.isSafeInteger(n) || n <= 0) || new Set(values).size !== values.length) throw new Error("Enter 2–20 different PR numbers, base first.");
    const result = await apiInvoke("preview_github_stack", { channelId, pullNumbers: values });
    if (mounted.current) { setPulls(result); setConfirmed(false); }
  });
  const start = () => run(async () => {
    if (!pulls || !confirmed || !agents.some(a => a.id === agentId)) return;
    update(await apiInvoke("create_github_stack", { channelId, agentId, requestId: requestId.current, pulls }));
    setReportIndex(0); setPulls(null); setConfirmed(false);
  });
  const act = (action: "pause" | "resume" | "retry" | "cancel") => run(async () => {
    if (active) update(await apiInvoke("github_stack_action", { id: active.id, action }));
  });
  return <section ref={panelRef} className="github-stack-panel" aria-label="Stack review">
    <header><div><h3>Stack review</h3><p>Read the whole stack → review each layer → summarize</p></div>
      {active && <button type="button" disabled={busy} onClick={newDraft}>New stack</button>}
    </header>
    <label>Saved stacks<select aria-label="Saved stacks" disabled={busy} value={activeId ?? ""} onChange={e => { if (!e.target.value) newDraft(); else { setActiveId(e.target.value); setReportIndex(0); } }}>
      <option value="">New stack</option>
      {stacks.map(s => <option key={s.id} value={s.id}>{s.pulls.map(p => `#${p.number}`).join(" → ")} · {s.status}</option>)}
    </select></label>
    {(error || loadError) && <p className="github-inline-error" role="alert">{error || loadError}</p>}
    {activeId && !active ? <p role="status">Loading saved stack…</p> : !active ? <div className="github-stack-setup">
      <div>
        <label>PR numbers · base → tip<input aria-label="Stack PR numbers" value={numbers} disabled={busy}
          placeholder="101, 102, 103" onChange={e => edit(e.target.value)} /></label>
        <p>Enter PRs from {repository}, including PRs outside the current filter. Each PR must target the previous PR’s branch.</p>
        <div className="github-stack-actions"><button type="button" disabled={busy || selected.length < 2} onClick={() => edit(selected.join(", "))}>Use selected PRs</button>
          <button type="button" disabled={busy} onClick={() => void preview()}>{busy ? "Checking…" : "Preview stack"}</button></div>
        {pulls && <ol className="github-stack-layers">{pulls.map((p,i) => <li key={p.number}>
          <strong>{repository}#{p.number}</strong> {p.title}
          <small>{p.baseRefName} → {p.headRefName} · {p.baseRefOid.slice(0,7)} → {p.headRefOid.slice(0,7)}</small>
          <div className="github-stack-actions">{[-1,1].map(delta => <button type="button" key={delta} aria-label={`Move PR ${p.number} ${delta < 0 ? "up" : "down"}`} disabled={busy || i+delta < 0 || i+delta >= pulls.length} onClick={() => {
            const next = pulls.map(p => p.number); [next[i],next[i+delta]] = [next[i+delta],next[i]]; edit(next.join(", "));
          }}>{delta < 0 ? "↑" : "↓"}</button>)}</div>
        </li>)}</ol>}
      </div>
      <div>
        <label>Agent for the entire stack<select aria-label="Stack review agent" value={agentId} disabled={busy} onChange={e => { setAgentId(e.target.value); requestId.current = clientId(); }}>
          {!agentId && <option value="">Choose agent</option>}{agents.map(a => <option key={a.id} value={a.id}>{a.display_name}</option>)}
        </select></label>
        <p>The agent reads all layers first, then reviews their individual changes in order. Reports stay here and in one task thread.</p>
        <p>A version change stops the stack. Closing this panel does not stop a running review.</p>
        <label className="github-stack-confirm"><input type="checkbox" checked={confirmed} disabled={!pulls || busy} onChange={e => setConfirmed(e.target.checked)} />I confirmed the base → tip order and pinned commits.</label>
        <button type="button" className="github-primary-action" disabled={busy || !pulls || !confirmed || !agents.some(a => a.id === agentId)} onClick={() => void start()}>Start stack review</button>
      </div>
    </div> : <>
      <div className="github-stack-actions"><strong role="status">{active.status} · {active.current}/{active.stages.length} stages complete</strong>
        <span>{agents.find(a => a.id === active.agent_id)?.display_name ?? "Assigned agent"}</span>
        {active.status === "running" && <button disabled={busy} onClick={() => void act("pause")}>Pause after current stage</button>}
        {active.status === "paused" && <button disabled={busy} onClick={() => void act("resume")}>Resume stack</button>}
        {active.status === "failed" && <button disabled={busy} onClick={() => void act("retry")}>Retry stage</button>}
        {!["completed","cancelled"].includes(active.status) && <button disabled={busy} onClick={() => void act("cancel")}>Cancel remaining stages</button>}
        <button onClick={() => onOpenThread(active.thread_root_id)}>Open stack thread</button>
      </div>
      {active.error && <p className="github-inline-error" role="alert">{active.error}</p>}
      {active.status === "paused" && <p>The current stage can finish; later stages wait for Resume.</p>}
      {active.status === "cancelled" && <p>No further stages will start. An already running agent turn may still finish.</p>}
      <div className="github-stack-progress"><ol className="github-stack-layers">{active.stages.map((stage,i) => <li key={stage.token}>
        <button type="button" aria-pressed={reportIndex===i} onClick={() => setReportIndex(i)}>
          <span>{stage.report ? "✓" : i === active.current ? "●" : "○"} {stage.title}</span>
          <small>{stage.report ? "Report saved" : i === active.current && stage.inbox_id ? "Dispatched · awaiting report" : "Waiting"}</small>
        </button>
      </li>)}</ol>
        <article className="github-stack-report" aria-label="Stage report"><h4>{active.stages[reportIndex]?.title}</h4>
          {active.stages[reportIndex]?.report ? <MessageMarkdown body={active.stages[reportIndex].report!} /> : <p>No completed report yet. Dispatching a task does not mark its review complete.</p>}
        </article>
      </div>
    </>}
  </section>;
}
