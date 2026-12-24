import { describe, expect, it } from "vitest";
import { loggedOut } from "./logout";

describe("a pane closes by itself", () => {
  it("when the user logs out of a shell, whatever the last command returned", () => {
    expect(loggedOut("ssh", 0, true)).toBe(true);
    expect(loggedOut("ssh", 1, true)).toBe(true);
  });
  it("not when the connection is lost, which must stay readable", () => {
    expect(loggedOut("ssh", null, true)).toBe(false);
  });
  it("not when the server ends a session nobody typed in, such as a refused account", () => {
    expect(loggedOut("ssh", 1, false)).toBe(false);
  });
  it("when an external remote desktop client ends without errors", () => {
    expect(loggedOut("rdp", 0, false)).toBe(true);
    expect(loggedOut("rdp", 131, false)).toBe(false);
    expect(loggedOut("rdp", null, false)).toBe(false);
  });
});
