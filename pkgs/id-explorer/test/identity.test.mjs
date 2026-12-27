// Oracle: the same Ed25519 identity derives the same publisher namespace.
// Sessions come only from a proof for this origin and a live challenge.
import { test } from "node:test";
import assert from "node:assert/strict";
import { PublisherAccounts } from "../src/identity.mjs";
import { catalogDb } from "./catalog-db.mjs";

test("pre-registry switched sessions enroll both proven IDs and never revive an expired session", async t => {
  // Oracle: exactly the live root and its active linked peer gain private
  // primaries. The session choice and both receipts survive a restart.
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage), origin = "https://id.test";
  const cookie = token => new Request(origin, { headers: { cookie: "__Host-launchpad=" + token.repeat(64) } });
  const root = "u-" + "1".repeat(64), peer = "u-" + "2".repeat(64);
  const session = await accounts.session(cookie("a"));
  storage.sql.exec("INSERT INTO web_sessions VALUES(?,?,?)", session, root, Date.now() + 60_000);
  storage.sql.exec("INSERT INTO web_sessions VALUES(?,?,0)", await accounts.session(cookie("b")), "u-" + "3".repeat(64));
  assert.ok(accounts.links.join(root, peer));
  assert.ok(accounts.links.choose(session, root, peer));
  const rows = () => storage.sql.exec("SELECT actor,id,claim_id FROM primary_namespaces ORDER BY actor").toArray();
  assert.equal((await accounts.actor(cookie("b"))).guest, true);
  assert.equal(rows().length, 0);
  assert.equal((await accounts.actor(cookie("a"))).id, peer);
  const saved = rows();
  assert.deepEqual(saved.map(r => r.actor), [root, peer]);
  assert.notEqual(saved[0].id, saved[1].id);
  const current = await new PublisherAccounts(storage).sessionInfo(cookie("a"));
  assert.deepEqual([current.root, current.id], [root, peer]);
  assert.deepEqual(rows(), saved);
});

test("an Android account switch rechecks the starting session after namespace enrollment", async t => {
  // Oracle: revocation during the await leaves only the approving browser's session.
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage), origin = "https://id.test";
  const caller = "u-" + "1".repeat(64), browser = "u-" + "2".repeat(64);
  const cookie = key => "__Host-launchpad=" + key.repeat(64);
  const seed = async (key, id) => {
    const session = await accounts.session(new Request(origin, { headers: { cookie: cookie(key) } }));
    storage.sql.exec("INSERT INTO web_sessions VALUES(?,?,?)", session, id, Date.now() + 60_000);
  };
  await seed("a", caller);
  await seed("b", browser);
  const auth = (key, body) => accounts.handle(new Request(origin + "/try/store/auth", {
    method: "POST", body: JSON.stringify(body), headers: { cookie: cookie(key), origin, "content-type": "application/json" },
  }));
  const { ticket, code, verifier } = await (await auth("a", { op: "android-start", owner: caller })).json();
  assert.equal((await auth("b", { op: "android-approve", ticket, owner: browser, response: { code } })).status, 200);
  const primary = accounts.namespaces.primary.bind(accounts.namespaces);
  accounts.namespaces.primary = async actor => {
    const result = await primary(actor);
    storage.sql.exec("DELETE FROM web_sessions WHERE publisher=?", caller);
    return result;
  };
  const result = await auth("a", { op: "android-finish", response: { verifier } });
  assert.equal(result.status, 409);
  assert.equal(result.headers.get("set-cookie"), null);
  assert.deepEqual(storage.sql.exec("SELECT publisher FROM web_sessions").toArray(), [{ publisher: browser }]);
});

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
      const primaries = () => storage.sql.exec("SELECT actor,id FROM primary_namespaces WHERE actor=?", "u-" + id).toArray();
      assert.equal(primaries().length, j === 0 ? 0 : 1);
      const result = await post(command);
      assert.equal(result.status,200);
      const cookie = result.headers.get("set-cookie").split(";")[0];
      assert.equal((await who(cookie)).id,"u-"+id);
      assert.equal(primaries().length, 1);
      assert.equal(primaries()[0].id, (await accounts.namespaces.primary("u-" + id)).genesis.id);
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

