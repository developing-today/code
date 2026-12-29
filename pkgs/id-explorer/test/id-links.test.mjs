import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import test from "node:test";
import {normalizeTarget} from "../community/discussion.mjs";
import {parseIdLink, formatIdLink, resolveIdLink} from "../community/id-links.mjs";

const uid = "u-" + "a".repeat(64);
const rev = "raw-blake3-256." + "f".repeat(64);
const app = {kind:"app", id:"checkers", names:["Checkers"], namespace:"games", content:"content/" + rev};
const other = {kind:"app", id:"checkers-2", names:["Checkers"]};
const user = {kind:"user", id:uid, names:["Check", "Checkers", "Café Noir"], namespace:"friends"};
const namesake = {...user, id:"u-" + "a".repeat(62) + "bb", namespace:"work"};
const records = [app, other, user, namesake];
const resolve = (uri, rows=records) => resolveIdLink(uri, rows, {prefer:"app"});

test("oracle: compact URI draft vectors across readers and unsupported profiles", () => {
  const corpus = JSON.parse(readFileSync(new URL("../../id/uri/id-uri-vectors.json", import.meta.url), "utf8"));
  assert.equal(corpus.profile, "compact-1");
  for (const {input, kind, target} of corpus.read) {
    const actual = parseIdLink(input);
    assert.equal(actual.kind, kind || "", input);
    assert.equal(actual.target, target, input);
  }
  for (const input of corpus.reject) assert.equal(resolve(input).status, "invalid", input);
  for (const input of corpus.inert) assert.equal(resolve(input).status, "unsupported", input);
  for (const {input, prefer, status, indices} of corpus.cases) {
    const result = resolveIdLink(input, corpus.candidates, {prefer});
    assert.equal(result.status, status, input);
    assert.deepEqual(result.matches.map(item => corpus.candidates.indexOf(item)), indices, input);
  }
});

test("oracle: generated typed links round-trip, preserve discussion keys and select the same candidate", () => {
  for (let n = 1; n <= 64; n++) {
    const hex = n.toString(16).padStart(64, "0");
    for (const [kind,target] of [
      ["app","checkers-" + n], ["user","u-" + hex], ["page",hex.slice(-32)],
      ["graph","edge-" + n], ["content","raw-blake3-256." + hex],
    ]) {
      const source = {kind, target, rev:kind === "content" ? target : rev, prefix:target.slice(0,4), ns:"mine"};
      const url = formatIdLink(source);
      assert.equal(url, "id:" + kind + "/" + target + "?ns=mine&prefix=" + source.prefix + "&rev=" + source.rev);
      assert.equal(normalizeTarget(url), url);
      assert.deepEqual(parseIdLink(url), source);
      const row = {kind, id:kind === "content" ? "content/" + target : target, namespace:"mine", content:source.rev};
      assert.equal(resolve(url, [row]).matches[0], row);
    }
  }
});

test("oracle: exact app preference is local and never silently chooses an ambiguous prefix or namespace", () => {
  for (const rows of [records, [...records].reverse()]) {
    assert.equal(resolveIdLink("id:checkers", rows).status, "ambiguous");
    assert.deepEqual(resolve("id:checkers", rows).matches, [app]);
    assert.deepEqual(resolve("id:app:checkers", rows).matches, [app]);
    assert.equal(resolve("id:che", rows).status, "ambiguous");
    assert.equal(resolve("id:ch", rows).status, "missing");
    assert.equal(resolve("id:u/Check", rows).status, "ambiguous");
    assert.equal(resolve("id:user/u-aaa", rows).status, "ambiguous");
    assert.deepEqual(resolve("id:user/Checkers?ns=friends", rows).matches, [user]);
    assert.deepEqual(resolve("ID:u/Cafe%CC%81%20noir?ns=work", rows).matches, [namesake]);
    assert.deepEqual(resolve("id:Check?prefix=" + namesake.id, rows).matches, [namesake]);
    assert.deepEqual(resolve("id:checkers?rev=" + rev, rows).matches, [app]);
    assert.equal(resolve("id:checkers?rev=" + rev.replaceAll("f","e"), rows).status, "missing");
  }
  assert.equal(resolve("id:checkers", [app,{...app,namespace:"other"}]).status, "ambiguous");
  assert.equal(resolve("id:app/checkers", [other]).status, "missing");
  assert.equal(resolve("id:app/checkers?ns=work").status, "missing");
});

