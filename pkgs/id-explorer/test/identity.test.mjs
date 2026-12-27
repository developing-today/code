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
      assert.equal((await post(command)).status,401);
      await post({op:"logout"},cookie);
      assert.equal((await who(cookie)).guest,true);
    }
  }
  assert.equal(ids.size,2);
});
