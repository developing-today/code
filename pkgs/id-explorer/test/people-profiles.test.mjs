import assert from "node:assert/strict";
import test from "node:test";
import { cursorHues, avatarBits, colorCSS, defaultAlias, pickedColor, shortID, trueColor, validAvatar, validName } from "../player/club/identity.mjs";
import {encodePortrait, portraitFor} from "../community/portraits.mjs";
import { accountBadge, peopleResponse } from "../src/people.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { origin, signIn, worker } from "./launchpad-fixture.mjs";

const a="u-"+"a".repeat(64),b="u-"+"b".repeat(64);
test("oracle: stable names, marks and color numbers survive hue collisions",()=>{
  const codes=Array.from({length:64},(_,i)=>(i+1)*10000+82);
  assert.equal(defaultAlias(82),"Otter 82");
  assert.equal(new Set(codes.map(defaultAlias)).size,64);
  for(const code of codes)assert.ok(validName(defaultAlias(code)));
  const sameHue="u-"+"f".repeat(58)+a.slice(-6);
  assert.equal(trueColor(a),trueColor(sameHue));
  assert.notEqual(avatarBits(a),avatarBits(sameHue));
  assert.equal(shortID(a),"u-aaaaaaaa…aaaaaaaa");
  for(const palette of ["standard","bold","soft"]){
    for(let i=0;i<360;i++){
      const css=colorCSS(pickedColor(a,i,false),palette);
      assert.match(css,new RegExp("^hsl\\("+i+" [0-9]{2}% [0-9]{2}%\\)$"));
      assert.equal(pickedColor(a,i,true),trueColor(a)%360);
    }
  }
});

test("oracle: over 1,600 different generated stems fit the profile field and preserve short codes",()=>{
  const stems=new Set();
  for(let n=82;n<=0xffffff;n+=10000){
    const alias=defaultAlias(n);
    assert.ok(validName(alias));
    assert.ok(alias.endsWith(" 82"));
    stems.add(alias.slice(0,-3));
    assert.ok(validName(defaultAlias(Math.min(n+9917,0xffffff))));
  }
  assert.ok(stems.size>=1600);
  assert.equal(defaultAlias(82),"Otter 82");
});

test("oracle: the first twelve coauthors have separate cursor hues even when their ID colors collide",()=>{
  const rows=Array.from({length:12},(_,n)=>({id:"u-"+(n+1).toString(16).padStart(58,"0")+"000052",hue:82}));
  const colors=cursorHues(rows);
  assert.equal(new Set(colors.values()).size,12);
  assert.deepEqual(colors,cursorHues([...rows].reverse()));
  assert.deepEqual([...cursorHues(rows,true).values()],Array(12).fill(82));
  assert.deepEqual(cursorHues([...rows,rows[0]]),colors);
});

function post(db,resolve,data){
  const body=JSON.stringify(data);
  return peopleResponse(new Request(origin+"/try/community/profiles",{method:"POST",body,
    headers:{origin,"content-type":"application/json","content-length":String(Buffer.byteLength(body))}}),
    db,{actor:resolve},()=>true);
}
test("oracle: only generated portraits, fixed pixels or listed symbols become public pictures, old profile clients preserve them",async t=>{
  const db=catalogDb();t.after(db.close);
  const pixels=Buffer.alloc(3072,220).toString("base64");
  const profile=(fields={})=>({op:"profile",owner:a,alias:"Moss",hue:30,...fields});
  const save=fields=>post(db,async()=>({id:a}),profile(fields));
  const read=async()=>{
    const response=await post(db,async()=>({guest:true}),{op:"lookup",ids:[a]});
    return (await response.json()).people[0];
  };
  for (const avatar of ["p1",encodePortrait(portraitFor(a,27))]) {
    assert.equal((await save({avatar})).status,200);
    assert.equal((await save({alias:"Willow"})).status,200);
    assert.equal((await read()).avatar,avatar);
  }
  for (const avatar of ["p1:","p2:","p2:<svg/>","p7:unknown"])
    assert.equal((await save({avatar})).status,400);
  assert.ok(validAvatar(pixels));
  assert.equal((await save({about:"Hello",avatar:pixels})).status,200);
  assert.equal((await save({alias:"Marsh"})).status,200);
  for(const avatar of [null,[],{},123,"https://example.org/a.jpg","data:image/svg+xml,<svg/>",
      pixels.slice(1),pixels+"A","x".repeat(4095)+"="]){
    assert.equal((await save({avatar})).status,400);
  }
  for(const about of [null,"z".repeat(181),"hi\u202eAlice","hello\u0000world"])
    assert.equal((await save({about})).status,400);
  assert.equal((await post(db,async()=>({id:b}),profile({avatar:"🌊"}))).status,409);
  assert.deepEqual(await read(),{id:a,alias:"Marsh",hue:30,about:"Hello",avatar:pixels});
  assert.equal((await save({avatar:"🌊"})).status,200);
  assert.deepEqual(await read(),{id:a,alias:"Moss",hue:30,about:"Hello",avatar:"🌊"});
  assert.equal((await save({avatar:"",about:"",alias:"",hue:null})).status,200);
  assert.deepEqual(await read(),{id:a,alias:"",hue:null});
});