test("oracle: typed and full targets cannot be shadowed by nicknames, case variants or longer IDs", () => {
  const text = "e".repeat(32);
  const fake = {...namesake, names:[uid, rev, text, "u-aa", "checkers"]};
  for (const key of [uid, "user/" + uid, "u/" + uid, text, "page/" + text, rev, "content/" + rev, "app/checkers"])
    assert.equal(resolve("id:" + key, [fake]).status, "missing");
  assert.equal(resolve("id:graph/test", [{kind:"graph",id:"test-2"}]).status, "missing");
  assert.deepEqual(resolve("id:" + uid, [fake,user]).matches, [user]);
  assert.equal(resolve("id:user/" + uid.toUpperCase()).status, "invalid");
});

test("oracle: private, malformed, unsupported and future inputs never touch the candidate list", () => {
  const denied = {get filter() { assert.fail("an invalid link attempted to resolve"); }};
  for (const uri of [null, {}, "https://example.org/", "id:", "id:..", "id:u/%2E", "id:app/%2F",
    "id:user/%252F", "id:%00", "id:user/%ED%A0%80", "id:u/%E2%80%AE", "id:checkers ",
    "id:app/checkers?token=hidden", "id:app/checkers?%63ap=hidden", "id:checkers?ns=a&ns=b",
    "id:checkers?prefix=c", "id:checkers?rev=f00d", "id:checkers?ns=", "id:checkers?ns=x&",
    "id:u/" + "a".repeat(129), "id:u/u-" + "0".repeat(64), "id:" + "a".repeat(1022)]) {
    const result = resolve(uri, denied);
    assert.equal(result.status, "invalid", String(uri));
    assert.ok(!JSON.stringify(result).includes("hidden"));
  }
  for (const suffix of ["@games", "#abc", "?ns=site&view=forum", "?rel=quote", "?app=checkers",
    "?next=hidden", "?v=2", "/v1/array/b.item"]) {
    assert.equal(resolve("id:checkers" + suffix, denied).status, "unsupported");
  }
  assert.equal(resolve("id://local/people/v1/array/b.name", denied).status, "unsupported");
  assert.equal(resolve("id:planet/ice", denied).status, "unsupported");
});

test("oracle: reader shortcuts and future modifiers cannot leak into generated references", () => {
  for (const link of [
    {kind:"user",target:"Checkers"}, {kind:"u",target:uid}, {kind:"app",target:"../../secret"},
    {kind:"user",target:uid,app:"checkers"}, {kind:"app",target:"checkers",token:"hidden"},
    {kind:"page",target:"abc"}, {kind:"content",target:rev.slice(0,-1)}, {kind:"user",target:uid,ns:""},
  ]) assert.throws(() => formatIdLink(link), SyntaxError);
});

test("oracle: only registered user profile views can bind a local app, and identity stays independent", () => {
  const profileApps=new Set(["checkers"]);
  const lookup=input=>resolveIdLink(input,records,{prefer:"app",profileApps});
  const reference={kind:"user",target:uid,app:"checkers",view:"profile"};
  const uri=formatIdLink(reference);
  assert.equal(uri,"id:user/"+uid+"?app=checkers&view=profile");
  assert.deepEqual(parseIdLink(uri),reference);
  assert.deepEqual(lookup(uri).matches,[user]);
  assert.equal(resolve(uri).status,"unsupported");
  assert.equal(lookup("id:u/Checkers?app=checkers&view=profile").status,"ambiguous");
  assert.deepEqual(lookup("id:u/Checkers?ns=work&app=checkers&view=profile").matches,[namesake]);
  assert.equal(lookup("id:app/checkers?app=checkers&view=profile").status,"unsupported");
  assert.equal(lookup("id:user/"+uid+"?app=chess&view=profile").status,"unsupported");
  for (const patch of [{app:"a".repeat(49)},{view:"replay"},{rel:"quote"},{rev}]) {
    assert.throws(()=>formatIdLink({...reference,...patch}),SyntaxError);
    const params=new URLSearchParams({app:"checkers",view:"profile",...patch});
    assert.equal(lookup("id:user/"+uid+"?"+params).status,"unsupported");
  }
});
