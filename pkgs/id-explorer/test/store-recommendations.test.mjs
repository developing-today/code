import {test} from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";

const source = readFileSync(new URL("../store/store.mjs", import.meta.url), "utf8");
const helpers = source.slice(source.indexOf("// BEGIN_DISCOVERY_HELPERS"),source.indexOf("// END_DISCOVERY_HELPERS"));
const code = helpers+"\nexport {featuredListing,racing,recommendations,listingOrder};";
const {featuredListing,racing,recommendations,listingOrder} = await import("data:text/javascript;base64,"+Buffer.from(code).toString("base64"));
const game = (id,fields={})=>({id,title:id,launch:"/try/player/?app="+id,category:"game",namespace:"id",...fields});
const names = rows=>rows.map(x=>x.id);

test("Discovery oracle • new visitors receive playable picks, recent racing informs suggestions, no stale links",()=>{
  const data = [game("asteroids"),game("comet-rally"),game("windward"),game("driftline"),game("super"),
    game("skyline-roll",{hidden:true}),game("summit-circuit",{launch:null}),game("powder-gates",{playable:false}),
    game("dockyard-dash",{namespace:"foreign"}),game("orbit",{qualityTier:"featured"})];
  const picks=recommendations(data,[]);
  assert.deepEqual(names(picks.items),["super","windward","driftline","asteroids","comet-rally"]);
  assert.deepEqual(names(data.filter(racing)),["comet-rally","windward","driftline"]);
  const personalized=recommendations(data,["stale","driftline"],2);
  assert.equal(personalized.source.id,"driftline");
  assert.deepEqual(names(personalized.items),["windward","comet-rally"]);
  assert.deepEqual(names(recommendations(data.toReversed(),[],2).items),["super","windward"]);
  assert.deepEqual(recommendations([],[]).items,[]);
});

test("Featured oracle • curator selections, built-in picks and quality metadata agree across shelves and tabs",()=>{
  const data=[game("super"),game("other",{namespace:"other",featured:true}),
    game("chess"),game("new",{qualityTier:"featured"}),game("hide",{featured:true,hidden:true}),
    game("other2",{namespace:"other",qualityTier:"featured"})];
  assert.deepEqual(names(data.filter(featuredListing)),["super","other","chess","new"]);
});

test("Sort oracle • recommendation order, active players, user count, downloads and alphabetic order are distinct",()=>{
  const data=[game("windward",{active:2,users:25,downloads:3}),game("super",{active:1,users:20,downloads:5}),
    game("asteroids",{active:4,users:15,downloads:4})];
  for(const [mode,expected] of Object.entries({
    recommended:["super","windward","asteroids"],active:["asteroids","windward","super"],
    users:["windward","super","asteroids"],downloads:["super","asteroids","windward"],title:["asteroids","super","windward"],
  }))assert.deepEqual(names([...data].sort(listingOrder(mode))),expected);
});
