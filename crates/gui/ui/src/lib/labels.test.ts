import { describe, expect, it } from "vitest";
import { connectLabel, importSummary, outcomeText } from "./labels";

describe("interface texts", () => {
  it("names the palette entry of a session", () => {
    expect(connectLabel("web-01")).toBe("Connect: web-01");
  });

  it("says which side was updated", () => {
    expect(outcomeText("received")).toContain("This computer now holds");
  });

  it("sums up an import preview", () => {
    const result = { created: 6, updated: 1, skipped: 2, errors: [[3, "x"]] as [number, string][] };
    expect(importSummary(result)).toBe("6 new, 1 updated, 2 skipped, 1 errors");
  });
});
