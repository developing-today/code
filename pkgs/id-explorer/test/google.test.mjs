import assert from "node:assert/strict";
import {test} from "node:test";
import {PublisherAccounts} from "../src/identity.mjs";
import {catalogDb} from "./catalog-db.mjs";
import {validClientId,verifyGoogle} from "../src/google.mjs";
import {renderGoogle} from "../store/google.mjs";

const clientId = "123456789-example.apps.googleusercontent.com";
const nonce = "abcdef0123456789".repeat(4);
const encode = obj=>Buffer.from(JSON.stringify(obj)).toString("base64url");

test("Google sign-in requires a web client ID and a signed, current nonce for this client", async t=>{
  // Oracle: only the signed subject bound to this exact issuer, clock,
  // client and challenge is accepted. Email is not part of the identity.
  for (const bad of [null,"",42,"example.com",clientId+".invalid","https://"+clientId])
    assert.equal(validClientId(bad),false);
  assert.equal(validClientId(clientId),true);
  const algorithm = {name:"RSASSA-PKCS1-v1_5",hash:"SHA-256",modulusLength:2048,publicExponent:new Uint8Array([1,0,1])};
  const pair = await crypto.subtle.generateKey(algorithm,true,["sign","verify"]);
  const key = {...await crypto.subtle.exportKey("jwk",pair.publicKey),kid:"fixture",use:"sig"};
  let fetches = 0;
  t.mock.method(globalThis,"fetch",async (url,options)=>{
    assert.equal(url,"https://www.googleapis.com/oauth2/v3/certs");
    assert.equal(options.redirect,"manual");
    fetches++;
    return Response.json({keys:[key]},{headers:{"Cache-Control":"public, max-age=3600"}});
  });
  const now = Math.floor(Date.now()/1000);
  const claims = {sub:"subject-A",iss:"https://accounts.google.com",aud:clientId,
    nonce,iat:now-5,exp:now+3600,email:"someone@example.com"};
  async function token(changes={},header={}) {
    const input = encode({alg:"RS256",kid:key.kid,...header})+"."+encode({...claims,...changes});
    const signature = await crypto.subtle.sign(algorithm,pair.privateKey,Buffer.from(input));
    return input+"."+Buffer.from(signature).toString("base64url");
  }
  // Exercise the actual account exchange, including repeated sign-in from
  // a separate browser. The same email must never join distinct subjects.
  const storage=catalogDb();
  t.after(storage.close);
  const accounts=new PublisherAccounts(storage,clientId);
  const origin="https://id.test";
  const post=(command,agent="browser")=>{
    const body=JSON.stringify(command);
    return accounts.handle(new Request(origin+"/try/store/auth",{method:"POST",body,
      headers:{origin,"user-agent":agent,"content-type":"application/json","content-length":String(Buffer.byteLength(body))}}));
  };
  assert.equal((await (await post({op:"methods"})).json()).google,true);
  assert.equal((await post({op:"google"},"Dalvik/2.1.0")).status,403);
  const login=async (sub,email)=>{
    const {options,ticket}=await (await post({op:"google"})).json();
    assert.equal(options.clientId,clientId);
    assert.equal(options.androidReady,false);
    const id=await token({nonce:options.nonce,sub,email});
    const finish={op:"finish",ticket,response:{id}};
    const result=await post(finish);
    assert.equal(result.status,200);
    const publisher=(await result.json()).id;
    assert.match(publisher,/^u-[a-f0-9]{64}$/);
    const cookie=result.headers.get("set-cookie").split(";")[0];
    assert.equal((await accounts.actor(new Request(origin,{headers:{cookie}}))).id,publisher);
    assert.equal((await post(finish)).status,401);
    return publisher;
  };
  const publisher=await login("subject-A","person@example.com");
  assert.equal(await login("subject-A","changed@example.com"),publisher);
  assert.notEqual(await login("subject-B","person@example.com"),publisher);

  const verify = credential=>verifyGoogle(credential,clientId,nonce);
  const good = await token();
  assert.equal(await verify(good),"subject-A");
  assert.equal(await verify(await token({iss:"accounts.google.com",azp:clientId,email:"different@example.com"})),"subject-A");
  assert.equal(await verify(await token({aud:[clientId],azp:clientId})),"subject-A");
  assert.equal(await verify(await token({sub:"subject-B"})),"subject-B");
  const androidId = "123456789-android.apps.googleusercontent.com";
  const native = await token({azp:androidId});
  await assert.rejects(verify(native));
  assert.equal(await verifyGoogle(native,clientId,nonce,androidId),"subject-A");
  await assert.rejects(verifyGoogle(native,clientId,nonce,clientId));
  await assert.rejects(verifyGoogle(native,clientId,nonce+"x",androidId));
  await assert.rejects(verifyGoogle(await token({aud:androidId,azp:androidId}),clientId,nonce,androidId));
  await assert.rejects(verifyGoogle(await token({azp:null}),clientId,nonce,null));
  // Oracle: only the two exact configured presenters may use a different
  // azp. An unregistered client in the very same project must still fail.
  const other = "123456789-second.apps.googleusercontent.com";
  const presenters = androidId+","+other;
  for (const azp of [androidId,other]) {
    assert.equal(await verifyGoogle(await token({azp}),clientId,nonce,presenters),"subject-A");
    await assert.rejects(verifyGoogle(await token({azp,aud:azp}),clientId,nonce,presenters));
    await assert.rejects(verifyGoogle(await token({azp,nonce:nonce+"x"}),clientId,nonce,presenters));
  }
  await assert.rejects(verifyGoogle(await token({azp:"123456789-unlisted.apps.googleusercontent.com"}),clientId,nonce,presenters));
  await assert.rejects(verifyGoogle(native,clientId,nonce,presenters+",other"));
  await assert.rejects(verifyGoogle(native,clientId,nonce,androidId+",*"));
  const androidAccounts=new PublisherAccounts(storage,clientId,presenters);
  const send=async command=>{
    const body=JSON.stringify(command);
    return androidAccounts.handle(new Request(origin+"/try/store/auth",{method:"POST",body,
      headers:{origin,"content-type":"application/json","content-length":String(Buffer.byteLength(body))}}));
  };
  const challenge=await (await send({op:"google"})).json();
  assert.equal(challenge.options.androidReady,true);
  const response={id:await token({azp:other,nonce:challenge.options.nonce})};
  const signed=await send({op:"finish",ticket:challenge.ticket,response});
  assert.equal((await signed.json()).id,publisher);
  assert.match(signed.headers.get("set-cookie"),/^__Host-launchpad=[a-f0-9]{64}; Path=\/; Secure; HttpOnly; SameSite=Strict; Max-Age=604800$/);
  assert.equal((await send({op:"finish",ticket:challenge.ticket,response})).status,401);
  await assert.rejects(verifyGoogle(good,clientId,nonce+"x"));
  await assert.rejects(verifyGoogle(good,"",nonce));
  await assert.rejects(verifyGoogle(good,clientId,""));
  await assert.rejects(verify(good.replace(encode(claims),encode({...claims,sub:"subject-C"}))));
  for (const changes of [
    {iss:"https://example.com"},{exp:now-1},{exp:undefined},{iat:now+300},{iat:undefined},
    {nbf:now+300},{sub:""},{sub:"a".repeat(256)},{sub:12345},{sub:undefined},
    {aud:"other"},{aud:[]},{aud:[clientId,"other"]},{aud:[clientId],azp:"other"},{azp:"other"},{nonce:undefined},{nonce:"different"},
  ]) await assert.rejects(verify(await token(changes)));
  for (const header of [{alg:"none"},{alg:"HS256"},{kid:"changed"},{kid:undefined},{crit:["extra"]}])
    await assert.rejects(verify(await token({},header)));
  for (const malformed of [null,"","a.b.c",".".repeat(100),"x".repeat(16385)])
    await assert.rejects(verify(malformed));
  assert.equal(fetches,1,"a cached key set serves repeated attempts, even a new kid");
});

