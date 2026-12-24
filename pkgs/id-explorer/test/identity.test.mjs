// Oracle: the same Ed25519 identity derives the same publisher namespace.
// Sessions come only from a proof for this origin and a live challenge.
import { test } from "node:test";
import assert from "node:assert/strict";
import { PublisherAccounts } from "../src/identity.mjs";
import { catalogDb } from "./catalog-db.mjs";

test("Ed25519 proof, session, logout and independent publishers",async t=>{
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const origin = "https://id.test";
  const post = (command,cookie="",source=origin)=>{
    const body = JSON.stringify(command);
    return accounts.handle(new Request(origin+"/try/store/auth",{
      method:"POST",body,headers:{"content-type":"application/json",origin:source,cookie,
        "content-length":String(Buffer.byteLength(body))},
    }));
  };
  const who = cookie=>accounts.actor(new Request(origin,{headers:{cookie}}));
  assert.equal((await post({op:"key"},"","https://elsewhere.test")).status,403);
  const ids = new Set();
  for(let i=0;i<2;i++){
    const keys = await crypto.subtle.generateKey("Ed25519",false,["sign","verify"]);
    const id = Buffer.from(await crypto.subtle.exportKey("raw",keys.publicKey)).toString("hex");
    ids.add(id);
    for(let j=0;j<2;j++){
      const {ticket,options} = await (await post({op:"key"})).json();
      assert.ok(options.challenge.includes(origin));
      const signature = Buffer.from(await crypto.subtle.sign("Ed25519",keys.privateKey,Buffer.from(options.challenge))).toString("hex");
      const command = {op:"finish",ticket,response:{id,signature}};
      const other = await (await post({op:"key"})).json();
      assert.equal((await post({...command,ticket:other.ticket})).status,401);
      const result = await post(command);
      assert.equal(result.status,200);
      const cookie = result.headers.get("set-cookie").split(";")[0];
      assert.equal((await who(cookie)).id,"u-"+id);
      assert.equal((await who(cookie)).admin,false);
      assert.equal((await post({op:"key",automatic:true},cookie)).status,409);
      assert.equal((await post({...command,automatic:true},cookie)).status,409);
      assert.equal((await who(cookie)).id,"u-"+id);
      assert.equal((await post(command)).status,401);
      await post({op:"logout"},cookie);
      assert.equal((await who(cookie)).guest,true);
    }
  }
  assert.equal(ids.size,2);
});

