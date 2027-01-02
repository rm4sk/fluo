import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve, join } from "node:path";
import { bundledNotices } from "../build-notices.mjs";

test("notices include the actual runtime owners, including scoped and nested packages", () => {
  const parent = mkdtempSync(join(tmpdir(), "fluo-ui-"));
  try {
    const modules = { "shared/app.js": { renderedLength: 200 } };
    const dep = (name, version, renderedLength) => {
      const dir = join(parent, "node_modules", ".pnpm", name.replace("/", "+") + version, "node_modules", name);
      mkdirSync(dir, { recursive: true });
      modules[resolve(dir, "lib", "run.js")] = { renderedLength };
      writeFileSync(join(dir, "package.json"), JSON.stringify({ name, version, license: "MIT" }));
      return dir;
    };
    const nested = dep("indirect", "1.0", 22);
    const scoped = dep("@test/ui", "2.0", 47);
    dep("unused", "1.2", 0);
    const build = { main: { type: "chunk", modules }, duplicate: { type: "chunk", modules } };
    writeFileSync(join(nested, "LICENSE"), "indirect notice");
    writeFileSync(join(scoped, "NOTICE"), "extra notice");
    writeFileSync(join(scoped, "LICENSE.old"), "ignore");
    assert.throws(() => bundledNotices(build), /Missing license text for @test\/ui/);
    writeFileSync(join(scoped, "LICENSE-MIT"), "UI notice");
    const text = bundledNotices(build);
    assert.ok(text.includes("indirect 1.0 MIT"));
    assert.ok(text.includes("@test/ui 2.0 MIT"));
    for (const token of ["UI notice", "extra notice", "indirect notice"]) {
      assert.equal(text.split(token).length, 2);
    }
    assert.ok(!text.includes(parent) && !text.includes("ignore") && !text.includes("unused"));
    assert.equal(bundledNotices({ main: { type: "chunk", modules: Object.fromEntries(Object.entries(modules).reverse()) } }), text);
  } finally {
    assert.ok(parent.startsWith(join(tmpdir(), "fluo-ui-")));
    rmSync(parent, { recursive: true });
  }
});