test("only the most recent visible Google button can finish a challenge once",async t=>{
  // Oracle: stale, dismissed and duplicate completions do not call the account API.
  const configs = [], calls = [], errors = [];
  const id = {
    initialize:config=>configs.push(config),
    renderButton:(slot,options)=>{
      assert.equal(options.type,slot.clientWidth < 200 ? "icon" : "standard");
      assert.equal(options.width,slot.clientWidth < 200 ? undefined : String(Math.min(240,slot.clientWidth)));
      assert.equal(options.text,slot.clientWidth < 200 ? undefined : slot.clientWidth < 240 ? "signin_with" : "continue_with");
    },
  };
  const previous = globalThis.window;
  t.after(()=>{ if (previous === undefined) delete globalThis.window; else globalThis.window = previous; });
  globalThis.window = {google:{accounts:{id}}};
  const box = {clientWidth:650,isConnected:true,closest:()=>null,replaceChildren(){}};
  const open = nonce=>renderGoogle(box,{clientId,nonce},credential=>calls.push(credential),e=>errors.push(e));
  await open(nonce);
  box.clientWidth = 220;
  await open(nonce+"2");
  assert.equal(configs[1].nonce,nonce+"2");
  assert.equal(configs[1].auto_select,false);
  await configs[0].callback({credential:"stale"});
  await configs[1].callback({credential:"current"});
  await configs[1].callback({credential:"duplicate"});
  box.clientWidth = 180;
  await open(nonce+"3");
  box.isConnected = false;
  await configs[2].callback({credential:"dismissed"});
  assert.deepEqual(calls,["current"]);
  assert.deepEqual(errors,[]);
});