test("linked IDs require both proofs, maintain direct edges and revoke switched sessions",async t=>{
  // Oracle: model A--B--C gives A a choice of A or B, never C. A fresh
  // login starts on its own ID and unlink invalidates both active directions.
  const storage=catalogDb();
  t.after(storage.close);
  const accounts=new PublisherAccounts(storage);
  const origin="https://id.test";
  const post=async (command,cookie="")=>{
    const body=JSON.stringify(command);
    const r=await accounts.handle(new Request(origin+"/try/store/auth",{method:"POST",body,
      headers:{"content-type":"application/json","content-length":String(Buffer.byteLength(body)),cookie,origin}}));
    return {status:r.status,headers:r.headers,cookie:r.headers.get("set-cookie")?.split(";")[0],...await r.json()};
  };
  const key=async()=>{
    const pair=await crypto.subtle.generateKey("Ed25519",false,["sign","verify"]);
    const id=Buffer.from(await crypto.subtle.exportKey("raw",pair.publicKey)).toString("hex");
    return {id,owner:"u-"+id,sign:async challenge=>Buffer.from(await crypto.subtle.sign("Ed25519",
      pair.privateKey,Buffer.from(challenge))).toString("hex")};
  };
  const prove=async (k,cookie,params={})=>{
    const {ticket,options}=await post({op:"key",...params},cookie);
    return post({op:"finish",ticket,response:{id:k.id,signature:await k.sign(options.challenge)}},cookie);
  };
  const [a,b,c]=await Promise.all([key(),key(),key()]);
  const ac=(await prove(a)).cookie, bc=(await prove(b)).cookie;
  const actor=cookie=>accounts.actor(new Request(origin,{headers:{cookie}}));
  assert.equal((await post({op:"google"})).status,403);
  assert.equal((await post({op:"methods"})).google,false);
  assert.equal((await post({op:"key",step:"second",owner:a.owner},ac)).status,409);
  assert.equal((await prove(b,ac,{step:"verify",owner:a.owner})).status,409);
  const link=async (first,second,cookie)=>{
    const owner=first.owner;
    const confirm=await prove(first,cookie,{step:"verify",owner});
    const other=await prove(second,cookie,{step:"second",owner,approval:confirm.approval});
    assert.equal(other.peer,second.owner);
    const request={op:"connect",owner,peer:other.peer,approval:other.approval};
    assert.equal((await post(request,(await prove(first)).cookie)).status,409);
    assert.equal((await post(request,cookie)).status,200);
    assert.equal((await post(request,cookie)).status,409);
  };
  // Oracle: the browser knows the public ticket, the app alone knows
  // the verifier, and each approval can create only one other session.
  const start=()=>post({op:"android-start"});
  const allow=(r,cookie=ac,code=r.code)=>post({op:"android-approve",ticket:r.ticket,owner:a.owner,response:{code}},cookie);
  const finish=r=>post({op:"android-finish",response:{verifier:r.verifier}});
  const bad=await start();
  assert.equal((await allow(bad,bc)).status,409);
  assert.equal((await allow(bad,"")).status,409);
  const wrongCode=await allow(bad,ac,bad.code==="000000"?"111111":"000000");
  assert.equal(wrongCode.status,401);
  assert.equal(wrongCode.code,"pairing_code_wrong");
  const replayedCode=await allow(bad);
  assert.equal(replayedCode.status,401);
  assert.equal(replayedCode.code,"pairing_code_expired");
  const expired=await start();
  storage.sql.exec("UPDATE android_grants SET expires=0 WHERE ticket=?",expired.ticket);
  const expiredCode=await allow(expired);
  assert.equal(expiredCode.status,401);
  assert.equal(expiredCode.code,"pairing_code_expired");
  const signedOut=await start();
  const temp=(await prove(a)).cookie;
  assert.equal((await allow(signedOut,temp)).status,200);
  await post({op:"logout"},temp);
  assert.equal((await finish(signedOut)).status,409);
  const device=await start();
  assert.equal((await finish(device)).pending,true);
  assert.equal((await allow(device)).approved,true);
  assert.equal((await allow(device)).status,401);
  assert.equal((await finish({verifier:device.ticket})).status,401);
  const pair=await Promise.all([finish(device),finish(device)]);
  assert.deepEqual(pair.map(x=>x.status).sort(),[200,401]);
  const phone=pair.find(x=>x.cookie).cookie;
  assert.notEqual(phone,ac);
  assert.equal((await actor(phone)).id,a.owner);
  await post({op:"logout"},phone);
  assert.ok((await actor(phone)).guest);
  assert.equal((await actor(ac)).id,a.owner);

  // Oracle: capacity responses name the retryable rate limit and publish
  // the same bounded wait the client gate uses before another start.
  for (let i=0;i<128;i++) storage.sql.exec("INSERT INTO android_grants VALUES(?,?,?,NULL,NULL)",
    i.toString(16).padStart(64,"0"),"123456",Date.now()+180000);
  const limited=await start();
  assert.equal(limited.status,429);
  assert.equal(limited.code,"pairing_rate_limited");
  assert.equal(limited.retryAfterSeconds,180);
  assert.equal(limited.headers.get("retry-after"),"180");
  storage.sql.exec("DELETE FROM android_grants");

  // Switching from an existing login requires the opening session and
  // active ID throughout. Rejected attempts cannot consume its approval.
  assert.equal((await post({op:"android-start"},bc)).status,409);
  assert.equal((await post({op:"android-start",owner:a.owner},bc)).status,409);
  const switching=await post({op:"android-start",owner:b.owner},bc);
  const complete=cookie=>post({op:"android-finish",response:{verifier:switching.verifier}},cookie);
  assert.equal((await complete(bc)).pending,true);
  assert.equal((await allow(switching)).approved,true);
  assert.equal((await complete("")).status,401);
  assert.equal((await complete((await prove(b)).cookie)).status,401);
  assert.equal((await actor(bc)).id,b.owner);
  const changed=await complete(bc);
  assert.equal((await actor(changed.cookie)).id,a.owner);
  assert.equal((await complete(bc)).status,401);
  assert.equal((await actor(bc)).id,b.owner);
  assert.equal((await actor(ac)).id,a.owner);

  // Oracle: an Android link grants no access until the browser proves
  // its own ID again and the original device signs the link challenge.
  // Neither proof can also create a new authenticated session.
  const beginLink=(cookie=ac,owner=a.owner)=>post({op:"android-link-start",owner,peer:a.owner},cookie);
  const reviewLink=(r,code=r.code,cookie=bc,owner=b.owner)=>post({
    op:"android-link-review",ticket:r.ticket,owner,response:{code},
  },cookie);
  const approveLink=(r,approval,cookie=bc)=>post({
    op:"android-link-approve",ticket:r.ticket,owner:b.owner,approval,
  },cookie);
  const checkLink=(r,cookie=ac,owner=a.owner)=>post({
    op:"android-link-poll",owner,response:{verifier:r.verifier},
  },cookie);
  const finishLink=async(r,challenge,k=a,cookie=ac,owner=a.owner)=>post({
    op:"android-link-connect",owner,peer:b.owner,
    response:{id:a.id,verifier:r.verifier,signature:await k.sign(challenge)},
  },cookie);
  const wrong=await beginLink();
  const wrongLinkCode=await reviewLink(wrong,wrong.code==="111111"?"222222":"111111");
  assert.equal(wrongLinkCode.status,401);
  assert.equal(wrongLinkCode.code,"pairing_code_wrong");
  const replayedLinkCode=await reviewLink(wrong);
  assert.equal(replayedLinkCode.status,401);
  assert.equal(replayedLinkCode.code,"pairing_code_expired");
  const old=await beginLink();
  storage.sql.exec("UPDATE android_id_links SET expires=0 WHERE ticket=?",old.ticket);
  const expiredLinkCode=await reviewLink(old);
  assert.equal(expiredLinkCode.status,401);
  assert.equal(expiredLinkCode.code,"pairing_code_expired");
  for (let i=0;i<128;i++) storage.sql.exec(
    "INSERT INTO android_id_links(ticket,code,expires,app_hash,app_id,device) VALUES(?,?,?,?,?,?)",
    i.toString(16).padStart(64,"0"),"123456",Date.now()+180000,"capacity-test",a.owner,b.owner);
  const limitedLink=await beginLink();
  assert.equal(limitedLink.status,429);
  assert.equal(limitedLink.code,"pairing_rate_limited");
  assert.equal(limitedLink.retryAfterSeconds,180);
  storage.sql.exec("DELETE FROM android_id_links");
  const authorizeLink=async(r,cookie=bc)=>{
    assert.equal((await reviewLink(r,r.code,cookie)).device,a.owner);
    assert.equal((await reviewLink(r,r.code,cookie)).status,401);
    assert.equal((await approveLink(r,undefined,cookie)).status,409);
    const verify=await prove(b,cookie,{step:"verify",owner:b.owner});
    assert.equal((await approveLink(r,verify.approval,(await prove(b)).cookie)).status,409);
    assert.equal((await approveLink(r,verify.approval,cookie)).approved,true);
  };
  const loggedOut=await beginLink();
  const shortSession=(await prove(b)).cookie;
  await authorizeLink(loggedOut,shortSession);
  const staleChallenge=await checkLink(loggedOut);
  await post({op:"logout"},shortSession);
  assert.equal((await finishLink(loggedOut,staleChallenge.challenge)).status,409);
  const ask=await beginLink();
  assert.equal((await post({op:"android-purpose",ticket:ask.ticket,owner:b.owner},bc)).link,true);
  assert.equal((await checkLink(ask)).pending,true);
  assert.equal((await finish(ask)).status,401);
  assert.equal((await allow(ask)).status,401);
  await authorizeLink(ask);
  assert.equal((await checkLink(ask,(await prove(a)).cookie)).status,401);
  const granted=await checkLink(ask);
  assert.equal(granted.peer,b.owner);
  assert.ok(granted.challenge.startsWith("Link this ID for mutual access with "+b.owner+"\n"+origin+"\n"));
  assert.equal((await finishLink(ask,granted.challenge,c)).status,401);
  assert.equal((await finishLink(ask,staleChallenge.challenge)).status,401);
  assert.deepEqual((await post({op:"ids",owner:a.owner},ac)).peers,[]);
  const results=await Promise.all([finishLink(ask,granted.challenge),finishLink(ask,granted.challenge)]);
  assert.equal(results.filter(r=>r.status===200).length,1);
  assert.ok(results.every(r=>!r.cookie));
  assert.equal((await actor(ac)).id,a.owner);
  assert.equal((await actor(bc)).id,b.owner);
  assert.deepEqual((await post({op:"ids",owner:b.owner},bc)).peers,[a.owner]);
  assert.equal((await post({op:"unlink",owner:a.owner,peer:b.owner},ac)).status,200);
  // Also support a WebView signed into a browser account already.
  const appSession=(await prove(b)).cookie;
  const signedInApp=await beginLink(appSession,b.owner);
  const cc=(await prove(c)).cookie;
  assert.equal((await reviewLink(signedInApp,signedInApp.code,cc,c.owner)).status,409);
  await authorizeLink(signedInApp);
  const check=await checkLink(signedInApp,appSession,b.owner);
  assert.equal((await finishLink(signedInApp,check.challenge,a,appSession,b.owner)).status,200);
  assert.equal((await actor(appSession)).id,b.owner);
  assert.equal((await post({op:"unlink",owner:b.owner,peer:a.owner},bc)).status,200);

  await link(a,b,ac);
  await link(b,c,bc);
  assert.deepEqual((await post({op:"ids",owner:a.owner},ac)).peers,[b.owner]);
  const choose=(cookie,from,to)=>post({op:"switch",owner:from.owner,peer:to.owner},cookie);
  assert.equal((await choose(ac,a,b)).status,200);
  assert.equal((await choose(bc,b,a)).status,200);
  assert.equal((await actor(ac)).id,b.owner);
  assert.equal((await choose(ac,b,c)).status,409);
  assert.equal((await post({op:"key",owner:b.owner,step:"verify"},ac)).status,409);
  const fresh=(await prove(a)).cookie;
  assert.equal((await actor(fresh)).id,a.owner);
  assert.equal((await post({op:"unlink",owner:a.owner,peer:b.owner},fresh)).status,200);
  assert.ok((await actor(ac)).guest && (await actor(bc)).guest);
  assert.equal((await choose(fresh,a,b)).status,409);
  assert.deepEqual((await post({op:"ids",owner:b.owner},(await prove(b)).cookie)).peers,[c.owner]);
});
