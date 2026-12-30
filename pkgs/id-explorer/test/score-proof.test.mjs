import assert from "node:assert/strict";
import test from "node:test";
import { RunSession, canonicalRunJson, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { createAppServices } from "../player/club/app-services.mjs";
import { previewScoreRun, publicScoreRun, readRunKeys, verifyScoreReceipt } from "../player/club/score-proof.mjs";

import { guest, recorded, signer, id, build, viewer } from "./score-fixture.mjs";

test.beforeEach(t => {
  globalThis.location={origin:"https://id.test"};
  t.after(()=>{ delete globalThis.location; });
});

test("public projection replays offline id.run/v1, removes private metadata and preserves final state",async()=>{
  const source=recorded(), original=structuredClone(source);
  const proof=await previewScoreRun(id,source,viewer,false,canonicalRunJson);
  assert.deepEqual(source,original);
  assert.ok(publicScoreRun(proof));
  assert.doesNotMatch(JSON.stringify(proof),/private"|app_result|summary|restartedFromRunId|u-111/);
  assert.equal(proof.header.offline,true);
  assert.deepEqual(await previewScoreRun(id,source,viewer,false,canonicalRunJson),proof);
  const copy=await previewScoreRun(id,source,viewer,true,canonicalRunJson);
  assert.notEqual(copy.header.runId,proof.header.runId);
  assert.equal(copy.header.consent.replicate,true);
  const replay=await verifyRunTranscript({format:"id.run/v1",...proof},{createGuest:()=>guest(),expectedBuildSha256:build});
  assert.equal(replay.ok,true,JSON.stringify(replay));
  assert.equal(replay.finalStateHash,source.summary.finalStateHash);
});

test("disclosure invariant rejects every nested extra field, arbitrary inputs, effects and practice",async()=>{
  const proof=await previewScoreRun(id,recorded(),viewer,false,canonicalRunJson);
  function checkObject(obj) {
    if (!obj || typeof obj!=="object") return;
    for (const child of Object.values(obj)) checkObject(child);
    if (!Array.isArray(obj)) {
      obj.draft="private";
      assert.equal(publicScoreRun(proof),false);
      delete obj.draft;
    }
  }
  checkObject(proof.header);
  checkObject(proof.frames);
  for (const patch of [{text:"private"},{text:"x",effect:{}},{text:"x",actorType:"ai"}]) {
    const source=recorded();
    source.frames[2].payload=patch;
    await assert.rejects(previewScoreRun(id,source,viewer,false,canonicalRunJson),/private/);
  }
  for (const field of ["truncated","nextTickAssisted","restarted","settingsChanged"]) {
    const source=recorded();
    source.summary[field]=true;
    await assert.rejects(previewScoreRun(id,source,viewer,false,canonicalRunJson),/Practice/);
  }
  await assert.rejects(previewScoreRun(id,recorded(),"different",false,canonicalRunJson),/another player/);
});

test("only signed receipts bound to this player, game and replay reach default standings",async()=>{
  const {keys,sign}=await signer();
  const proof=await previewScoreRun(id,recorded(),viewer,false,canonicalRunJson);
  const receipt=await sign(proof), valid={receipt,score:5,playerId:viewer,runId:receipt.runId,trust:"verified"};
  assert.equal(await verifyScoreReceipt(receipt,keys,canonicalRunJson),true);
  assert.equal(await verifyScoreReceipt({...receipt,mode:"live"},keys,canonicalRunJson),false);
  assert.equal(await verifyScoreReceipt(receipt,{...keys,issuer:"untrusted"},canonicalRunJson),false);
  const rows=[valid,...[{playerId:"other"},{score:99},{runId:"other-run"},{receipt:null},{trust:"self_reported"},
    {adjusted:true},{receipt:{...receipt,issuer:"untrusted"}}].map(change=>({...valid,...change}))];
  const request=async path=>Response.json(path.includes("keys")?keys:
    {format:"id.leaderboard/v1",scope:id,viewer,rows});
  const result=await createAppServices({hosted:true,id,canonicalRunJson,request}).verifiedStandings();
  assert.deepEqual(result.rows,[valid]);
  // A self-reported row is left out but makes no claim to be verified, so it
  // is not counted among the rejected claims.
  assert.equal(result.hidden,rows.length-2);
});

test("review never writes and losing the active host cancels publication",async()=>{
  let active=true;
  const posts=[];
  const svc=createAppServices({id,hosted:true,canonicalRunJson,active:()=>active,request:async(path,options)=>{
    posts.push(path);
    assert.equal(options.headers["x-id-viewer"],viewer);
    active=false;
    return Response.json({});
  }});
  const draft=await svc.review(recorded(),viewer);
  assert.deepEqual(posts,[]);
  await assert.rejects(draft.publish(),/Reopen/);
  assert.deepEqual(posts,["/try/runs/start"]);
  await assert.rejects(draft.publish(),/unavailable/);
  assert.equal(posts.length,1);
});

function freshSession() {
  const session=new RunSession({appId:id,appVersion:1,buildSha256:build,guest:guest(),
    settings:{appVersion:1},participants:[{seat:1,playerId:viewer}]});
  session.start();
  return session;
}

test("live sharing stops before sending private inputs or additional frames after cancellation",async()=>{
  for (const action of ["private","stop"]) {
    const calls=[];
    const session=freshSession();
    const svc=createAppServices({hosted:true,id,canonicalRunJson,request:async(path,options)=>{
      calls.push(JSON.parse(options.body));
      return Response.json({witnessToken:"next"});
    }});
    const done=Promise.withResolvers();
    const stop=svc.witness(session,viewer,(_text,_receipt,finished)=>{ if (finished) done.resolve(); });
    if (action==="stop") stop();
    session.input(action==="stop"?"x":"private");
    session.end();
    await done.promise;
    await new Promise(resolve=>setImmediate(resolve));
    assert.equal(calls.length,1);
    assert.equal(calls[0].liveWitness,true);
    assert.equal(calls[0].header.participants[0].playerId,"local");
    assert.notEqual(calls[0].header.runId,session.runId);
  }
});

test("a missing challenge permanently downgrades subsequent requests to replay",async()=>{
  const {keys,sign}=await signer();
  const first=Promise.withResolvers(), done=Promise.withResolvers();
  const session=freshSession(), batches=[];
  let header;
  const svc=createAppServices({hosted:true,id,canonicalRunJson,request:async(path,options)=>{
    if (path.endsWith(".json")) return Response.json(keys);
    const data=JSON.parse(options.body);
    if (path.endsWith("/start")) {
      header=data.header;
      return Response.json({witnessToken:"initial"});
    }
    if (path.endsWith("/frames")) {
      batches.push(data);
      return Response.json({});
    }
    const proof={header,frames:batches.flatMap(batch=>batch.frames)};
    return Response.json({receipt:await sign(proof)});
  }});
  svc.witness(session,viewer,(text,receipt,finished)=>{
    if (text==="Sharing for replay check only") first.resolve();
    if (finished) { first.resolve(); done.resolve(receipt); }
  });
  await first.promise;
  session.input("x");
  session.end();
  const receipt=await done.promise;
  assert.equal(receipt?.mode,"replay");
  assert.equal(batches.length,2);
  assert.equal(batches[0].witnessToken,"initial");
  assert.ok(!Object.hasOwn(batches[1],"witnessToken"));
  assert.doesNotMatch(JSON.stringify(batches),/private|app_result/);
});

test("history pins signed receipt values and accepts only release, time and mode filters",async()=>{
  const {keys,sign}=await signer();
  const receipt=await sign(await previewScoreRun(id,recorded(),viewer,false,canonicalRunJson));
  let query;
  const request=async path=>{
    if (path.endsWith(".json")) return Response.json(keys);
    query=new URL(path,"https://id.test").searchParams;
    return Response.json({format:"id.leaderboard/v1",scope:id,viewer,
      rows:[{receipt,score:5,playerId:viewer,runId:receipt.runId,trust:"verified"}]});
  };
  const svc=createAppServices({id,hosted:true,canonicalRunJson,request});
  const filters={trust:"verified",build,revision:receipt.revision,since:receipt.receivedAt,until:receipt.receivedAt};
  const valid=await svc.verifiedStandings(false,{...filters,private:"secret"});
  assert.equal(valid.rows.length,1);
  assert.deepEqual(Object.fromEntries(query),{scope:id,cohort:"all",filter:"global",...filters,
    since:String(receipt.receivedAt),until:String(receipt.receivedAt)});
  for (const changed of [{trust:"audited"},{build:"a".repeat(64)},{revision:"a".repeat(40)},
    {since:receipt.receivedAt+1},{until:receipt.receivedAt-1}]) {
    assert.equal((await svc.verifiedStandings(false,changed)).rows.length,0);
  }
  for (const scope of [{build},{revision:receipt.revision},{since:0},{until:receipt.receivedAt,trust:"all"}]) {
    assert.equal((await svc.verifiedStandings(false,scope)).rows.length,1);
    assert.equal(query.get("trust"),"verified_tier");
    assert.equal(query.has("includeOffline"),false);
  }
  const allTrust=await svc.verifiedStandings(false,{trust:"all"});
  assert.equal(allTrust.rows.length,1);
  assert.equal(query.get("trust"),"all");
  assert.equal(query.get("includeOffline"),"1");
  for (const bad of [{trust:"everyone"},{trust:"invalid"},{build:"../x"},{revision:"ff"},{since:3,until:2},{until:-1}]) {
    await assert.rejects(svc.verifiedStandings(false,bad),/Invalid/);
  }
});

test("Oracle: even a valid live receipt and matching keyset cannot cross browser origins", async()=>{
  const proof=await previewScoreRun(id,recorded(),viewer,false,canonicalRunJson);
  const origins=["https://id-launchpad.developing-today.workers.dev","https://id.test","https://id.test:9443"];
  for (const issuer of origins) {
    const {keys,sign}=await signer(issuer);
    const receipt=await sign(proof,{from:1,to:3,batches:3});
    const row={receipt,score:5,playerId:viewer,runId:receipt.runId,trust:"audited"};
    const paths=[];
    const request=async (path,options)=>{
      paths.push(path.split("?")[0]);
      assert.equal(options.mode,"same-origin");
      assert.equal(options.redirect,"error");
      return Response.json(path.includes("keys")?keys:{format:"id.leaderboard/v1",scope:id,viewer,rows:[row]});
    };
    const service=createAppServices({id,hosted:true,canonicalRunJson,request});
    for (const origin of [...origins,"http://id.test","null",undefined]) {
      globalThis.location={origin};
      assert.equal(await verifyScoreReceipt(receipt,keys,canonicalRunJson),issuer===origin);
      const {supported,rows}=await service.verifiedStandings();
      assert.equal(supported,issuer===origin);
      assert.deepEqual(rows,issuer===origin?[row]:[]);
      assert.deepEqual(paths.splice(0),["/try/league/api","/.well-known/id-run-keys.json"]);
    }
  }
});

test("Android reads the hosted registry and can still reach a server without the alias",async()=>{
  const agent="IDLaunchpadAndroid/1.0 IDGoogle/1 IDBuild/15";
  const player="/try/player/run-keys.json", canonical="/.well-known/id-run-keys.json";
  const paths=[];
  const read=async path=>{paths.push(path);return {issuer:"https://wrong.test"}};
  await readRunKeys(read,agent);
  assert.deepEqual(paths.splice(0),[player]);
  await readRunKeys(read,"Mozilla/5.0");
  assert.deepEqual(paths.splice(0),[canonical]);
  await readRunKeys(async path=>{
    await read(path);
    if(path===player)throw Error("HTTP 404");
    return {};
  },agent);
  assert.deepEqual(paths.splice(0),[player,canonical]);
  await assert.rejects(readRunKeys(async path=>{
    await read(path);
    throw new DOMException("Aborted","AbortError");
  },agent),{name:"AbortError"});
  assert.deepEqual(paths,[player]);
})
