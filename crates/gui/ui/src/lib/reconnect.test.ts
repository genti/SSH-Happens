import { describe, expect, it } from "vitest";
import { waitBefore, worthRetrying } from "./reconnect";

describe("reconnecting by itself", () => {
  it("waits longer each time and then leaves it to the user", () => {
    expect([0, 1, 2].map(waitBefore)).toEqual([2, 3, 5]);
    expect(waitBefore(9)).toBe(60);
    expect(waitBefore(10)).toBeNull();
  });
  it("retries only what the network can cure", () => {
    expect(worthRetrying("network")).toBe(true);
    // A refused password tried over and over would lock the account.
    for (const kind of ["error", "hostkey", "cancelled", "locked", "review", "keepass"])
      expect(worthRetrying(kind)).toBe(false);
  });
});
