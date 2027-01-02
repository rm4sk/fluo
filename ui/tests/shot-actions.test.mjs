import assert from "node:assert/strict";
import test from "node:test";
import { copyShot, copyShortcut, clampMenu } from "../src/shot-actions.ts";

test("Ctrl+C only intercepts an image copy when no text or other shortcut is selected", () => {
  const key = { code: "KeyC", ctrlKey: true };
  assert.equal(copyShortcut(key, false), true);
  assert.equal(copyShortcut(key, true), false);
  for (const extra of [{ code: "KeyV" }, { ctrlKey: false }, { shiftKey: true }, { altKey: true }, { repeat: true }, { metaKey: true }, {defaultPrevented: true}])
    assert.equal(copyShortcut({...key,...extra}, false),false);
});

test("requests a full size PNG for the intended game and shot within the click", async () => {
  let sent;
  const calls = [];
  class Item { constructor(data) { this.data = data; } }
  const clipboard = { async write(items) { sent = items; await items[0].data["image/png"]; } };
  const pending = copyShot(17, 26, async (...args) => { calls.push(args); return Uint8Array.of(137,80,78,71).buffer; }, clipboard, Item);
  assert.equal(sent.length, 1);
  assert.deepEqual(calls, [["screenshot_png", { game:17, shot:26 }]]);
  await pending;
  const image = await sent[0].data["image/png"];
  assert.equal(image.type,"image/png");
  assert.deepEqual(new Uint8Array(await image.arrayBuffer()), Uint8Array.of(137,80,78,71));
});

test("missing and denied clipboard access are reported without claiming success", async () => {
  const load=()=>Promise.resolve(new ArrayBuffer(4));
  await assert.rejects(copyShot(17,26,load,undefined,undefined),/Буфер обмена/);
  await assert.rejects(copyShot(17,26,load,{write:async()=>{throw new Error("denied")}},class {}),/скопировать/);
});

test("keeps the context menu inside a compact window", () => {
  assert.deepEqual(clampMenu({x:853,y:540},{width:240,height:228},860,560),{x:608,y:320});
  assert.deepEqual(clampMenu({x:-2,y:0},{width:240,height:228},860,560),{x:12,y:12});
});