test("oracle: changing sessions during the public read cannot release member activity",async t=>{
  const db=catalogDb();t.after(db.close);
  let calls=0;
  const response=await post(db,async()=>({id:++calls===1?a:b}),{op:"activity",subject:b,owner:a});
  assert.equal(response.status,409);
  assert.deepEqual(Object.keys(await response.json()),["error"]);
});

test("oracle: viewer can read group snippets only while an active member",async t=>{
  const mf=await worker(t),owner=await signIn(mf),member=await signIn(mf),stranger=await signIn(mf);
  async function send(account,endpoint,command,status=200){
    const response=await mf.dispatchFetch(origin+"/try/community/"+endpoint,{
      method:"POST",headers:{origin,"content-type":"application/json",cookie:account?.cookie||""},
      body:JSON.stringify(command)});
    const body=await response.json();
    assert.equal(response.status,status,JSON.stringify(body));
    assert.match(response.headers.get("cache-control"),/no-store/);
    return body;
  }
  const profile=async(cookie,accept="application/vnd.launchpad.badge+json")=>{
    const response=await mf.dispatchFetch(origin+"/try/player/profile",{headers:{accept,cookie}});
    assert.match(response.headers.get("cache-control"),/no-store/);
    return response.json();
  };
  await send(owner,"profiles",{op:"profile",owner:owner.actor,alias:"Alice",hue:null,
    avatar:"🦉",about:"",nicknames:["Night Owl"],defaultNickname:"Night Owl"});
  assert.deepEqual(await profile(owner.cookie),{id:owner.actor,name:"Night Owl",symbol:"🦉"});
  assert.deepEqual(await profile(owner.cookie,"application/json"),{id:owner.actor});
  assert.deepEqual(await profile(""),{id:null});
  assert.match((await profile(member.cookie)).svg,/^<svg /);
  const manage=data=>send(owner,"circles",{viewer:owner.actor,...data});
  const read=account=>send(account,"profiles",{op:"activity",subject:owner.actor,owner:account?.actor??null});
  const {id:circle}=await manage({op:"create",name:"Orchard"});
  await manage({op:"post",circle,text:"Private leaves",nonce:crypto.randomUUID()});
  const joined=await mf.dispatchFetch(origin+"/try/community/circles",{headers:{cookie:member.cookie}});
  assert.equal(joined.status,200);
  await joined.json();
  await manage({op:"add",circle,member:member.actor});
  const page=await read(member);
  assert.equal(page.viewer,member.actor);
  assert.equal(page.publicUnavailable,false);
  assert.equal(page.items.length,1);
  assert.equal(page.items[0].kind,"group");
  assert.equal(page.items[0].text,"Private leaves");
  for(const user of [stranger,null])assert.deepEqual((await read(user)).items,[]);
  await send(stranger,"profiles",{op:"activity",subject:owner.actor,owner:member.actor},409);
  async function create(scope,title,options={}){
    const response=await mf.dispatchFetch(origin+"/try/pages/api",{
      method:"POST",headers:{origin,"content-type":"application/json",cookie:owner.cookie},
      body:JSON.stringify({op:"create",actor:owner.actor,scope,title,write:"owner",...options})});
    assert.equal(response.status,200);
    return (await response.json()).page.id;
  }
  const guestPage=await create("public","Published");
  const groupPage=await create("group","For Orchard",{group:circle});
  const sharedPage=await create("personal","Shared draft",{readers:[member.actor]});
  const hiddenPage=await create("personal","Private draft");
  const pages=async user=>(await read(user)).items.filter(i=>i.kind==="page").map(i=>i.id);
  assert.deepEqual(await pages(owner),[hiddenPage,sharedPage,groupPage,guestPage]);
  assert.deepEqual(await pages(member),[sharedPage,groupPage,guestPage]);
  for(const user of [null,stranger])assert.deepEqual(await pages(user),[guestPage]);
  await manage({op:"remove",circle,member:member.actor});
  assert.deepEqual((await read(member)).items.map(i=>i.id),[sharedPage,guestPage]);
});

