import assert from "node:assert/strict";
import { test } from "node:test";
import { worker, origin, ok } from "./launchpad-fixture.mjs";

const encode = value => Buffer.from(JSON.stringify(value)).toString("base64url");

test("Google login in the Launchpad Worker verifies a signed token and issues a real session", async t => {
  // Oracle: the deployed compatibility date must support the actual fetch
  // options. Exactly one fixed-origin JWKS request can satisfy a fresh cache.
  // A redirect is rejected even when the body itself contains the right key.
  const clientId = "123456789-test.apps.googleusercontent.com";
  const algorithm = {name:"RSASSA-PKCS1-v1_5",hash:"SHA-256",modulusLength:2048,publicExponent:new Uint8Array([1,0,1])};
  const pair = await crypto.subtle.generateKey(algorithm,true,["sign","verify"]);
  const { n, e } = await crypto.subtle.exportKey("jwk",pair.publicKey);
  const key = { n, e, kty:"RSA", kid:"0123456789abcdef".repeat(2), alg:"RS256", use:"sig" };
  const calls = [];
  const mf = await worker(t, {clientId, fetch(request) {
    calls.push([request.method,request.url,request.headers.has("cookie"),request.headers.has("authorization")]);
    if (calls.length === 1) return Response.json({keys:[key]}, {
      status:302,headers:{location:"https://wrong.test/keys"},
    });
    return Response.json({keys:[key]}, {headers:{"cache-control":"public, max-age=3600"}});
  }});
  const jwks = ["GET","https://www.googleapis.com/oauth2/v3/certs",false,false];
  const post = command => mf.dispatchFetch(origin + "/try/store/auth", {
    method:"POST", body:JSON.stringify(command), headers:{origin,"content-type":"application/json"},
  });
  async function proof(changes = {}) {
    const {ticket,options} = await (await ok(post({op:"google"}))).json();
    assert.equal(options.clientId,clientId);
    const now = Math.floor(Date.now()/1000);
    const payload = {
      iss:"https://accounts.google.com", sub:"107000000000000000001", email_verified:true,
      email:"test@example.invalid", name:"Example", iat:now-30, nbf:now-60, exp:now+3600,
      azp:clientId, aud:clientId, nonce:options.nonce, ...changes,
    };
    const input = encode({alg:key.alg,kid:key.kid,typ:"JWT"})+"."+encode(payload);
    const sig = await crypto.subtle.sign(algorithm,pair.privateKey,Buffer.from(input));
    return {op:"finish",ticket,response:{id:input+"."+Buffer.from(sig).toString("base64url")}};
  }
  async function rejected(command,code,status = 401) {
    const result = await post(command);
    const body = await result.json();
    assert.equal(result.status,status);
    assert.equal(body.code,code);
    assert.ok(body.error);
    assert.ok(!JSON.stringify(body).includes(command.response.id));
    assert.equal(result.headers.has("set-cookie"),false);
    assert.equal((await post(command)).status,401,"failed attempts must consume their ticket");
  }
  await rejected(await proof(),"google_keys",503);
  assert.deepEqual(calls,[jwks]);
  const login = await proof();
  const session = await ok(post(login));
  const {id} = await session.json();
  assert.match(id,/^u-[a-f0-9]{64}$/);
  const cookie = session.headers.get("set-cookie").split(";")[0];
  const profile = await ok(mf.dispatchFetch(origin + "/try/player/profile",{headers:{cookie}}));
  assert.equal((await profile.json()).id,id);
  assert.equal((await post(login)).status,401);
  await rejected(await proof({nonce:"another-attempt"}),"google_nonce");
  await rejected(await proof({aud:[clientId,"other"]}),"google_client");
  await rejected(await proof({azp:"other"}),"google_client");
  await rejected(await proof({exp:1}),"google_time");
  await rejected(await proof({iss:"https://example.invalid"}),"google_invalid");
  assert.deepEqual(calls,[jwks,jwks]);
});
