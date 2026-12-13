import assert from "node:assert/strict";
import test from "node:test";
import { discussionURL, normalizeCategory, normalizeTarget, quoteURL, readContext } from "../community/discussion.mjs";
import { defaultRoom, postDraft } from "../community/panel.mjs";

const base = "https://id.test/try/player/?peer=hidden&token=ignored";
const object = "content/raw-blake3-256." + "af".repeat(32);

test("oracle: both app views reopen the same explicit target with no ambient state", () => {
  for (let i=0;i<1024;i++) {
    const name = "https://ExAmPle.com:443/a/" + i + "?x=" + (i%7) + "&x=2#p" + i;
    for (const forum of [true,false]) {
      const page = new URL(discussionURL(name,forum),base);
      const params = page.searchParams;
      assert.equal(defaultRoom(page),"links");
      assert.equal(params.get("app"),forum ? "phpbb" : "irc");
      assert.deepEqual([...params.keys()],["app","room","target"]);
      const {target} = readContext(params,"links");
      assert.equal(target,new URL(name).href);
      assert.equal(normalizeTarget(target),target);
    }
  }
  for (const target of [object,"id:app/notes","id:object/"+"f".repeat(64)]) {
    assert.equal(normalizeTarget(target),target);
  }
  const quote = new URL(quoteURL(object),base);
  assert.deepEqual(readContext(quote.searchParams,"forum"),{target:null,quote:object});
  assert.deepEqual([...quote.searchParams.keys()],["app","quote"]);
});

test("oracle: invalid references, credentials and duplicate scopes fail closed",()=>{
  for (const target of ["",null,"javascript:1","file:///home/user","https://a:b@example.org",
    "https://a\nb","id://test","https:///test","id:","id:"+"x".repeat(1022),object+"#x"])
    assert.throws(()=>normalizeTarget(target));
  for (const value of ["",null,"-a","a/b","Class","a".repeat(33)]) assert.throws(()=>normalizeCategory(value));
  assert.equal(normalizeCategory("class_3-a"),"class_3-a");
  for (const params of ["quote=", "quote="+object+"&thread="+object,"room=a&room=b","target=id:app/irc",
    "target=id:a&target=id:b","app=irc&app=phpbb","thread=a&thread=b"])
    assert.throws(()=>readContext(new URLSearchParams(params),"forum"));
});

test("oracle: all destination, identity and attachment changes break the retry equivalence",()=>{
  const meta = {viewer:"reader",target:"id:app/notes",category:"review",image:object,quote:object};
  const submit = (fields, old)=>postDraft("links","Hello",undefined,old,fields);
  const initial = submit(meta);
  assert.equal(submit({...meta},initial),initial);
  for (const key of Object.keys(meta)) {
    const fields = {...meta,[key]:"another"};
    assert.notEqual(submit(fields,initial).nonce,initial.nonce);
    delete fields[key];
    assert.notEqual(submit(fields,initial).nonce,initial.nonce);
  }
});
