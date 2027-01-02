import test from "node:test";
import assert from "node:assert/strict";
import { catalogWindow, catalogTarget, gridAnchor, gridScroll } from "../src/catalogWindow.ts";

test("A grid resize keeps the same game and fractional row offset through multiple column changes", () => {
  const initial = { columns: 7, pitch: 247.078125, origin: 36.5 };
  const top = initial.origin + 356.75 * initial.pitch;
  const anchor = gridAnchor(initial, top, 5000);
  assert.equal(anchor.index, 2499);
  const narrow = { columns: 5, pitch: 247.078125, origin: 26.5 };
  assert.equal(gridScroll(narrow, anchor), narrow.origin + (499 - 0.25) * narrow.pitch);
  const larger = { columns: 2, pitch: 469.84375, origin: 35 };
  assert.equal(gridScroll(larger, anchor), larger.origin + (1249 - 0.25) * larger.pitch);
  assert.equal(gridScroll(initial, anchor), top);
});

test("Resizing near the toolbar and the last partial row never jumps past either edge", () => {
  const grid = { columns: 7, pitch: 330.75, origin: 35 };
  const first = gridAnchor(grid, 0, 5000);
  assert.equal(gridScroll({ ...grid, pitch: 200 }, first), 0);
  const last = gridAnchor(grid, 35 + 714.4 * grid.pitch, 5000);
  assert.equal(last.index, 4998);
  assert.ok(gridScroll({ ...grid, columns: 4 }, last) > 400000);
});

test("Keyboard travel respects single rows and an incomplete final grid row", () => {
  const target = (key, index) => catalogTarget(key, index, 10, 4, 2);
  assert.equal(target("ArrowUp", 2), 2);
  assert.equal(target("ArrowDown", 6), 9);
  assert.equal(target("ArrowDown", 8), 8);
  assert.equal(target("ArrowRight", 9), 9);
  assert.equal(target("ArrowLeft", 0), 0);
  assert.equal(target("PageDown", 5), 9);
  assert.equal(target("PageUp", 8), 0);
  assert.equal(target("Home", 8), 0);
  assert.equal(target("End", 0), 9);
  assert.equal(target("Enter", 3), null);
  assert.equal(catalogTarget("ArrowRight", 1, 3, 1, 1), null);
  assert.equal(catalogTarget("ArrowDown", 1, 3, 1, 1), 2);
});

const grid = { columns: 5, pitch: 360.25, height: 900, offset: 0 };

test("First layout stays small before the browser measures cards", () => {
  const page = catalogWindow(5000, null);
  assert.equal(page.start, 0);
  assert.ok(page.end > 10 && page.end <= 160);
  assert.equal(page.before, 0);
});

test("Grid windows keep complete rows, visible cards and the full scroll height", () => {
  for (const columns of [1, 3, 5, 9]) {
    const pitch = columns === 1 ? 85.21875 : 360.25;
    for (const offset of [-120, 0, 211.75, 7712, 60000]) {
      const area = { ...grid, offset, pitch, columns };
      const { start, end, before, after } = catalogWindow(5003, area);
      assert.equal(start % columns, 0);
      assert.ok(end === 5003 || end % columns === 0);
      assert.ok(end - start <= 160);
      assert.equal(before, start / columns * pitch);
      assert.equal(before + Math.ceil((end - start) / columns) * pitch + after,
        Math.ceil(5003 / columns) * pitch);
      assert.ok(before <= Math.max(0, offset));
      assert.ok(end === 5003 || end / columns * pitch >= offset + 900);
      if (offset > 7000) assert.ok(before < offset - pitch);
    }
  }
});

test("End of a shortened result set includes its last partial row and never goes blank", () => {
  const { start, end, after } = catalogWindow(303, { ...grid, offset: 999999 });
  assert.equal(end, 303);
  assert.equal(after, 0);
  assert.ok(start <= 285 && start > 0);
  assert.deepEqual(catalogWindow(1, { ...grid, offset: 999999 }),
    { start: 0, end: 1, before: 0, after: 0 });
  assert.deepEqual(catalogWindow(0, null), { start: 0, end: 0, before: 0, after: 0 });
});
