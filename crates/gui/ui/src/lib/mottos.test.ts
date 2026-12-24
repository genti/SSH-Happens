import { describe, expect, it } from "vitest";
import { mottos, nextMotto } from "./mottos";

describe("home page mottos", () => {
  it("never shows the same one twice in a row", () => {
    for (let current = 0; current < mottos.length; current++)
      for (const random of [0, 0.5, 0.999999]) {
        const next = nextMotto(current, () => random);
        expect(next).not.toBe(current);
        expect(mottos[next]).toBeDefined();
      }
  });

  it("can reach every one of the others", () => {
    const seen = new Set(mottos.map((_, i) => nextMotto(0, () => i / mottos.length)));
    expect(seen.size).toBe(mottos.length - 1);
  });
});
