import assert from "node:assert/strict";
import { test } from "node:test";
import { startingDeal, conversationURL, contentURL, defaultRoom, postDraft, primaryRoom, readMessage } from "../community/panel.mjs";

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

test("oracle: social examples open shared rooms first, including custom rooms, unless a destination is set", () => {
  for (const app of ["irc","phpbb"]) {
    assert.ok(primaryRoom(page("?app="+app+"&room=reading")));
    for (const key of ["iroh_id","dns","peer","server","offline","graph","tenant"])
      assert.equal(primaryRoom(page("?app="+app+"&"+key+"=x")),false);
  }
  assert.equal(primaryRoom(page("?app=chess")),false);
});

test("oracle: external text is read on demand, same origin and byte exact", async () => {
  const text="🌿".repeat(1500);
  const item={id:"file",object:{kind:"file",format:"text",size:6000}};
  const result=await readMessage(item,async (url,options)=>{
    assert.equal(url,"/try/graph/api?blob=file");
    assert.equal(options.credentials,"omit");
    assert.equal(options.redirect,"error");
    return new Response(text);
  });
  assert.equal(result,text);
  await assert.rejects(readMessage(item,async()=>new Response("short")),/Incomplete/);
  await assert.rejects(readMessage(item,async()=>new Response(null,{status:404})),/unavailable/);
});

test("topic titles round-trip as text and cannot leak into replies or other rooms", async () => {
  const { postText } = await import("../community/panel.mjs");
  assert.equal(postText("forum"," Travel ","Day one"), "Travel\n\nDay one");
  assert.equal(postText("forum","Travel","  "), "  ");
  assert.equal(postText("forum","Travel","Yes","parent"), "Yes");
  assert.equal(postText("chat","Travel","Hello"), "Hello");
});

test("oracle: post links contain only a known app, room and canonical post ID", () => {
  const id="content/raw-blake3-256."+"a".repeat(64);
  for (const [room,app] of [["forum","forums"],["chat","irc"],["reading","irc"]]) {
    const url=new URL(conversationURL(room,id),page("?tenant=elsewhere"));
    assert.equal(url.pathname,"/try/player/");
    assert.deepEqual([...url.searchParams],[["app",app],["room",room],["thread",id]]);
    assert.equal(defaultRoom(url),room);
  }
  assert.throws(()=>conversationURL("a&b",id));
  assert.throws(()=>conversationURL("forum",id+"?x"));
});

test("oracle: deals round-trip only the local game ID and seed on a line of their own", async () => {
  const origin = "https://id.test";
  const games = () => import("../../id/examples/roc-web-wasm/web/midway.mjs");
  const read = text => startingDeal(text, origin, games);
  const deal = origin + "/try/player/?app=shutter-nine&seed=77";
  assert.deepEqual(await read("Try my roll\r\n"+deal+"\r\nGood luck"), {
    id:"shutter-nine", name:"Shutter Nine", href:deal,
  });
  for (const invalid of [
    "prefix " + deal, deal + " ", deal + "#note", deal + "&seed=8", deal + "&peer=x",
    deal.replace(origin,"https://elsewhere.test"), deal.replace(origin,"https://id.test@elsewhere.test"),
    deal.replace("77","-1"), deal.replace("77",""), deal.replace("77","1".repeat(17)),
    deal.replace("shutter-nine","unknown"), deal.replace("shutter-nine","loomdeep"),
    deal.replace("shutter-nine","morris-mill"), deal.replace("shutter-nine","%73hutter-nine"),
  ]) assert.equal(await read(invalid),null,invalid);
  for (const [id,game] of (await games()).midway) {
    const link = await read(deal.replace("shutter-nine",id));
    assert.equal(link?.name,["cards","casino","dice"].includes(game.family) ? game.name : undefined);
  }
});
