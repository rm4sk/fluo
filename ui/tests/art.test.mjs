import test from "node:test";
import assert from "node:assert/strict";
import { artRequest, bannerRequest, filterEditionArt, gridSearch } from "../src/art.ts";

test("Steam lookup sends only the selected search input and original slot state", () => {
  const game={id:1,title:"Private",steam_id:10,notes:"Keep local",cover:null,custom_cover:false};
  const request=artRequest(game,"cover");
  assert.deepEqual(gridSearch(request,"ticket",null),{game:1,kind:"cover",expected:{path:null,custom:false},ticket:"ticket",term:null});
  assert.equal(gridSearch(request,"ticket","  Z  ").term,"Z");
  assert.equal(gridSearch(request,"ticket","    "),null);
});

test("Edition search keeps the original native index across title, language and resolution filters", () => {
  const rows = [
    {id:"r9",title:"Autumn",languages:[],width:240,height:360},
    {id:"r1",title:"Лето",languages:["ja","en"],width:640,height:960},
    {id:"r2",title:"Лето",languages:["ru"],width:240,height:360},
  ];
  for (const q of [" JA ", "640×960", "r1"]) {
    assert.deepEqual(filterEditionArt(rows,q).map(r=>r.index),[1]);
  }
  assert.deepEqual(filterEditionArt(rows,"лето").map(r=>r.index),[1,2]);
  assert.equal(filterEditionArt(rows,"missing").length,0);
  assert.deepEqual(filterEditionArt(rows,"").map(r=>r.index),[0,1,2]);
});

test("Browsing freezes the game, banner and VNDB link until the picker closes", () => {
  const game = { id: 8, banner: "@Banners\\one.png", custom_banner: true, vndb_id: "v21", notes: "private" };
  const captured = bannerRequest(game);
  Object.assign(game, { banner: null, custom_banner: false, vndb_id: "v42" });
  assert.deepEqual(captured, {game: 8, expected: {path: "@Banners\\one.png", custom: true}, vn: "v21"});
});

test("Artwork confirmations bind the exact slot and original path without passing VNDB or game metadata", () => {
  const game = { id: 8, cover: "@Covers\\mine.png", custom_cover: true, banner: null, custom_banner: false, title: "Not sent", vndb_id: "v21" };
  const expected = artRequest(game, "cover");
  game.cover = "@Covers\\later.png";
  game.custom_cover = false;
  assert.deepEqual(expected, { game: 8, kind: "cover", expected: { path: "@Covers\\mine.png", custom: true } });
  assert.deepEqual(artRequest(game, "banner"), { game: 8, kind: "banner", expected: { path: null, custom: false } });
  game.custom_banner = true;
  assert.equal(artRequest(game, "banner").expected.custom, true);
});
