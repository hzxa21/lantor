import { useEffect, useRef, useState } from "react";
import { apiInvoke, isTauriRuntime, openExternalUrl } from "../apiClient";
import type { CodeReview, ReviewSource } from "./CodeReviewPanel";
import { Modal } from "./Modal";
import "./CodeReviewPanel.css";

export type TaskCodeReviewContext = {
  pullUrl: string;
  agentId: string | null;
  agentName: string | null;
  review: CodeReview | null;
};

type Target = { channelId: string; taskId: string };

export function TaskCodeReviewAction({ channelId, taskId }: Target) {
  const [eligible, setEligible] = useState(false);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    let cancelled = false;
    void apiInvoke("load_task_code_review", { channelId, taskId }).then(context => {
      if (!cancelled) setEligible(context !== null);
    }).catch(() => {});
    return () => { cancelled = true; };
  }, [channelId, taskId]);

  if (!eligible) return null;
  return <>
    <div className="task-review-actions">
      <button type="button" onClick={() => setOpen(true)}>Interactive review</button>
    </div>
    {open && <TaskCodeReviewDialog channelId={channelId} taskId={taskId} onClose={() => setOpen(false)} />}
  </>;
}

export function TaskCodeReviewDialog({ channelId, taskId, onClose }: Target & { onClose: () => void }) {
  const [context, setContext] = useState<TaskCodeReviewContext | null>(null);
  const [loading, setLoading] = useState(true);
  const [comparison, setComparison] = useState<ReviewSource | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const actionInProgress = useRef(false);
  const preparing = context?.review?.status === "preparing";

  useEffect(() => {
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function refresh() {
      try {
        const result = await apiInvoke("load_task_code_review", { channelId, taskId });
        if (!cancelled) setContext(result);
      } catch (error) {
        if (!cancelled) setError(String(error));
      } finally {
        if (!cancelled) {
          setLoading(false);
          if (preparing) timer = setTimeout(() => void refresh(), 2000);
        }
      }
    }
    void refresh();
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [channelId, taskId, preparing]);

  async function run(action: () => Promise<void>) {
    if (actionInProgress.current) return;
    actionInProgress.current = true;
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (error) {
      setError(String(error));
    } finally {
      actionInProgress.current = false;
      setBusy(false);
    }
  }

  function remember(review: CodeReview) {
    setContext(current => current && { ...current, review });
    setComparison(null);
  }

  function reviewLink(label: string, url: string) {
    return <a href={url} target="_blank" rel="noopener" onClick={event => {
      if (isTauriRuntime()) {
        event.preventDefault();
        void run(() => openExternalUrl(url));
      }
    }}>{label} ↗</a>;
  }

  const review = context?.review;
  const agentId = context?.agentId;
  return <Modal open title="Interactive review" onClose={onClose}>
    <div className="code-review-panel">
      {loading && <p role="status">Loading review task…</p>}
      {!loading && !context && !error && <p>This task is not linked to a GitHub pull request.</p>}
      {context && <>
        <p><a href={context.pullUrl} target="_blank" rel="noopener">{context.pullUrl}</a></p>
        {review ? <>
          {preparing && <p role="status">Preparing git-viewed in this thread…</p>}
          {review.status === "ready" && review.links && <div className="code-review-actions">
            {reviewLink("Local review", review.links.local)}
            {review.links.public && reviewLink("Public review", review.links.public)}
          </div>}
          {review.status === "failed" && <>
            <p role="alert" className="code-review-error">{review.error}</p>
            <button type="button" disabled={busy} onClick={() => void run(async () => {
              remember(await apiInvoke("retry_code_review", { id: review.id }));
            })}>Retry preparation</button>
          </>}
        </> : <>
          <p>{context.agentName
            ? `Assigned to ${context.agentName}. The result will appear in the existing thread.`
            : "Assign an agent to this task first."}</p>
          <button type="button" disabled={busy || !context.agentId} onClick={() => void run(async () => {
            setComparison(null);
            setComparison(await apiInvoke("preview_code_review", {
              kind: "pr", repository: context.pullUrl, baseRef: "", headRef: "",
            }));
          })}>Preview comparison</button>
          {comparison && agentId && <div className="code-review-confirm">
            <code>{comparison.base} → {comparison.head}</code>
            <button type="button" disabled={busy} onClick={() => void run(async () => {
              remember(await apiInvoke("attach_code_review", {
                channelId, taskId, agentId, confirmed: comparison,
              }));
            })}>Confirm and prepare review</button>
          </div>}
        </>}
      </>}
      {error && <p role="alert" className="code-review-error">{error}</p>}
    </div>
  </Modal>;
}
