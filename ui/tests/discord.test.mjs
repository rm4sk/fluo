import test from "node:test";
import assert from "node:assert/strict";
import { validId, disclosure } from "../src/discord.ts";
test("Discord ID uses an empty default or validated decimal application ID", () => {
  for (const id of ["", "1586829481941925930"]) assert.ok(validId(id));
  for (const id of ["123", "123abc", "18446744073709551616", "0".repeat(18)]) assert.ok(!validId(id));
});
test("A private title also blocks cover and VNDB button", () => {
  const active = { enabled: true, title: false, cover: true, button: true, chars: false };
  assert.equal(disclosure(active), "Без названия, обложки и ссылки");
  assert.match(disclosure({ ...active, title: true }), /обложка/);
});
