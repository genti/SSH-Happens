import type { ImportResult } from "./api";

type Counts = Pick<ImportResult, "created" | "updated" | "skipped" | "errors">;

export const connectLabel = (session: string) => `Connect: ${session}`;

export const importSummary = (r: Counts) =>
  `${r.created} new, ${r.updated} updated, ${r.skipped} skipped, ${r.errors.length} errors`;
