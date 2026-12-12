import assert from "node:assert/strict";
import { test } from "node:test";
import { contentURL, defaultRoom, postDraft } from "../community/panel.mjs";

const page = query => new URL("https://id.test/try/player/" + query);

test("oracle: app defaults and explicit room names are stable across hosted presenters", () => {
  assert.equal(defaultRoom(page("")), "general");
  assert.equal(defaultRoom(page(""), "notes"), "notes");
  assert.equal(defaultRoom(page("?app=irc")), "chat");
  assert.equal(defaultRoom(page("?app=phpbb")), "forum");
  assert.equal(defaultRoom(page("?app=chess")), "chess");
  assert.equal(defaultRoom(page("?app=irc&room=team_3")), "team_3");
  for (const name of ["", "../chat", "a".repeat(49), "white space", "#id"]) {
    assert.equal(defaultRoom(page("?app=irc&room=" + encodeURIComponent(name))), null);
  }
});

test("oracle: public fallback is impossible for explicit addresses and offline pages", () => {
  for (const key of ["peer","iroh","dns","graph"]) {
    for (const value of ["", "remote.example", "a".repeat(64)]) {
      assert.equal(defaultRoom(page("?app=irc&"+key+"="+value)), null, key);
    }
  }
  assert.equal(defaultRoom(new URL("file:///app.html?app=phpbb")), null);
  assert.equal(defaultRoom(page("?app=irc"), "general", false), null);
});

test("oracle: identical retries deduplicate but changed text, room or parent starts a new post", () => {
  const first = postDraft("chat", "hello", "parent");
  assert.deepEqual(Object.keys(first).sort(), ["nonce", "replyTo", "room", "text"]);
  assert.equal(postDraft("chat", "hello", "parent", first), first);
  for (const args of [["chat","hello","other"],["forum","hello","parent"],["chat","hello!","parent"]]) {
    assert.notEqual(postDraft(...args, first).nonce, first.nonce);
  }
  assert.throws(() => postDraft("chat", "   "), /Write/);
  for (const char of ["x", "é", "界", "🎉"]) {
    const text = char.repeat(Math.floor(32768 / Buffer.byteLength(char)));
    assert.equal(postDraft("chat", text).text, text);
    assert.throws(() => postDraft("chat", text+char), /32 KiB/);
  }
});

test("oracle: untrusted file and graph IDs are single query values on fixed local paths", () => {
  for (const kind of ["file","pack"]) {
    const id = "content/raw-blake3-256.abcd&room=alien#data";
    const url = new URL(contentURL({object:{kind}, id}), page(""));
    assert.equal(url.origin, page("").origin);
    assert.equal(url.pathname, kind === "pack" ? "/try/graph/" : "/try/graph/api");
    assert.deepEqual([...url.searchParams], [[kind === "pack" ? "pack" : "blob", id]]);
  }
});
