import { describe, expect, it } from "vitest";
import { certificateQuestion, placement } from "./web";

const box = { x: 300, y: 80, width: 900, height: 600 };

describe("web pages", () => {
  it("are laid over the pane only while nothing may be on top", () => {
    expect(placement(box, true)).toEqual(box);
    expect(placement(box, false)).toBeNull();
    expect(placement({ ...box, width: 0 }, true)).toBeNull();
  });

  it("asks about an unknown certificate and blocks a changed one", () => {
    const certificate = { key: 1, host: "nas.lan", port: 8443, fingerprint: "ab12", stored: null };
    expect(certificateQuestion(certificate)).toContain("nas.lan:8443");
    expect(certificateQuestion(certificate)).toContain("ab12");
    expect(certificateQuestion({ ...certificate, stored: "cd34" })).toContain("CHANGED");
  });
});
