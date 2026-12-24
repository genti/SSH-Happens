import { describe, expect, it } from "vitest";
import { flatten, type MenuItem } from "./menu";

describe("menus", () => {
  it("names each command after its section and skips what cannot be used", () => {
    const run = () => {};
    const items: MenuItem[] = [
      {
        label: "File",
        items: [
          { label: "Importa", items: [{ label: "CSV…", run }] },
          "separator",
          { label: "Spento", disabled: true, run },
          { label: "Chiusa", disabled: true, items: [{ label: "x", run }] },
        ],
      },
    ];
    expect(flatten(items).map((c) => c.name)).toEqual(["File › Importa › CSV…"]);
  });
});
