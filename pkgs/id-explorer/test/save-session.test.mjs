import test from "node:test";
import assert from "node:assert/strict";
import {worker,origin,signIn} from "./launchpad-fixture.mjs";
import {reconcile} from "../community/save-model.mjs";

test("device proof has a distinct audience, cannot publish, and survives a change of active identity",async t=>{
  // Oracle: independent Ed25519 proof, real workerd sessions and isolated catalog.
  const mf=await worker(t);
  const post=(path,data,cookie="")=>mf.dispatchFetch(origin+"/try/store/"+path,{
    method:"POST",headers:{origin,cookie,"content-type":"application/json"},body:JSON.stringify(data),
  });
  const pair=await crypto.subtle.generateKey("Ed25519",false,["sign","verify"]);
  const id=Buffer.from(await crypto.subtle.exportKey("raw",pair.publicKey)).toString("hex");
  const owner="u-"+id;
  const nonce=await (await post("save-session",{op:"begin",id})).json();
  assert.equal(nonce.challenge.split("\n").slice(0,2).join("\n"),"ID Launchpad private saves\n"+origin);
  const signature=Buffer.from(await crypto.subtle.sign("Ed25519",pair.privateKey,Buffer.from(nonce.challenge))).toString("hex");
  const proof={op:"finish",id,ticket:nonce.ticket,signature};
  assert.equal((await post("auth",{op:"finish",ticket:proof.ticket,response:{id,signature}})).status,401);
  const issued=await post("save-session",proof);
  assert.equal(issued.status,200);
  assert.equal((await issued.json()).device,owner);
  assert.equal((await post("save-session",proof)).status,401);
  const cookie=issued.headers.get("set-cookie").split(";")[0];
  const list=(current,chosen)=>mf.dispatchFetch(origin+"/try/store/saves",{method:"POST",headers:{
    origin,cookie:current,"content-type":"application/octet-stream",
    "x-id-save":encodeURIComponent(JSON.stringify({owner:chosen,kind:"sprite",op:"list"})),
  }});
  assert.equal((await list(cookie,owner)).status,200);
  const catalog=await (await mf.dispatchFetch(origin+"/try/store/api",{headers:{cookie}})).json();
  assert.ok(catalog.actor.guest);
  assert.equal((await post("auth",{op:"ids",owner},cookie)).status,409);
  const other=await signIn(mf);
  assert.equal((await list(cookie+"; "+other.cookie,owner)).status,403);
  assert.equal((await list(cookie+"; "+other.cookie,other.actor)).status,200);
  assert.equal((await list(cookie,owner)).status,200);
  assert.equal((await list(cookie,other.actor)).status,403);
  const available=await mf.dispatchFetch(origin+"/try/player/progress",{method:"POST",headers:{
    origin,cookie,"content-type":"application/json"},
    body:JSON.stringify({op:"list",app:"checklist",version:"0.1.0",owner})});
  assert.equal(available.status,200);
});

test("only explicit deletes replicate, a stale cache can never overwrite a newer edit",()=>{
  // Oracle: enumerate independent local/remote edits from a common base.
  const initial={hash:"a",rev:"r1",deleted:false};
  for(const hash of ["a","b","c",null]) for(const remoteHash of ["a","b","c",null]) {
    const remote=remoteHash==="a"?initial:{hash:remoteHash,rev:"r2",deleted:remoteHash===null};
    const expected=hash===remoteHash?"agree":hash==="a"?"pull":
      remoteHash==="a"?(hash===null?"remove":"write"):"conflict";
    assert.equal(reconcile(initial,hash,remote,hash===null),expected);
    if(remoteHash) assert.equal(reconcile(initial,null,remote,false),"pull");
  }
  assert.equal(reconcile(undefined,"b",undefined,false),"write");
  assert.equal(reconcile(undefined,"b",initial,false),"conflict");
});