test("enriched op=ids, link-meta, link-supersede, and readOnly switched view", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const origin = "https://id.test";
  const post = async (command, cookie = "", extraHeaders = {}) => {
    const body = JSON.stringify(command);
    const r = await accounts.handle(new Request(origin + "/try/store/auth", {
      method: "POST",
      body,
      headers: {
        "content-type": "application/json",
        "content-length": String(Buffer.byteLength(body)),
        cookie,
        origin,
        ...extraHeaders,
      },
    }));
    return { status: r.status, headers: r.headers, cookie: r.headers.get("set-cookie")?.split(";")[0], ...await r.json() };
  };
  const key = async () => {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const id = Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex");
    return {
      id,
      owner: "u-" + id,
      sign: async ch => Buffer.from(await crypto.subtle.sign("Ed25519", pair.privateKey, Buffer.from(ch))).toString("hex"),
    };
  };
  const prove = async (k, cookie, params = {}) => {
    const { ticket, options } = await post({ op: "key", ...params }, cookie);
    return post({ op: "finish", ticket, response: { id: k.id, signature: await k.sign(options.challenge) } }, cookie);
  };
  const [a, b] = await Promise.all([key(), key()]);
  const ac = (await prove(a)).cookie;
  const v = await prove(a, ac, { step: "verify", owner: a.owner });
  const s = await prove(b, ac, { step: "second", owner: a.owner, approval: v.approval });
  assert.equal((await post({ op: "connect", owner: a.owner, peer: s.peer, approval: s.approval }, ac)).status, 200);

  // Direct view: readOnly false.
  const direct = await post({ op: "ids", owner: a.owner }, ac);
  assert.equal(direct.ok, true);
  assert.equal(direct.active, a.owner);
  assert.equal(direct.readOnly, false);
  assert.deepEqual(direct.peers, [b.owner]);
  assert.deepEqual(direct.ids, [a.owner, b.owner]);
  assert.equal(direct.links.length, 1);

  // Set meta & supersedes via original().
  assert.equal((await post({ op: "link-meta", owner: a.owner, peer: b.owner, relation: "device", note: "Phone" }, ac)).status, 200);
  assert.equal((await post({ op: "link-supersede", owner: a.owner, olderId: b.owner, newerId: a.owner, note: "Replaced" }, ac)).status, 200);
  // Direct cycle rejected 409.
  assert.equal((await post({ op: "link-supersede", owner: a.owner, olderId: a.owner, newerId: b.owner }, ac)).status, 409);

  // Switch to B: op=ids stays allowed with readOnly=true; link-meta/link-supersede rejected 409.
  assert.equal((await post({ op: "switch", owner: a.owner, peer: b.owner }, ac)).status, 200);
  const switched = await post({ op: "ids", owner: b.owner }, ac);
  assert.equal(switched.status, 200);
  assert.equal(switched.readOnly, true);
  assert.equal(switched.active, b.owner);
  assert.deepEqual(switched.peers, [b.owner]);
  assert.equal(switched.links[0].relation, "device");
  assert.equal(switched.links[0].note, "Phone");
  assert.deepEqual(switched.links[0].supersededBy, [a.owner]);
  assert.equal((await post({ op: "link-meta", owner: b.owner, peer: a.owner, relation: "alt", note: "nope" }, ac)).status, 409);
  assert.equal((await post({ op: "link-supersede", owner: b.owner, olderId: b.owner, newerId: a.owner }, ac)).status, 409);
});

