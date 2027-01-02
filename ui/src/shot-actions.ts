export function copyShortcut(event: KeyboardEvent, selected: boolean): boolean {
  return event.code === "KeyC" && event.ctrlKey && !selected && !event.altKey && !event.shiftKey &&
    !event.metaKey && !event.repeat && !event.defaultPrevented;
}

export async function copyShot(
  game: number,
  shot: number,
  load: (command: string, args: { game: number; shot: number }) => Promise<ArrayBuffer>,
  clipboard: Pick<Clipboard, "write"> | undefined,
  Item: typeof ClipboardItem | undefined,
  tr = (key: string) => key,
): Promise<void> {
  if (!clipboard?.write || !Item) throw new Error(tr("Буфер обмена недоступен."));
  // Start the write within the user's click. PNG encoding may outlive user activation.
  const png = load("screenshot_png", { game, shot }).then((bytes) =>
    new Blob([bytes], { type: "image/png" })
  );
  try {
    await clipboard.write([new Item({ "image/png": png })]);
  } catch {
    // The browser may refuse the write before consuming the image promise.
    void png.catch(() => {});
    throw new Error(tr("Не удалось скопировать снимок. Проверьте файл и доступ к буферу обмена."));
  }
}

export function clampMenu(
  point: { x: number; y: number },
  menu: { width: number; height: number },
  width: number,
  height: number,
) {
  return {
    x: Math.max(12, Math.min(point.x, width - menu.width - 12)),
    y: Math.max(12, Math.min(point.y, height - menu.height - 12)),
  };
}
