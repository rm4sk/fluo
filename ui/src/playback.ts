import type { ReaderStatus } from "./reading";
export type Tracking = {
  minimize: boolean;
  restore: boolean;
  confirm_force_kill: boolean;
  set_playing: boolean;
  foreground: boolean;
  idle_minutes: number;
  min_seconds: number;
  grace: number;
};

export const defaults: Tracking = {
  minimize: true,
  restore: true,
  confirm_force_kill: true,
  set_playing: true,
  foreground: true,
  idle_minutes: 3,
  min_seconds: 10,
  grace: 6,
};

export type LaunchOptions = {
  folder: string;
  exe: string;
  working_dir: string;
  args: string;
  extra: string;
  wrapper: string;
  wrapper_args: string;
  admin: boolean;
  locale_method: number;
  locale: string;
  steam_id: number | null;
  via_steam: boolean;
};

export type Tools = {
  emulator: string;
  remulator: string;
  ntleas: string;
  ja_args: string;
  ru_args: string;
};

export function steamBlocked(options: Pick<LaunchOptions, "locale_method" | "wrapper" | "admin">) {
  return options.admin || options.locale_method !== 0 || options.wrapper.trim() !== "";
}

export type SteamClient = "client" | "protocol" | "unavailable";

// Match the signed AppId and UTF-16 command-line bounds of LaunchOptions::steam_request.
export function steamRoute(
  options: Pick<LaunchOptions, "steam_id" | "via_steam" | "locale_method" | "wrapper" | "admin" | "args">,
  client: SteamClient = "client",
) {
  const id = options.steam_id;
  if (!id || !Number.isInteger(id) || id < 1 || id > 0x7fffffff) return "invalid";
  if (!options.via_steam) return "direct";
  if (steamBlocked(options)) return "blocked";
  const command = `-silent -applaunch ${id} ${options.args.trim()}`;
  if (command.length > 32766 || command.includes("\0")) return "arguments";
  if (client === "protocol" && options.args.trim()) return "protocol_args";
  return client;
}

export type Tick = {
  kind: "tick";
  reader: ReaderStatus | null;
  chars: number;
  lines: number;
  seconds: number;
  mode: "playing" | "background" | "idle" | "waiting" | "finished" | "text" | "paused";
};
export type PlayEvent =
  | import("./scaling").ScaleEvent
  | Tick
  | { kind: "started"; changed: boolean; minimize: boolean; restore: boolean }
  | { kind: "window"; message: string; captured: boolean };

export const modes: Record<Tick["mode"], string> = {
  playing: "Идёт учёт времени",
  background: "Пауза · окно игры неактивно",
  idle: "Пауза · нет активности",
  waiting: "Ожидание процесса игры",
  finished: "Сессия завершена",
  text: "Ожидание текста",
  paused: "Пауза чтения",
};

export const numeric = {
  idle_minutes: {
    min: 0,
    max: 60,
    title: "Пауза при бездействии",
    unit: "мин",
    hint: "После этого интервала время с последнего ввода вычитается. 0 отключает паузу.",
  },
  min_seconds: {
    min: 0,
    max: 600,
    title: "Минимальная длительность сессии",
    unit: "с",
    hint: "Более короткие сессии без прочитанного текста не сохраняются.",
  },
  grace: {
    min: 2,
    max: 120,
    title: "Ожидание выхода",
    unit: "с",
    hint: "Во время ожидания дочернего процесса время не начисляется.",
  },
};
export type NumericField = keyof typeof numeric;

export function trackingPatch(field: NumericField, value: number) {
  if (!Number.isFinite(value)) return null;
  const range = numeric[field];
  return { [field]: Math.min(range.max, Math.max(range.min, Math.round(value))) };
}

export const startedStatus = (value: number, changed: boolean) => (changed && value === 0 ? 1 : value);

export function sessionRate(seconds: number, chars: number) {
  if (seconds < 10 || chars <= 0) return null;
  const rate = (chars * 3600) / seconds;
  const n = Math.floor(rate);
  return rate - n === 0.5 && n % 2 === 0 ? n : Math.round(rate);
}

export function playable(
  o: Pick<LaunchOptions, "exe" | "wrapper" | "args" | "wrapper_args" | "working_dir">,
) {
  return (
    /\.exe$/i.test(o.exe.trim()) &&
    (!o.wrapper.trim() || /\.exe$/i.test(o.wrapper.trim())) &&
    ![o.exe, o.wrapper, o.args, o.wrapper_args, o.working_dir].some((v) => v.includes("\0"))
  );
}

// v1.7.1 game details use all game time. Statistics use only sessions
// with reading activity. A live session is displayed separately until saved.
export function gameReading(
  game: { id: number; total_seconds: number; chars_read: number },
  sessions: readonly { state: number; game_id: number; lines_read: number }[],
) {
  if (game.chars_read <= 0) return null;
  const lines = sessions.reduce(
    (sum, s) => (s.game_id === game.id && s.state !== 0 ? sum + s.lines_read : sum),
    0,
  );
  return {
    chars: game.chars_read,
    lines,
    speed: game.total_seconds >= 30 ? sessionRate(game.total_seconds, game.chars_read) : null,
  };
}