test("same_machine link approval flow (device-key & session-key) and security gates", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const origin = "https://id.test";
  const post = async (command, { cookie = "", source = origin, contentType = "application/json", secFetchSite = "same-origin" } = {}) => {
    const body = JSON.stringify(command);
    const headers = {
      "content-type": contentType,
      "content-length": String(Buffer.byteLength(body)),
      cookie,
      origin: source,
    };
    if (secFetchSite !== null) headers["sec-fetch-site"] = secFetchSite;
    const r = await accounts.handle(new Request(origin + "/try/store/auth", { method: "POST", body, headers }));
    return { status: r.status, headers: r.headers, cookie: r.headers.get("set-cookie")?.split(";")[0], ...await r.json() };
  };
  const key = async () => {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const id = Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex");
    return {
      id,
      owner: "u-" + id,
      sign: async ch => Buffer.from(await crypto.subtle.sign("Ed25519", pair.privateKey, Buffer.from(ch))).toString("hex"),
    };
  };
  const prove = async (k, cookie, params = {}) => {
    const { ticket, options } = await post({ op: "key", ...params }, { cookie });
    return post({ op: "finish", ticket, response: { id: k.id, signature: await k.sign(options.challenge) } }, { cookie });
  };
  const [a, b, c] = await Promise.all([key(), key(), key()]);
  const ac = (await prove(a)).cookie;
  const bc = (await prove(b)).cookie;
  const cc = (await prove(c)).cookie;

  // callbackPort bounds validation.
  for (const badPort of [1023, 65536, "8080", 8080.5]) {
    assert.equal((await post({ op: "link-request-same-machine", owner: a.owner, callbackPort: badPort }, { cookie: ac })).status, 400);
  }
  assert.equal((await post({ op: "link-request-same-machine", owner: a.owner, sourceLabel: "x".repeat(61) }, { cookie: ac })).status, 400);

  // Full device-key same_machine flow with loopback callbackPort 8080.
  const req = await post({ op: "link-request-same-machine", owner: a.owner, sourceLabel: "Desktop App", callbackPort: 8080 }, { cookie: ac });
  assert.equal(req.status, 200);
  assert.equal(req.mode, "same_machine");
  assert.ok(req.expiresAt > Date.now() && req.expiresAt <= Date.now() + 125000);

  // android-purpose reports mode; android-link-review rejects cross-use of same_machine ticket.
  const purpose = await post({ op: "android-purpose", ticket: req.ticket, owner: b.owner }, { cookie: bc });
  assert.equal(purpose.link, true);
  assert.equal(purpose.mode, "same_machine");
  assert.equal((await post({ op: "android-link-review", ticket: req.ticket, owner: b.owner, response: { code: "123456" } }, { cookie: bc })).status, 409);

  // Same account cannot preview/approve its own link request.
  assert.equal((await post({ op: "link-pending-preview", ticket: req.ticket }, { cookie: ac })).status, 409);

  // Preview succeeds for B and mints single-use approvalNonce + 2-digit matchBadge.
  const preview = await post({ op: "link-pending-preview", ticket: req.ticket }, { cookie: bc });
  assert.equal(preview.status, 200);
  assert.equal(preview.sourceId, a.owner);
  assert.equal(preview.targetId, b.owner);
  assert.equal(preview.sourceLabel, "Desktop App");
  assert.match(preview.matchBadge, /^[0-9]{2}$/);

  const baseApprove = {
    op: "link-approve-same-machine",
    ticket: req.ticket,
    confirm: true,
    owner: b.owner,
    approvalNonce: preview.approvalNonce,
    relation: "device",
    note: "My desktop",
  };
  // Security rejections: Sec-Fetch-Site, Origin, Content-Type, wrong nonce.
  assert.equal((await post(baseApprove, { cookie: bc, secFetchSite: null })).status, 403);
  assert.equal((await post(baseApprove, { cookie: bc, secFetchSite: "cross-site" })).status, 403);
  assert.equal((await post(baseApprove, { cookie: bc, source: "https://evil.test" })).status, 403);
  assert.equal((await post(baseApprove, { cookie: bc, contentType: "text/plain" })).status, 403);
  assert.equal((await post({ ...baseApprove, approvalNonce: "bad" }, { cookie: bc })).status, 409);
  assert.equal((await post({ ...baseApprove, owner: a.owner }, { cookie: ac })).status, 409);
  assert.equal((await post({ ...baseApprove, confirm: false }, { cookie: bc })).status, 400);

  // Stale session requires step-up proof.
  const bHash = await accounts.session(new Request(origin, { headers: { cookie: bc } }));
  storage.sql.exec("UPDATE web_sessions SET expires=? WHERE hash=?", Date.now() + 3600_000, bHash);
  const stepUpRes = await post(baseApprove, { cookie: bc });
  assert.equal(stepUpRes.status, 409);
  assert.equal(stepUpRes.code, "step_up_required");

  // Fresh step-up approval succeeds and returns strict loopback redirectUrl with zero secrets.
  const verified = await prove(b, bc, { step: "verify", owner: b.owner });
  const approved = await post({ ...baseApprove, approval: verified.approval }, { cookie: bc });
  assert.equal(approved.status, 200);
  assert.equal(approved.approved, true);
  assert.equal(approved.redirectUrl, "http://127.0.0.1:8080/callback?ticket=" + req.ticket + "&approved=1");

  // Replay of same approvalNonce fails 409.
  assert.equal((await post(baseApprove, { cookie: bc })).status, 409);

  // Initiator polls and completes via Ed25519 device-key signature; metadata applied both directions.
  const polled = await post({ op: "android-link-poll", owner: a.owner, response: { verifier: req.verifier } }, { cookie: ac });
  assert.equal(polled.status, 200);
  assert.equal(polled.mode, "same_machine");
  assert.equal(polled.state, "approved");
  assert.equal(polled.relation, "device");
  const connected = await post({
    op: "android-link-connect",
    owner: a.owner,
    peer: b.owner,
    response: { id: a.id, verifier: req.verifier, signature: await a.sign(polled.challenge) },
  }, { cookie: ac });
  assert.equal(connected.status, 200);
  assert.ok(!connected.cookie);
  const bLinks = (await post({ op: "ids", owner: b.owner }, { cookie: bc })).links;
  assert.equal(bLinks.find(x => x.peer === a.owner).relation, "device");
  assert.equal(bLinks.find(x => x.peer === a.owner).note, "My desktop");

  // Session-key completion path (no signature) works for same_machine self-device with fresh session.
  const req2 = await post({ op: "link-request-same-machine", owner: c.owner }, { cookie: cc });
  const prev2 = await post({ op: "link-pending-preview", ticket: req2.ticket }, { cookie: ac });
  assert.equal((await post({
    op: "link-approve-same-machine",
    ticket: req2.ticket,
    confirm: true,
    owner: a.owner,
    approvalNonce: prev2.approvalNonce,
    relation: "alt",
    note: "Second tab",
  }, { cookie: ac })).status, 200);
  const sesDone = await post({
    op: "android-link-connect",
    owner: c.owner,
    peer: a.owner,
    response: { verifier: req2.verifier },
  }, { cookie: cc });
  assert.equal(sesDone.status, 200);
  assert.ok(!sesDone.cookie);
  assert.equal((await post({ op: "ids", owner: c.owner }, { cookie: cc })).peers.includes(a.owner), true);

  // Expiry rejection (TTL 120s).
  const req3 = await post({ op: "link-request-same-machine", owner: c.owner }, { cookie: cc });
  storage.sql.exec("UPDATE android_id_links SET expires=0 WHERE ticket=?", req3.ticket);
  assert.equal((await post({ op: "link-pending-preview", ticket: req3.ticket }, { cookie: bc })).status, 409);

  // Rate limit 429 on 128 active rows.
  for (let i = 0; i < 128; i++) {
    storage.sql.exec(
      "INSERT INTO android_id_links(ticket,code,expires,app_hash,app_id,device,mode,state) VALUES(?,NULL,?,?,?,?,'same_machine','pending')",
      i.toString(16).padStart(64, "0"), Date.now() + 120000, "cap", c.owner, c.owner,
    );
  }
  assert.equal((await post({ op: "link-request-same-machine", owner: c.owner }, { cookie: cc })).status, 429);
});

