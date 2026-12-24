import { describe, expect, it } from "vitest";
import css from "../app.css?raw";
import { terminalThemes } from "./theme";

function luminance(hex: string) {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string) {
  const [high, low] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (high + 0.05) / (low + 0.05);
}

function tokens(selector: string) {
  const block = css.slice(css.indexOf(`${selector} {`)).split("}")[0];
  return Object.fromEntries([...block.matchAll(/--([\w-]+): (#[0-9a-f]{6});/g)].map((m) => [m[1], m[2]]));
}

const light = tokens(":root");
const themes = { light, dark: { ...light, ...tokens(':root[data-theme="dark"]') } };

describe.each(Object.entries(themes))("%s theme (WCAG AA)", (name, t) => {
  it("keeps text readable", () => {
    const pairs = [
      ...["text", "muted", "success", "warning", "danger"].flatMap((ink) =>
        ["bg", "panel", "hover", "selected"].map((ground) => [ink, ground]),
      ),
      ["accent-text", "accent"],
    ];
    for (const [ink, ground] of pairs)
      expect(contrast(t[ink], t[ground]), `${ink} on ${ground}`).toBeGreaterThanOrEqual(4.5);
  });

  it("shows the edges of controls", () => {
    for (const ground of ["bg", "panel"])
      expect(contrast(t["control-border"], t[ground]), ground).toBeGreaterThanOrEqual(3);
    expect(contrast(t.accent, t.bg)).toBeGreaterThanOrEqual(3);
  });

  it("keeps the terminal readable", () => {
    const { background, foreground, ...rest } = terminalThemes[name as "light" | "dark"];
    expect(t.terminal).toBe(background);
    expect(contrast(foreground!, background!)).toBeGreaterThanOrEqual(7);
    for (const colour of ["red", "green", "yellow", "blue", "magenta", "cyan", "white"] as const)
      expect(contrast(rest[colour]!, background!), colour).toBeGreaterThanOrEqual(4.5);
  });
});
