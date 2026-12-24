import { describe, expect, it } from "vitest";
import { groups, visible, type KeePassEntry } from "./keepass";

const entry = (title: string, group: string): KeePassEntry => ({
  uuid: title,
  group,
  title,
  username: "admin",
  url: "",
});
const all = [entry("b", "Rete/Switch"), entry("a", ""), entry("c", "Retexyz")];

describe("keepass browser", () => {
  it("lists parent groups too", () => {
    expect(groups(all)).toEqual(["Rete", "Rete/Switch", "Retexyz"]);
  });

  it("filters by group, and searches everywhere", () => {
    const titles = (g: string, q: string) => visible(all, g, q).map((e) => e.title);
    expect(titles("", "")).toEqual(["a", "b", "c"]);
    expect(titles("Rete", "")).toEqual(["b"]);
    expect(titles("Rete", "admin retex")).toEqual(["c"]);
  });
});
