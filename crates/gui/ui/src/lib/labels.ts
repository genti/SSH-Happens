import type { ImportResult, SyncOutcome } from "./api";

type Counts = Pick<ImportResult, "created" | "updated" | "skipped" | "errors">;

export const connectLabel = (session: string) => `Connect: ${session}`;

export const outcomeText = (outcome: Exclude<SyncOutcome, "conflict">) =>
  ({
    uptodate: "This computer and the remote copy are already the same.",
    sent: "The remote copy now holds what is on this computer.",
    received: "This computer now holds what was in the remote copy.",
  })[outcome];

export const importSummary = (r: Counts) =>
  `${r.created} new, ${r.updated} updated, ${r.skipped} skipped, ${r.errors.length} errors`;
