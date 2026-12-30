import { test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { offlinePlayer } from "../offline-player.mjs";

test("the checked-in player can be packaged entirely offline before compiling games",async()=>{
  const html = await readFile(new URL("../player/index.html",import.meta.url),"utf8");
  for (const source of [html, html.replace(/<a\s+id="offline"/, '<a\n id="offline"'), html.replace(/<\/a\s*>/g,"</a>"), html.replace(/<\/a\s*>/g,"</a\n  >")]) {
    const shell = offlinePlayer(source);
    assert.doesNotMatch(shell,/Public replay library/);
    assert.match(shell,/<span id="offline" hidden>/);
    assert.match(shell,/<a id="activity-return-original"\s*>Return to the original session<\/a\s*>/);
    assert.doesNotMatch(shell,/data-public-room|\bhref=|\bsrc=/);
  }
  assert.throws(()=>offlinePlayer(html+'<a href="/try/player/replays/private">extra</a>'),/External Midway/);
  assert.throws(()=>offlinePlayer(html+"<img src='extra.png'>"),/External Midway/);
});
