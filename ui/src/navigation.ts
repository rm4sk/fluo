export type Place =
  { page: "library" | "stats" | "settings" | "scan"; id?: never } | { page: "detail"; id: number };
export type Direction = "back" | "forward";
export type SessionScope = "none" | number;

export function sessionScope(place: Place): SessionScope {
  return place.page === "detail" ? place.id : "none";
}

export function sessionRequest(scope: SessionScope) {
  return typeof scope === "number" ? { game: scope } : scope;
}

type Navigation = { current: Place; back: Place[]; forward: Place[] };

export function initial(): Navigation {
  return { current: { page: "library" }, back: [], forward: [] };
}

function push(stack: Place[], place: Place): Place[] {
  return [...stack.slice(-19), place];
}

export function navigate(history: Navigation, target: Place): Navigation {
  if (target.page === history.current.page && target.id === history.current.id) return history;
  return { current: target, back: push(history.back, history.current), forward: [] };
}

export function step(
  history: Navigation,
  direction: Direction,
  exists: (id: number) => boolean = () => true,
): Navigation {
  if (!history[direction].length) return history;
  const stack = history[direction].slice();
  const reverse = direction === "back" ? "forward" : "back";
  while (stack.length) {
    const next = stack.pop()!;
    if (next.page === "detail" && !exists(next.id)) continue;
    return {
      ...history,
      current: next,
      [direction]: stack,
      [reverse]: push(history[reverse], history.current),
    };
  }
  return { ...history, [direction]: stack };
}

export function keyDirection(e: KeyboardEvent): Direction | null {
  if (e.ctrlKey || e.metaKey || e.shiftKey) return null;
  if (e.key === "BrowserBack" || (e.altKey && ["ArrowLeft", "Backspace"].includes(e.key))) return "back";
  if (e.key === "BrowserForward" || (e.altKey && e.key === "ArrowRight")) return "forward";
  return null;
}
