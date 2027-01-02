export const actions = [
  "MinimizeGame",
  "RestoreGame",
  "Screenshot",
  "ToggleOverlay",
  "ToggleUpscale",
] as const;
export type Action = (typeof actions)[number];
export type Chord = { enabled: boolean; modifiers: number; key: number };
export type Keys = Record<Action, Chord>;
export type Controls = { enabled: boolean; keys: Keys };
export type Capture = { format: "png" | "jpg"; quality: number; sound: boolean; prefix: string };
export type Options = {
  overlay: { enabled: boolean; hide: boolean; show_fps: boolean; seconds: number };
  controls: Controls;
  defaults: Controls;
  capture: Capture;
  folder: string | null;
  default_folder: string;
  unavailable: boolean;
  issues: Action[];
};
export function validOverlayDelay(value: number) {
  return Number.isInteger(value) && value >= 1 && value <= 60;
}
export function overlayHint(controls: Controls, tr = (text: string) => text) {
  const key = controls.keys.ToggleOverlay;
  return controls.enabled && key.enabled && key.key
    ? tr("Чтобы показать или скрыть панель во время игры, нажмите") + " " + chordLabel(key) + "."
    : tr("Показать или скрыть панель можно в карточке запущенной игры.");
}
export const labels: Record<Action, string> = {
  MinimizeGame: "Свернуть игру",
  RestoreGame: "Вернуть игру",
  Screenshot: "Сделать скриншот",
  ToggleOverlay: "Показать оверлей",
  ToggleUpscale: "Масштабирование",
};
const special: Record<string, [number, string]> = {
  Backspace: [8, "Backspace"],
  Tab: [9, "Tab"],
  Enter: [13, "Enter"],
  Pause: [19, "Pause"],
  CapsLock: [20, "Caps Lock"],
  Escape: [27, "Esc"],
  Space: [32, "Space"],
  PageUp: [33, "PageUp"],
  PageDown: [34, "PageDown"],
  End: [35, "End"],
  Home: [36, "Home"],
  ArrowLeft: [37, "←"],
  ArrowUp: [38, "↑"],
  ArrowRight: [39, "→"],
  ArrowDown: [40, "↓"],
  PrintScreen: [44, "PrintScreen"],
  Insert: [45, "Insert"],
  Delete: [46, "Delete"],
  NumpadMultiply: [106, "Num*"],
  NumpadAdd: [107, "Num+"],
  NumpadSubtract: [109, "Num-"],
  NumpadDecimal: [110, "Num."],
  NumpadDivide: [111, "Num/"],
  NumLock: [144, "Num Lock"],
  ScrollLock: [145, "Scroll Lock"],
  Semicolon: [186, ";"],
  Equal: [187, "="],
  Comma: [188, ","],
  Minus: [189, "-"],
  Period: [190, "."],
  Slash: [191, "/"],
  Backquote: [192, "`"],
  BracketLeft: [219, "["],
  Backslash: [220, "\\"],
  BracketRight: [221, "]"],
  Quote: [222, "'"],
  IntlBackslash: [226, "\\"],
};
export function readChord(
  e: Pick<KeyboardEvent, "code" | "altKey" | "ctrlKey" | "shiftKey" | "metaKey">,
): Chord | null {
  const code = e.code;
  const key = /^Key[A-Z]$|^Digit\d$/.test(code)
    ? code.charCodeAt(code.length - 1)
    : /^F([1-9]|1\d|2[0-4])$/.test(code)
      ? 111 + Number(code.slice(1))
      : /^Numpad\d$/.test(code)
        ? 96 + Number(code.slice(-1))
        : special[code]?.[0];
  return key
    ? {
        key,
        modifiers: (e.ctrlKey ? 2 : 0) | (e.altKey ? 1 : 0) | (e.shiftKey ? 4 : 0) | (e.metaKey ? 8 : 0),
        enabled: true,
      }
    : null;
}
export function chordLabel({ key, modifiers: m }: Chord) {
  if (!key) return "Не назначено";
  const name =
    key >= 112 && key <= 135
      ? "F" + (key - 111)
      : key >= 96 && key <= 105
        ? "Num" + (key - 96)
        : (Object.values(special).find(([n]) => n === key)?.[1] ?? String.fromCharCode(key));
  return [m & 2 && "Ctrl", m & 1 && "Alt", m & 4 && "Shift", m & 8 && "Win", name]
    .filter(Boolean)
    .join(" + ");
}
export function conflict(keys: Keys, tr = (key: string) => key) {
  const used = new Map<number, Action>();
  for (const action of actions) {
    const key = keys[action];
    if (!key?.enabled || !key.key) continue;
    const id = key.modifiers * 256 + key.key;
    const existing = used.get(id);
    if (existing)
      return tr("«{first}» и «{second}» используют {keys}. Выберите разные сочетания.")
        .replace("{first}", tr(labels[existing]))
        .replace("{second}", tr(labels[action]))
        .replace("{keys}", chordLabel(key));
    used.set(id, action);
  }
  return "";
}
export function warning({ enabled, key, modifiers: m }: Chord) {
  if (!enabled || !key) return "";
  if (m === 1 && key === 115) return "Alt + F4 обычно закрывает окно.";
  if (m === 1 && key === 13) return "Alt + Enter обычно переключает полноэкранный режим.";
  if (!m) return "Игра не получит эту клавишу. Добавьте Ctrl или Alt.";
  if ((m === 2 || m === 4) && (key < 91 || key >= 112))
    return "Игра может использовать это сочетание для пропуска текста или сохранения.";
  return "";
}
export function suggestion(prefix: string, game: string, format: string) {
  const name = prefix
    .replace(/\{game\}/gi, () => game)
    .trim()
    .replace(/[<>:"/\\|?*]/g, "_")
    .replace(/\.\./g, "._")
    .slice(0, 80)
    .replace(/[ .]+$/, "");
  return name + (name && !/[_-]$/.test(name) ? "_" : "") + "2026-01-02_12-34-56." + format;
}