test("device-id automaticRoute allows /try/community/, ?profile=1, and ?account=1 while blocking override/pairing routes", async () => {
  const { automaticRoute } = await import("../store/device-id.mjs");
  const ok = [
    "https://id.test/try/store/",
    "https://id.test/try/store/?account=1",
    "https://id.test/try/store/?profile=1",
    "https://id.test/try/community/",
    "https://id.test/try/community/index.html",
    "https://id.test/try/player/",
    "https://id.test/try/super/",
  ];
  for (const u of ok) assert.equal(automaticRoute(new URL(u)), true, `Expected allowed: ${u}`);

  const blocked = [
    "https://id.test/try/store/?android=" + "a".repeat(64),
    "https://id.test/try/store/?pair=1",
    "https://id.test/try/store/?native-google=1",
    "https://id.test/try/store/?cabinet=1",
    "https://id.test/try/store/?signin=1",
    "https://id.test/try/store/?switch=1",
    "https://id.test/try/store/?logout=1",
    "https://id.test/try/store/?approve-link=" + "b".repeat(64),
    "https://id.test/try/store/?iroh_id=abc",
    "http://id.test/try/community/",
  ];
  for (const u of blocked) assert.equal(automaticRoute(new URL(u)), false, `Expected blocked: ${u}`);
});

