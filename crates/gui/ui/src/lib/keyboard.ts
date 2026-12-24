// Physical keys (KeyboardEvent.code) to PC scan codes, set 1: the remote system applies its
// own keyboard layout.

export interface Scancode {
  code: number;
  extended: boolean;
}

const rows: [number, string[]][] = [
  [0x01, ["Escape", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8",
    "Digit9", "Digit0", "Minus", "Equal", "Backspace", "Tab", "KeyQ", "KeyW", "KeyE", "KeyR",
    "KeyT", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP", "BracketLeft", "BracketRight", "Enter",
    "ControlLeft", "KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH", "KeyJ", "KeyK", "KeyL",
    "Semicolon", "Quote", "Backquote", "ShiftLeft", "Backslash", "KeyZ", "KeyX", "KeyC", "KeyV",
    "KeyB", "KeyN", "KeyM", "Comma", "Period", "Slash", "ShiftRight", "NumpadMultiply",
    "AltLeft", "Space", "CapsLock", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9",
    "F10", "NumLock", "ScrollLock", "Numpad7", "Numpad8", "Numpad9", "NumpadSubtract",
    "Numpad4", "Numpad5", "Numpad6", "NumpadAdd", "Numpad1", "Numpad2", "Numpad3", "Numpad0",
    "NumpadDecimal"]],
  [0x56, ["IntlBackslash", "F11", "F12"]],
];

const extended: Record<string, number> = {
  NumpadEnter: 0x1c, ControlRight: 0x1d, NumpadDivide: 0x35, PrintScreen: 0x37, AltRight: 0x38,
  Home: 0x47, ArrowUp: 0x48, PageUp: 0x49, ArrowLeft: 0x4b, ArrowRight: 0x4d, End: 0x4f,
  ArrowDown: 0x50, PageDown: 0x51, Insert: 0x52, Delete: 0x53, MetaLeft: 0x5b, MetaRight: 0x5c,
  ContextMenu: 0x5d,
};

const table = new Map<string, Scancode>([
  ...rows.flatMap(([first, names]) =>
    names.map((name, i): [string, Scancode] => [name, { code: first + i, extended: false }]),
  ),
  ...Object.entries(extended).map(
    ([name, code]): [string, Scancode] => [name, { code, extended: true }],
  ),
]);

export const scancode = (key: string) => table.get(key) ?? null;

/** Where a point of the displayed picture falls on the remote screen. */
export function remotePoint(
  x: number,
  y: number,
  box: { left: number; top: number; width: number; height: number },
  size: { width: number; height: number },
) {
  const clamp = (value: number, max: number) => Math.max(0, Math.min(max - 1, Math.floor(value)));
  return {
    x: clamp(((x - box.left) * size.width) / box.width, size.width),
    y: clamp(((y - box.top) * size.height) / box.height, size.height),
  };
}