test("oracle: multiple nicknames/up-names and per-app showTrueNameByApp validate, persist, and resolve cleanly",async t=>{
  const { MAX_NICKNAMES, normalizeNicknames, normalizeShowTrueNameByApp, resolveDisplayIdentity } = await import("../src/people.mjs");
  assert.deepEqual(normalizeNicknames(["  Moss  ", "Moss", "Fern"]).value, ["Moss", "Fern"]);
  assert.equal(normalizeNicknames([]).ok, true);
  assert.equal(normalizeNicknames("Moss").ok, false);
  assert.equal(normalizeNicknames([""]).ok, false);
  assert.equal(normalizeNicknames(["a".repeat(21)]).ok, false);
  assert.equal(normalizeNicknames(Array.from({length: MAX_NICKNAMES + 1}, (_, i) => "N" + i)).ok, false);

  assert.deepEqual(normalizeShowTrueNameByApp({ forums: true, chat: false }).value, { forums: true, chat: false });
  assert.equal(normalizeShowTrueNameByApp(JSON.parse('{"__proto__":true}')).ok, false);
  assert.equal(normalizeShowTrueNameByApp({ forums: "yes" }).ok, false);
  assert.equal(normalizeShowTrueNameByApp([]).ok, false);

  const profile = {
    id: a,
    alias: "RealAlice",
    trueName: "RealAlice",
    nicknames: ["StreamAlice", "BuildAlice"],
    defaultNickname: "StreamAlice",
    showTrueNameByApp: { forums: true, chat: false },
  };
  assert.deepEqual(resolveDisplayIdentity(profile, { appId: "forums" }),
    { name: "RealAlice", id: a, masked: false, source: "true-name", showTrueName: true });
  assert.deepEqual(resolveDisplayIdentity(profile, { appId: "chat" }),
    { name: "StreamAlice", id: a, masked: false, source: "nickname", showTrueName: false });
  assert.deepEqual(resolveDisplayIdentity(profile),
    { name: "StreamAlice", id: a, masked: false, source: "nickname", showTrueName: false });
  assert.deepEqual(resolveDisplayIdentity({ ...profile, pet: "TrustedPal" }, { appId: "forums" }),
    { name: "TrustedPal", id: a, masked: false, source: "pet", showTrueName: false });
  assert.deepEqual(resolveDisplayIdentity({ ...profile, pet: "TrustedPal" }, { appId: "forums", streamerMode: true }),
    { name: "TrustedPal", id: "", masked: true, source: "streamer", showTrueName: false });

  const db = catalogDb(); t.after(db.close);
  const save = fields => post(db, async () => ({ id: a }), { op: "profile", owner: a, alias: "RealAlice", hue: 12, ...fields });
  assert.equal((await save({ nicknames: ["StreamAlice", "BuildAlice"], defaultNickname: "Unknown" })).status, 400);
  assert.equal((await save({ nicknames: ["StreamAlice", "BuildAlice"], defaultNickname: "StreamAlice", showTrueNameByApp: { forums: true } })).status, 200);
  const badge=accountBadge(db,a);
  assert.equal(badge.name,"StreamAlice");
  assert.match(badge.svg,/^<svg /);
  assert.ok(!JSON.stringify(badge).includes("RealAlice"));
  const read = async () => (await (await post(db, async () => ({ id: a }), { op: "lookup", ids: [a] })).json()).people[0];
  assert.deepEqual(await read(), {
    id: a, alias: "RealAlice", hue: 12,
    nicknames: ["StreamAlice", "BuildAlice"],
    defaultNickname: "StreamAlice",
    showTrueNameByApp: { forums: true },
  });
  // Removing the active default nickname promotes the first remaining nickname.
  assert.equal((await save({ nicknames: ["BuildAlice"] })).status, 200);
  assert.equal((await read()).defaultNickname, "BuildAlice");
  // Clearing all identity extras restores the compact legacy payload shape.
  assert.equal((await save({ nicknames: [], defaultNickname: "", showTrueNameByApp: {} })).status, 200);
  assert.deepEqual(await read(), { id: a, alias: "RealAlice", hue: 12 });
});

