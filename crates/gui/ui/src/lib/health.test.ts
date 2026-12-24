import { describe, expect, it } from "vitest";
import { duration, parseHealth, warnings } from "./health";

const answer = [
  "os=Debian GNU/Linux 13",
  "uptime=273600",
  "load=4.50",
  "cpus=4",
  "mem=8000000 2000000",
  "disk=1000 930",
  "updates=12",
  "reboot=1",
].join("\n");

describe("health of a host", () => {
  it("reads the answer of the script", () => {
    expect(parseHealth(answer)).toEqual({
      os: "Debian GNU/Linux 13",
      uptime: 273600,
      load: 4.5,
      cpus: 4,
      memory: 75,
      disk: 93,
      updates: 12,
      reboot: true,
    });
  });
  it("leaves out what is missing or not a number", () => {
    const found = parseHealth("Last login: today\nload=high\nmem=0 0\ndisk=100\nupdates=-1\ncpus=");
    expect(found).toEqual({ reboot: false });
  });
  it("points at what needs a look", () => {
    expect(warnings(parseHealth(answer))).toEqual(["load", "disk", "reboot"]);
    expect(warnings(parseHealth("disk=100 50\nload=1\ncpus=2"))).toEqual([]);
  });
  it("says how long a host has been up", () => {
    expect(duration(273600)).toBe("3 d");
    expect(duration(7300)).toBe("2 h");
    expect(duration(90)).toBe("1 min");
  });
});