test("Round 2 regressions: link-pending-preview nonce cap, auth_buckets 8/3min, stale session-key step-up, mode='code' no-sig reject, malformed signature, normalizeLinkNote", async t => {
  const { normalizeLinkNote } = await import("../src/linked-ids.mjs");
  for (const ch of ["\u200B", "\uFEFF", "\u2028", "\u2029"]) {
    assert.equal(normalizeLinkNote("a" + ch + "b").ok, false, `Expected note rejection for U+${ch.charCodeAt(0).toString(16)}`);
  }

  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage);
  const origin = "https://id.test";
  const post = async (command, { cookie = "", bucket = "", secFetchSite = "same-origin" } = {}) => {
    const body = JSON.stringify(command);
    const headers = {
      "content-type": "application/json",
      "content-length": String(Buffer.byteLength(body)),
      cookie,
      origin,
      "sec-fetch-site": secFetchSite,
    };
    const r = await accounts.handle(new Request(origin + "/try/store/auth", { method: "POST", body, headers }), null, bucket);
    return { status: r.status, cookie: r.headers.get("set-cookie")?.split(";")[0], ...await r.json() };
  };
  const key = async () => {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const id = Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex");
    return {
      id,
      owner: "u-" + id,
      sign: async ch => Buffer.from(await crypto.subtle.sign("Ed25519", pair.privateKey, Buffer.from(ch))).toString("hex"),
    };
  };
  const prove = async (k, cookie, params = {}) => {
    const { ticket, options } = await post({ op: "key", ...params }, { cookie });
    return post({ op: "finish", ticket, response: { id: k.id, signature: await k.sign(options.challenge) } }, { cookie });
  };
  const [a, b, c] = await Promise.all([key(), key(), key()]);
  const ac = (await prove(a)).cookie;
  const bc = (await prove(b)).cookie;
  const cc = (await prove(c)).cookie;

  // 1) Repeated link-pending-preview (520x) keeps <=1 nonce per (ticket, session) so innocent op:key still returns 200.
  const req = await post({ op: "link-request-same-machine", owner: a.owner }, { cookie: ac });
  assert.equal(req.status, 200);
  let lastPreview;
  for (let i = 0; i < 520; i++) {
    lastPreview = await post({ op: "link-pending-preview", ticket: req.ticket }, { cookie: bc });
    assert.equal(lastPreview.status, 200);
  }
  const bHash = await accounts.session(new Request(origin, { headers: { cookie: bc } }));
  const flowRows = storage.sql.exec("SELECT count(*) AS n FROM login_nonce WHERE flow=?", "same-approve:" + req.ticket + ":" + bHash).toArray()[0].n;
  assert.equal(flowRows, 1);
  assert.equal((await post({ op: "key" }, { cookie: cc })).status, 200);

  // 2) Malformed response.signature ("" and 123) rejected cleanly with 400 on android-link-connect.
  assert.equal((await post({
    op: "link-approve-same-machine",
    ticket: req.ticket,
    confirm: true,
    owner: b.owner,
    approvalNonce: lastPreview.approvalNonce,
  }, { cookie: bc })).status, 200);
  for (const badSig of ["", 123]) {
    const badRes = await post({
      op: "android-link-connect",
      owner: a.owner,
      peer: b.owner,
      response: { id: a.id, verifier: req.verifier, signature: badSig },
    }, { cookie: ac });
    assert.equal(badRes.status, 400);
  }

  // 3) Stale-session step_up_required on android-link-connect session-key completion.
  const aHash = await accounts.session(new Request(origin, { headers: { cookie: ac } }));
  storage.sql.exec("UPDATE web_sessions SET expires=? WHERE hash=?", Date.now() + 3600_000, aHash);
  const staleRes = await post({
    op: "android-link-connect",
    owner: a.owner,
    peer: b.owner,
    response: { verifier: req.verifier },
  }, { cookie: ac });
  assert.equal(staleRes.status, 409);
  assert.equal(staleRes.code, "step_up_required");

  // 4) mode='code' rejects android-link-connect without signature.
  const codeReq = await post({ op: "android-link-start", owner: c.owner, peer: c.owner }, { cookie: cc });
  assert.equal(codeReq.status, 200);
  assert.equal((await post({ op: "android-link-review", ticket: codeReq.ticket, owner: b.owner, response: { code: codeReq.code } }, { cookie: bc })).status, 200);
  const bVer = await prove(b, bc, { step: "verify", owner: b.owner });
  assert.equal((await post({ op: "android-link-approve", ticket: codeReq.ticket, owner: b.owner, approval: bVer.approval }, { cookie: bc })).status, 200);
  const noSigCode = await post({
    op: "android-link-connect",
    owner: c.owner,
    peer: b.owner,
    response: { verifier: codeReq.verifier },
  }, { cookie: cc });
  assert.equal(noSigCode.status, 409);

  // 5) auth_buckets 8-per-3-min rate limit with non-empty bucket on link-request-same-machine.
  const bucketKey = "ip:203.0.113.42";
  for (let i = 0; i < 8; i++) {
    const okReq = await post({ op: "link-request-same-machine", owner: c.owner }, { cookie: cc, bucket: bucketKey });
    assert.equal(okReq.status, 200, `Expected attempt ${i + 1} to succeed`);
  }
  const limited = await post({ op: "link-request-same-machine", owner: c.owner }, { cookie: cc, bucket: bucketKey });
  assert.equal(limited.status, 429);
  assert.equal(limited.code, "pairing_rate_limited");
});
