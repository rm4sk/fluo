export type CatalogOffsets = { grid: number; list: number; focusId: number | null; anchor?: GridAnchor };
type Geometry = { columns: number; pitch: number; origin: number };
type GridAnchor = { index: number; fraction: number; top?: number };

// Keep the first unobscured row as a game index. Repeated resizes must not
// round the anchor to a different first column each time the grid reflows.
export function gridAnchor(layout: Geometry, top: number, count: number): GridAnchor {
  if (top <= layout.origin || top <= 0) return { index: 0, fraction: 0, top };
  const y = (top - layout.origin) / layout.pitch;
  const row = Math.min(Math.ceil(y), Math.max(0, Math.ceil(count / layout.columns) - 1));
  return { index: row * layout.columns, fraction: y - row };
}

export function gridScroll(layout: Geometry, anchor: GridAnchor) {
  if (anchor.top !== undefined) return anchor.top;
  const row = Math.floor(anchor.index / layout.columns);
  return Math.max(0, layout.origin + (row + anchor.fraction) * layout.pitch);
}

export function catalogTarget(key: string, index: number, count: number, columns: number, pageRows: number) {
  const last = count - 1;
  switch (key) {
    case "ArrowLeft": return columns > 1 ? Math.max(0, index - 1) : null;
    case "ArrowRight": return columns > 1 ? Math.min(last, index + 1) : null;
    case "ArrowUp": return index < columns ? index : index - columns;
    case "ArrowDown":
      return Math.floor(index / columns) === Math.floor(last / columns) ? index : Math.min(last, index + columns);
    case "PageUp": return Math.max(0, index - columns * pageRows);
    case "PageDown": return Math.min(last, index + columns * pageRows);
    case "Home": return 0;
    case "End": return last;
    default: return null;
  }
}

export type CatalogViewport = {
  columns: number;
  pitch: number;
  height: number;
  offset: number;
};

export function catalogWindow(count: number, viewport: CatalogViewport | null) {
  if (count <= 160) return { start: 0, end: count, before: 0, after: 0 };
  if (!viewport) return { start: 0, end: 64, before: 0, after: 0 };

  const { columns, pitch, height, offset } = viewport;
  const rows = Math.ceil(count / columns);
  // Keep the adjacent rows mounted for keyboard focus and the artwork observer.
  const visible = Math.ceil(height / pitch) + 1;
  const top = Math.max(0, Math.min(Math.floor(offset / pitch), rows - visible));
  const first = Math.max(0, top - 3);
  const last = Math.min(rows, top + visible + 3);
  return {
    start: first * columns,
    end: Math.min(last * columns, count),
    before: first * pitch,
    after: (rows - last) * pitch,
  };
}
