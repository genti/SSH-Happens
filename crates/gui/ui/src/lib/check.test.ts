import { describe, expect, it } from "vitest";
import { report } from "./check";

describe("connectivity report", () => {
  it("lists every port with its outcome", () => {
    const ports = [
      { port: 22, state: "open" as const, message: "", millis: 3 },
      { port: 81, state: "silent" as const, message: "", millis: 5000 },
    ];
    expect(report("From a to b", { ports, ping: null })).toBe(
      "From a to b\n22: open (3 ms)\n81: no answer (filtered?) (5000 ms)",
    );
  });

  it("keeps the output of ping", () => {
    const ping = { ok: false, output: "100% packet loss" };
    expect(report("t", { ports: [], ping })).toBe("t\nping: no reply\n100% packet loss");
  });
});
