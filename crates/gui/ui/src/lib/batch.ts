// One command on many hosts: how many at a time, and how to make the answers readable.
import type { CommandOutput, Id } from "./api";

export interface Target {
  id: Id;
  name: string;
  host: string;
}

export type Outcome =
  | { state: "waiting" }
  | { state: "running" }
  | { state: "done"; output: CommandOutput }
  | { state: "error"; message: string };

export interface Result extends Target {
  outcome: Outcome;
}

/** Ended with exit status zero. */
export const succeeded = (o: Outcome) => o.state === "done" && o.output.status === 0 && !o.output.timed_out;
export const finished = (o: Outcome) => o.state === "done" || o.state === "error";

export function status(o: Outcome): string {
  if (o.state === "waiting") return "waiting";
  if (o.state === "running") return "running";
  if (o.state === "error") return "not run";
  if (o.output.timed_out) return "did not finish in time";
  return o.output.status === 0 ? "succeeded" : `error (code ${o.output.status ?? "?"})`;
}

export function body(o: Outcome): string {
  if (o.state === "error") return o.message;
  if (o.state !== "done") return "";
  const cut = o.output.truncated ? "\n[output truncated]" : "";
  return (o.output.text || "(no output)") + cut;
}

export function summary(results: Result[]) {
  const ok = results.filter((r) => succeeded(r.outcome)).length;
  const done = results.filter((r) => finished(r.outcome)).length;
  return { ok, failed: done - ok, pending: results.length - done };
}

/** Hosts that answered the same way, together; the largest groups first. */
export function grouped(results: Result[]) {
  const groups = new Map<string, { status: string; ok: boolean; body: string; names: string[] }>();
  for (const r of results.filter((r) => finished(r.outcome))) {
    const key = `${status(r.outcome)}\n${body(r.outcome)}`;
    const found = groups.get(key);
    if (found) found.names.push(r.name);
    else
      groups.set(key, { status: status(r.outcome), ok: succeeded(r.outcome), body: body(r.outcome), names: [r.name] });
  }
  return [...groups.values()].sort((a, b) => b.names.length - a.names.length);
}

/** Text to paste in a ticket. */
export function report(command: string, results: Result[]): string {
  const { ok, failed, pending } = summary(results);
  const head = `${command}\nsucceeded: ${ok}, with problems: ${failed}${pending ? `, not completed: ${pending}` : ""}`;
  const hosts = results.map((r) => `== ${r.name} (${r.host}): ${status(r.outcome)}\n${body(r.outcome)}`.trimEnd());
  return [head, ...hosts].join("\n\n");
}

/** Runs `work` on every item, at most `atOnce` together; `stopped` skips those not started. */
export async function pool<T>(items: T[], atOnce: number, work: (item: T) => Promise<void>, stopped: () => boolean) {
  let next = 0;
  const worker = async () => {
    while (next < items.length && !stopped()) await work(items[next++]);
  };
  await Promise.all(Array.from({ length: Math.min(atOnce, items.length) }, worker));
}