test("oracle: Streamer Mode localStorage helpers and Super obscured instance name reveal toggle mask sensitive values", async () => {
  const prevStorage = globalThis.localStorage;
  const store = new Map();
  globalThis.localStorage = {
    getItem: k => store.has(k) ? store.get(k) : null,
    setItem: (k, v) => store.set(k, String(v)),
    removeItem: k => store.delete(k),
  };
  try {
    const { isStreamerMode, setStreamerMode, maskId, maskName, STREAMER_MODE_KEY } = await import("../store/account.mjs");
    const { createRevealState, formatInstanceName, formatRoomIdentity, generateObscuredInstanceName, OBSCURED_INSTANCE_PLACEHOLDER } = await import("../super/places.mjs");
    assert.equal(STREAMER_MODE_KEY, "id.streamerMode");
    assert.equal(isStreamerMode(), false);
    const {accountSuffix}=await import("../player/club/identity.mjs");
    assert.equal(accountSuffix(a),"");
    store.set("id.showAccountIds","1");
    assert.equal(accountSuffix(a)," · #aaaaaaaa");
    assert.equal(setStreamerMode(true), true);
    assert.equal(accountSuffix(a),"");
    const {resolveDisplayIdentity}=await import("../community/people.mjs");
    const hidden=resolveDisplayIdentity({id:a,alias:"RealAlice",defaultNickname:"StreamAlice",showTrueNameByApp:{forums:true}},{appId:"forums"});
    assert.equal(hidden.name,"StreamAlice");
    assert.equal(hidden.id,"");
    assert.equal(isStreamerMode(), true);
    assert.equal(maskId("u-1234567890abcdef5bc5"), "");
    assert.equal(maskName("Alice", "u-1234567890abcdef5bc5"), "Player");
    assert.deepEqual(formatRoomIdentity("u-1234567890abcdef5bc5", "Alice", true),
      { id: "", name: "Alice", masked: true });
    assert.deepEqual(formatRoomIdentity("u-1234567890abcdef5bc5", "Alice", false),
      { id: "u-1234567890abcdef5bc5", name: "Alice", masked: false });

    const generated = generateObscuredInstanceName(new Uint8Array([0xab, 0xcd, 0xef, 0x01]));
    assert.equal(generated, "room-abcdef01");
    assert.equal(formatInstanceName(generated, false), OBSCURED_INSTANCE_PLACEHOLDER);
    assert.equal(formatInstanceName(generated, true), generated);
    const reveal = createRevealState(false);
    assert.equal(reveal.isRevealed(), false);
    assert.equal(reveal.display(generated), OBSCURED_INSTANCE_PLACEHOLDER);
    assert.equal(reveal.toggle(), true);
    assert.equal(reveal.display(generated), generated);
    assert.equal(reveal.toggle(), false);
    assert.equal(reveal.display(generated), OBSCURED_INSTANCE_PLACEHOLDER);

    assert.equal(setStreamerMode(false), false);
    assert.equal(isStreamerMode(), false);
  } finally {
    if (prevStorage === undefined) delete globalThis.localStorage;
    else globalThis.localStorage = prevStorage;
  }
});
