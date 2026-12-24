import { describe, expect, it } from "vitest";
import { closeQuestion } from "./closing";

describe("closing by hand", () => {
  it("asks nothing when nobody is logged in", () => {
    expect(closeQuestion([])).toBeNull();
  });
  it("names the session that would be logged out", () => {
    expect(closeQuestion(["web-1"])).toBe("You are still logged in to “web-1”. Closing logs you out.");
  });
  it("asks once for a whole tab", () => {
    expect(closeQuestion(["web-1", "db"])).toBe(
      "You are still logged in to 2 sessions (“web-1”, “db”). Closing logs you out.",
    );
  });
});
