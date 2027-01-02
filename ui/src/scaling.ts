export type ScaleOptions = {
  Algorithm: string;
  Sharpness: number;
  ScaleMode: string;
  TargetWidth: number;
  TargetHeight: number;
  CaptureMethod: string;
  DrawCursor: boolean;
  CursorCapture: boolean;
  AdjustCursorSpeed: boolean;
  VSync: boolean;
  AutoStart: boolean;
};
export type Profile = {
  id: number;
  name: string;
  builtin: boolean;
  users: number;
  game: number | null;
  options: ScaleOptions;
};
export type Profiles = {
  enabled: boolean;
  items: Profile[];
  active: number;
  default: number;
  assigned: number | null;
};
export type ScaleEvent = {
  kind: "scaling";
  active: boolean;
  paused?: boolean;
  error?: string | null;
  info?: { algorithm: string; dstWidth: number; dstHeight: number; captureMethod: string };
};

export const algorithms = [
  { id: "fsr", name: "AMD FSR 1.0", hint: "Для текста и иллюстраций. Резкость можно настроить." },
  { id: "anime4k_s", name: "Anime4K S", hint: "Быстрая обработка рисованных сцен." },
  { id: "anime4k_m", name: "Anime4K M", hint: "Баланс чёткости линий и нагрузки на видеокарту." },
  {
    id: "anime4k_l",
    name: "Anime4K L",
    hint: "Для тонких контуров. Требует больше ресурсов видеокарты.",
  },
  { id: "lanczos", name: "Lanczos3", hint: "Чёткие края с подавлением ореолов." },
  { id: "bicubic", name: "Bicubic", hint: "Плавные переходы между пикселями." },
  { id: "bilinear", name: "Bilinear", hint: "Мягкое изображение с низкой нагрузкой на видеокарту." },
  { id: "nearest", name: "Nearest", hint: "Для пиксельной графики. Лучше выбрать целый множитель." },
];

export function problem(options: ScaleOptions) {
  const { TargetWidth: w, TargetHeight: h } = options;
  return (w === 0 && h === 0) || [w, h].every((v) => Number.isInteger(v) && v > 0 && v <= 16384)
    ? ""
    : "Укажите ширину и высоту от 1 до 16 384 или выберите весь монитор.";
}

export function saveMode(game: number | null, name?: string) {
  if (name !== undefined) return { kind: "copy", name: name.trim() };
  return game === null ? { kind: "edit" } : { kind: "individual", game };
}

export function describeProfile(p: Profile, fallback: number, tr = (key: string) => key) {
  if (p.game !== null) return p.name + " " + tr("(для игры)");
  return p.id === fallback ? p.name + " " + tr("(по умолчанию)") : p.name;
}

export function status(event: ScaleEvent | undefined, tr = (key: string) => key) {
  if (!event) return "";
  const info = event.info;
  if (!event.active || !info) return "";
  const name = algorithms.find((a) => a.id === info.algorithm)?.name ?? info.algorithm;
  const details =
    name + ", " + info.dstWidth + " × " + info.dstHeight + ", " + info.captureMethod.toUpperCase();
  return event.paused ? tr("Масштабирование на паузе.") + " " + details : details;
}
