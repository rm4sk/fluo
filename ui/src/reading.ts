export type Reading = {
  mode: boolean;
  classic: boolean;
  clipboard: boolean;
  server: boolean;
  client: boolean;
  afk: number;
  port: number;
  url: string;
  ignore: boolean;
};
export type ReaderStatus = { failed: boolean; connected: boolean; clients: number };

export function initialReading(prefs: Reading, approved: boolean): Reading {
  if (approved) return { ...prefs };
  return { ...prefs, clipboard: false, server: false, client: false };
}
export function problem(p: Reading): string {
  if (!p.clipboard && !p.server && !p.client) return "Выберите источник текста.";
  if (!Number.isInteger(p.afk) || p.afk < 10 || p.afk > 600)
    return "Пауза должна быть от 10 до 600 секунд.";
  if (!Number.isInteger(p.port) || p.port < 1024 || p.port > 65535)
    return "Укажите порт от 1024 до 65535.";
  if (p.client) {
    try {
      const address = new URL(p.url.trim());
      if (
        address.protocol !== "ws:" ||
        !["localhost", "127.0.0.1", "[::1]"].includes(address.hostname) ||
        address.username ||
        address.password ||
        address.hash ||
        !address.port ||
        +address.port === 0
      )
        throw new Error();
      if (p.server && +address.port === p.port) return "Для клиента и сервера нужны разные порты.";
    } catch {
      return "Укажите локальный адрес с портом, например ws://127.0.0.1:6677.";
    }
  }
  return "";
}
export function readingStatus(p: Reading, status: ReaderStatus | null, tr = (key: string) => key): string {
  if (!status) return "";
  const parts = [];
  if (p.server)
    parts.push(
      status.failed ? tr("Не удалось открыть порт") + " " + p.port : tr("Подключений к серверу") + " · " + status.clients,
    );
  if (p.client) parts.push(tr(status.connected ? "Клиент подключён" : "Клиент ожидает подключения"));
  if (p.clipboard) parts.push(tr("Буфер обмена включён"));
  return parts.join(" · ");
}
