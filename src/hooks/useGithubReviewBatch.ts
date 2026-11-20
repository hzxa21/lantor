import { useEffect, useRef, useState } from "react";
import type { Agent, GithubPullRequest, GithubReviewTaskResult } from "../types";

type ReviewState = {
  status: "starting" | "success" | "error";
  result?: GithubReviewTaskResult;
  error?: string;
};

/** Serial task creation keeps failures independent and never resubmits successes. */
export function useGithubReviewBatch(
  scope: string,
  pulls: GithubPullRequest[],
  agents: Agent[],
  create: (number: number, agentId: string) => Promise<GithubReviewTaskResult>,
) {
  const [selected, setSelected] = useState<number[]>([]);
  const [assignments, setAssignments] = useState<Record<number, string>>({});
  const [states, setStates] = useState<Record<number, ReviewState>>({});
  const [busy, setBusy] = useState(false);
  const running = useRef(false);
  const generation = useRef(0);
  const latest = useRef({ pulls, agents });
  latest.current = { pulls, agents };

  useEffect(() => {
    setSelected([]);
    setAssignments({});
    setStates({});
    setBusy(false);
    running.current = false;
    generation.current += 1;
    return () => { generation.current += 1; };
  }, [scope]);

  const available = (number: number) => pulls.some(p => p.number === number && !p.linked_thread_root_id)
    && states[number]?.status !== "success";
  const pending = selected.filter(available);
  const agentId = (number: number) => assignments[number] ?? agents[0]?.id ?? "";
  const valid = pending.length > 0 && pending.every(number => agents.some(a => a.id === agentId(number)));

  function select(number: number, checked: boolean) {
    if (running.current) return;
    setSelected(current => checked ? [...new Set([...current, number])] : current.filter(n => n !== number));
  }

  function selectVisible(numbers: number[]) {
    if (running.current) return;
    setSelected(current => [...new Set([...current, ...numbers.filter(available)])]);
  }

  async function start() {
    if (running.current || !valid) return;
    running.current = true;
    setBusy(true);
    const epoch = generation.current;
    const jobs = pending.map(number => ({ number, agentId: agentId(number) }));
    try {
      for (const job of jobs) {
        // Leaving the channel or rebinding it stops work not yet submitted.
        if (generation.current !== epoch) break;
        const pull = latest.current.pulls.find(p => p.number === job.number);
        if (!pull || pull.linked_thread_root_id) {
          setSelected(current => current.filter(n => n !== job.number));
          continue;
        }
        setStates(current => ({ ...current, [job.number]: { status: "starting" } }));
        try {
          if (!latest.current.agents.some(a => a.id === job.agentId)) throw new Error("Choose an available agent");
          const result = await create(job.number, job.agentId);
          if (generation.current !== epoch) break;
          setStates(current => ({ ...current, [job.number]: { status: "success", result } }));
          setSelected(current => current.filter(n => n !== job.number));
        } catch (error) {
          if (generation.current !== epoch) break;
          setStates(current => ({ ...current, [job.number]: {
            status: "error",
            error: error instanceof Error ? error.message : String(error),
          } }));
        }
      }
    } finally {
      if (generation.current === epoch) {
        running.current = false;
        setBusy(false);
      }
    }
  }

  return {
    pending, states, busy, valid, agentId, available, select, selectVisible, start,
    clear: () => { if (!running.current) setSelected([]); },
    assign: (number: number, id: string) => {
      if (!running.current) setAssignments(current => ({ ...current, [number]: id }));
    },
  };
}
