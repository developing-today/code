import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { storeActor, storeResponse } from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

// The store entry point also starts the browser UI. Isolate its data-only
// section so the same predicates run here against the real catalog response.
const source = await readFile(new URL("../store/store.mjs",import.meta.url),"utf8");
const start = source.indexOf("const modeNames = ");
const end = source.indexOf("// Match the actual launch",start);
assert.ok(start >= 0 && end > start);
const code = source.slice(start,end)+"\nexport {sessions, sessionRows, modeFilters, modeNames};";
const {sessions, sessionRows, modeFilters, modeNames} =
  await import("data:text/javascript;base64,"+Buffer.from(code).toString("base64"));

test("reviewed session filters match the current bundled routes and never follow publisher claims",async t=>{
  const db = catalogDb();
  t.after(db.close);
  const owner = "owner@example.org";
  const actor = await storeActor("issuer/subject",owner,owner);
  const reply = await storeResponse(new Request("https://id.test/try/store/api"),db,actor);
  const {listings} = await reply.json();
  const byId = new Map(listings.map(x=>[x.id,x]));
  for (const id of sessions.keys()) {
    const x = byId.get(id);
    assert.ok(x,id);
    const rows = sessionRows(x);
    assert.ok(rows.length,"Review changed route or version for "+id);
    for (const row of rows) {
      assert.ok(row.scope && row.title && row.tags.length,id);
      for (const tag of row.tags) assert.ok(modeNames.has(tag),tag);
    }
    for (const change of [{namespace:actor.id},{sha256:"a".repeat(64)},{name:"other"},
      {launch:"https://publisher.test/"},{version:"next"},{hidden:true},{kind:"platform"}]) {
      const fake = {...x,...change,platforms:[...modeNames.values()],topology:"local"};
      assert.deepEqual(sessionRows(fake),[]);
      assert.ok(!modeFilters.some(([, ,match])=>match(fake)));
    }
  }
  const filter = new Map(modeFilters.map(([,key,match])=>[key,match]));
  for (const [key,match] of filter) assert.ok(listings.some(match),key);
  assert.deepEqual(listings.filter(filter.get("@mesh")).map(x=>x.id),["aurora-reach"]);
  assert.ok(filter.get("@host")(byId.get("connect-four")));
  assert.ok(filter.get("@central")(byId.get("garden")));
  assert.ok(filter.get("@effects")(byId.get("checklist")));
  for (const id of ["garden","checklist","notebook","irc","obsidian","phpbb","sprite-studio"])
    assert.equal(filter.get("@replay")(byId.get(id)),false,id);
});

test("only the recorded part of a mixed session is replayable",()=>{
  const rows = id=>sessions.get(id).rows;
  const replayable = id=>rows(id).filter(r=>r.tags.includes("replay")).map(r=>r.title);
  assert.deepEqual(replayable("aurora-reach"),["Last Rescue","Free sail · Beacon Sprint"]);
  assert.deepEqual(replayable("driftline"),["Solo","Paired tabs or Iroh"]);
  assert.deepEqual(replayable("signal-loom"),["Drift Haven relay"]);
  for (const id of ["aurora-reach","driftline"]) {
    for (const row of rows(id).filter(r=>r.tags.includes("central") || r.tags.includes("mesh"))) {
      assert.ok(!row.tags.includes("pure") && !row.tags.includes("replay"),row.title);
    }
  }
});
