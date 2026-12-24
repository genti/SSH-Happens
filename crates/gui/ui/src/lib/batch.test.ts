import { describe, expect, it } from "vitest";
import { grouped, pool, report, summary, type Result } from "./batch";

const done = (id: number, text: string, status = 0): Result => ({
  id,
  name: `h${id}`,
  host: `10.0.0.${id}`,
  outcome: { state: "done", output: { status, text, truncated: false, timed_out: false } },
});
const failed: Result = { id: 9, name: "h9", host: "x", outcome: { state: "error", message: "no reply" } };
const waiting: Result = { id: 8, name: "h8", host: "y", outcome: { state: "waiting" } };

describe("a command on many hosts", () => {
  const results = [done(1, "active"), done(2, "inactive", 3), done(3, "active"), failed, waiting];

  it("counts what worked", () => {
    expect(summary(results)).toEqual({ ok: 2, failed: 2, pending: 1 });
  });

  it("puts equal answers together", () => {
    expect(grouped(results).map((g) => [g.status, g.names])).toEqual([
      ["succeeded", ["h1", "h3"]],
      ["error (code 3)", ["h2"]],
      ["not run", ["h9"]],
    ]);
  });

  it("writes a report with every host", () => {
    const text = report("systemctl is-active x", results);
    expect(text).toContain("succeeded: 2, with problems: 2, not completed: 1");
    expect(text).toContain("== h9 (x): not run\nno reply");
  });

  it("runs a few at a time and stops when asked", async () => {
    let running = 0;
    let most = 0;
    const seen: number[] = [];
    await pool(
      [1, 2, 3, 4, 5, 6],
      2,
      async (n) => {
        most = Math.max(most, ++running);
        await Promise.resolve();
        seen.push(n);
        running--;
      },
      () => seen.length >= 4,
    );
    expect(most).toBe(2);
    expect(seen.length).toBeLessThan(6);
  });
});
