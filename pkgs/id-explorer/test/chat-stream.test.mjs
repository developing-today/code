import assert from "node:assert/strict";
import { setTimeout as pause } from "node:timers/promises";
import test from "node:test";
import { chatPath, chatInternal, routeChat, serveChat } from "../src/chat-stream.mjs";
import { worker, signIn, ok, origin } from "./launchpad-fixture.mjs";

const headers = {origin, Upgrade:"websocket"};
const reader = (query, options={}) =>
  new Request(origin+chatPath+"?"+query,{headers,...options});

test("upgrade admission allows a single public slug and forwards no credentials",()=>{
  const store = {
    idFromName:name=>name,
    get:id=>({fetch:(url,init)=>({id,url,init})}),
  };
  const route=(...args)=>routeChat(reader(...args),store);
  for (const query of ["","room=","room=bad%2Fname","room=Mixed","room="+"x".repeat(49),
    "room=chat&room=forum","room=chat&token=secret","room=connections","room=sprites"])
    assert.equal(route(query).status,400,query);
  assert.equal(route("room=chat",{method:"POST"}).status,405);
  assert.equal(route("room=chat",{headers:{origin}}).status,426);
  for (const from of ["null","https://id.test.other","https://example.org","http://id.test"])
    assert.equal(route("room=chat",{headers:{...headers,origin:from}}).status,403);
  const {id,url,init}=route("room=chat",{headers:{...headers,Cookie:"secret",Authorization:"secret"}});
  assert.deepEqual(init,{headers:{Upgrade:"websocket"}});
  assert.equal(url,"https://chat.internal"+chatInternal+"?room=chat");
  assert.notEqual(id,route("room=another").id);
  const state={id,getWebSockets:()=>Array(2048)};
  assert.equal(serveChat(state,store,new Request(url,init)).status,503);
  assert.equal(serveChat(state,store,new Request(url+"-other",{method:"POST"})).status,404);
});

test("one slow or disconnected subscriber does not block other readers",()=>{
  const sent=[],closed=[];
  const store={idFromName:()=>42};
  const state={id:42,getWebSockets:()=>[
    {send(){ throw Error("disconnected"); }, close(){ throw Error("closed"); }},
    {bufferedAmount:20000,close:code=>closed.push(code),send:data=>sent.push(data)},
    {send:data=>sent.push(data)},
  ]};
  const post=new Request("https://chat.internal"+chatInternal+"?room=chat",{method:"POST"});
  assert.equal(serveChat(state,store,post).status,204);
  assert.deepEqual(closed,[1013]);
  assert.deepEqual(sent,['{"type":"changed"}']);
});

async function until(condition, label) {
  for (let i=0;i<500;i++) {
    if (condition()) return;
    await pause(10);
  }
  assert.fail("Timeout waiting for "+label);
}

test("only newly committed public posts produce hints, and only in their own room",async t=>{
  const mf=await worker(t);
  const {cookie}=await signIn(mf);
  const api=origin+"/try/graph/api";
  const clients=[];
  const listen=async room=>{
    const res=await mf.dispatchFetch(origin+chatPath+"?room="+room,{headers});
    assert.equal(res.status,101);
    const ws=res.webSocket;
    const messages=[];
    const client={ws,messages};
    clients.push(client);
    ws.addEventListener("message",e=>messages.push(e.data));
    ws.addEventListener("close",e=>{ client.closed=e.code; });
    ws.accept();
    await until(()=>messages.length,"ready");
    assert.deepEqual(messages,['{"type":"ready"}']);
    return client;
  };
  const send=(msg,session=cookie)=>mf.dispatchFetch(api,{
    method:"POST", headers:{origin,cookie:session,"content-type":"application/json"},
    body:JSON.stringify(msg),
  });
  const entry={room:"orchard",text:"A note from our room",nonce:crypto.randomUUID()};
  try {
    for (const app of ["chat","irc"]) {
      const page=origin+"/try/player/?app="+app;
      const policy=async url=>(await mf.dispatchFetch(url)).headers.get("content-security-policy");
      assert.ok((await policy(page)).includes("wss://id.test"+chatPath));
      assert.ok(!(await policy(page+"&dns=my.example")).includes(chatPath));
    }
    const first=await listen("orchard"),second=await listen("orchard"),other=await listen("garden");
    const bad=await listen("orchard");
    bad.ws.send('{"type":"changed"}');
    await until(()=>bad.closed,"closing a writer");
    assert.equal((await mf.dispatchFetch(origin+chatInternal+"?room=orchard",{method:"POST"})).status,404);
    assert.equal((await send(entry,"")).status,401);
    assert.equal((await send({...entry,text:""})).status,400);
    const saved=await (await ok(send(entry))).json();
    await until(()=>first.messages.length>=2 && second.messages.length>=2,"room hints");
    const read=async query=>(await ok(mf.dispatchFetch(api+"?room=orchard"+query))).json();
    const latest=(await read("")).items[0];
    assert.equal(latest.id,saved.id);
    assert.equal(latest.text,entry.text);
    assert.equal((await (await ok(send(entry))).json()).id,saved.id);
    const reply=await (await ok(send({...entry,text:"Reply",replyTo:saved.id,nonce:crypto.randomUUID()}))).json();
    await until(()=>first.messages.length>=3 && second.messages.length>=3,"a second wakeup");
    assert.deepEqual((await read("&after="+latest.seq)).items.map(x=>x.id),[reply.id]);
    for (const {messages} of [first,second]) assert.deepEqual(messages,
      ['{"type":"ready"}','{"type":"changed"}','{"type":"changed"}']);
    assert.deepEqual(other.messages,['{"type":"ready"}']);
  } finally {
    for (const client of clients) if (!client.closed) client.ws.close(1000);
  }
});
