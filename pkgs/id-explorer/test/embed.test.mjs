import assert from "node:assert/strict";
import test from "node:test";
import { discussionScope, hostedDiscussion } from "../community/embed.mjs";
import { discussionURL, readContext } from "../community/discussion.mjs";

const moduleURL = "https://id.test/try/community/embed.mjs";
const id = c => "content/raw-blake3-256." + c.repeat(64);

test("oracle: embeds and the standard linked Chat and Forum routes address the same objects", () => {
  for (const target of [id("a"), "id:app/chess", "https://EXAMPLE.org:443/a/../b?topic=x&room=abc#part"]) {
    for (const mode of ["chat","forum"]) {
      const route = new URL(discussionURL(target,mode === "forum"),moduleURL);
      const {target: expected} = readContext(route.searchParams,"links");
      const options = {target,mode,thread:id("b")};
      const scope = discussionScope(options);
      options.target = "id:app/changed";
      assert.deepEqual(scope,{target:expected,mode,thread:id("b")});
    }
  }
  assert.deepEqual(discussionScope({target:"https://Example.org"}),{
    target:"https://example.org/",mode:"chat",thread:null,
  });
});

test("oracle: malformed scopes and transport options never produce a public fallback", () => {
  const target = "id:app/chess";
  for (const options of [null, [], {}, Object.create({target}),
    {target:""}, {target:"javascript:alert(1)"}, {target:"/relative"}, {target:"https://key:secret@example.org"},
    {target,mode:""}, {target,mode:"private"}, {target,thread:""}, {target,thread:[id("b")]},
    {target,thread:id("b")+"&room=forum"}, {target,quote:id("b")}, {target,room:"chat"}]) {
    assert.throws(()=>discussionScope(options));
  }
  for (const name of ["peer","iroh","private","circle","endpoint","server","dns","offline"]) {
    assert.throws(()=>discussionScope({target,[name]:""}));
  }
});

function page(href = "https://id.test/try/player/?app=chess", marker = "data-launchpad") {
  const current = {
    navigator:{onLine:true},location:{href},
    document:{baseURI:href,body:{hasAttribute:name=>name === marker}},
  };
  current.parent = current;
  return current;
}

test("oracle: only marked same-origin Launchpad frames can host an embed", () => {
  assert.equal(hostedDiscussion(page(),moduleURL),true);
  assert.equal(hostedDiscussion(page(undefined,"data-graph-room"),moduleURL),true);
  assert.equal(hostedDiscussion(page(undefined,"data-other"),moduleURL),false);
  for (const url of ["https://other.test/try/", "file:///try/player/", "https://id.test/private/"]) {
    assert.equal(hostedDiscussion(page(url),moduleURL),false);
  }
  const host = page();
  host.navigator.onLine = false;
  assert.equal(hostedDiscussion(host,moduleURL),false);
  host.navigator.onLine = true;
  host.document.baseURI = "https://elsewhere.test/try/";
  assert.equal(hostedDiscussion(host,moduleURL),false);
  host.document.baseURI = host.location.href;
  host.parent = {get location() { throw new Error("frame blocked"); }};
  assert.equal(hostedDiscussion(host,moduleURL),false);
});

test("oracle: an explicit destination at any depth disconnects the existing mount", () => {
  const app = page();
  app.parent = page("https://id.test/try/store/");
  app.parent.parent = page("https://id.test/try/");
  for (const frame of [app,app.parent,app.parent.parent]) {
    const href = frame.location.href;
    for (const name of ["peer","iroh_id","private","graphEndpoint","server","DNS","offline"]) {
      const address = new URL(href);
      address.searchParams.set(name,"");
      frame.location.href = address.href;
      assert.equal(hostedDiscussion(app,moduleURL),false);
      frame.location.href = href;
      assert.equal(hostedDiscussion(app,moduleURL),true);
    }
  }
});
