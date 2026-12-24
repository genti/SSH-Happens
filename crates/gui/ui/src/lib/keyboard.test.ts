import { describe, expect, it } from "vitest";
import { remotePoint, scancode } from "./keyboard";

describe("remote desktop input", () => {
  it("knows the usual keys", () => {
    for (const [key, code] of [["Escape", 0x01], ["KeyA", 0x1e], ["KeyM", 0x32], ["Space", 0x39],
      ["F10", 0x44], ["Numpad0", 0x52], ["NumpadDecimal", 0x53], ["IntlBackslash", 0x56],
      ["F12", 0x58]] as const)
      expect(scancode(key), key).toEqual({ code, extended: false });
    expect(scancode("ArrowUp")).toEqual({ code: 0x48, extended: true });
    expect(scancode("Fn")).toBeNull();
  });

  it("maps a scaled picture to the remote screen", () => {
    const box = { left: 10, top: 20, width: 500, height: 400 };
    const size = { width: 1000, height: 800 };
    expect(remotePoint(260, 220, box, size)).toEqual({ x: 500, y: 400 });
    expect(remotePoint(0, 9999, box, size)).toEqual({ x: 0, y: 799 });
  });
});
