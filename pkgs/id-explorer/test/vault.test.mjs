import test from "node:test";
import assert from "node:assert/strict";
import {
  applyWikilinkCompletion,
  bindDrafts,
  draftShelf,
  filterGraphWikilinkResults,
  findWikilinkQuery,
  indexVault,
  markdownFileName,
  matchesNote,
  rankLocalWikilinkMatches,
  readMarkdown,
  renderVault,
} from "../player/vault.mjs";

test("Roc determines which links count, including aliases and absent targets",()=>{
  // Oracle: the guest's directed edge list, never Markdown parsed by the UI.
  const records = {
    notes:[{name:"Plan",links:["A"]},{name:"A",links:["A","Later"]}],
    backlink_edges:[{from:"Plan",to:"A"},{from:"A",to:"A"},{from:"A",to:"Later"}]
  };
  const content = "---\ntitle: A\n---\n[[A|alias]] &#34; Café";
  const snapshot = {v:"OBS1",notes:[{name:"A",content:"[[Later]]"},{name:"Plan",content}]};
  const {notes,incoming} = indexVault(records,snapshot);
  assert.deepEqual([...incoming.get("A")],["Plan","A"]);
  assert.deepEqual([...incoming.get("Later")],["A"]);
  assert.equal(notes.has("Later"),false);
  assert.equal(notes.get("Plan").content,content);
  assert.ok(matchesNote(notes.get("Plan")," cafe\u0301 "));
  assert.ok(matchesNote(notes.get("Plan"),"plAN"));
  assert.equal(matchesNote(notes.get("Plan"),"later"),false);
  assert.equal(indexVault(records,{...snapshot,v:"other"}),null);
  assert.equal(indexVault(records,{...snapshot,notes:[]}),null);
});

test("a Markdown export is always one file with a bounded safe basename",()=>{
  // Oracle: preserve useful Unicode, remove path delimiters and controls.
  assert.equal(markdownFileName("Café ☕.md"),"Café ☕.md");
  assert.equal(markdownFileName(".."),"Untitled.md");
  for (const name of ["a/b","..\\notes","a\nb.md","🔷".repeat(800),"notes\u202Etxt.exe"]) {
    const file = markdownFileName(name);
    assert.match(file,/\.md$/);
    assert.doesNotMatch(file,/^[. ]|[\u0000-\u001f/\\\u202e]/);
    assert.ok(Buffer.byteLength(file)<=244);
  }
});

function storage() {
  const entries = new Map();
  return {
    get length(){return entries.size;},
    key:i=>[...entries.keys()][i] ?? null,
    getItem:id=>entries.get(id) ?? null,
    setItem:(id,text)=>entries.set(id,text),
    removeItem:id=>entries.delete(id),
  };
}

test("unsaved notes reopen in their own scope, exactly, including duplicate titles",()=>{
  // Oracle: each draft is a separate record, with no text normalization.
  const db = storage();
  const local = draftShelf("local",()=>db);
  const other = draftShelf("local/second",()=>db);
  const notes = Array.from({length:160},(_,i)=>({
    name:["", "Morning", "Café", "__proto__"][i%4],
    content:"\n---\n[[notes]] ✓ ☀️ 📖\n"+i+"  ",
    base:null,
  }));
  for (const n of notes) assert.equal(local.write(n),true);
  assert.equal(other.write({name:"Different",content:"keep",base:null}),true);
  const recovered = draftShelf("local",()=>db).load();
  assert.equal(recovered.warning,"");
  const copies = bindDrafts(recovered.drafts,new Map());
  assert.equal(copies.size,notes.length);
  const projection = list=>list.map(({name,content})=>JSON.stringify([name,content])).sort();
  assert.deepEqual(projection([...copies.values()]),projection(notes));
  assert.equal(local.clear(),true);
  assert.deepEqual(local.load().drafts,[]);
  assert.equal(other.load().drafts[0].content,"keep");
});

test("only one recovered edit can attach to the exact original body",()=>{
  // Oracle: two versions that differ even by a single newline are distinct.
  const base = {name:"Plan",content:"Board train\n"};
  const first = {name:"Plan",content:"Arrive early",base};
  const second = {...first,content:"Walk to station"};
  for (const content of [base.content,base.content.trim(),"",undefined]) {
    const notes = content===undefined ? new Map() : new Map([["Plan",{name:"Plan",content}]]);
    const edits = bindDrafts([first,second],notes);
    assert.equal(edits.size,2);
    assert.deepEqual([...edits.values()],[first,second]);
    assert.equal(edits.get("Plan"),content===base.content?first:undefined);
    assert.equal(notes.get("Plan")?.content,content);
  }
});

test("another tab editing the same draft forks it without losing either revision",()=>{
  // Oracle: each tab sees both text versions after a concurrent edit.
  const db = storage();
  const a = draftShelf("local",()=>db), b = draftShelf("local",()=>db);
  const draft = {name:"Plan",content:"v1",base:null};
  a.write(draft);
  const stale = b.load().drafts[0];
  const newer = b.load().drafts[0];
  draft.content = "from A";
  a.write(draft);
  newer.content = "from B";
  b.write(newer);
  assert.equal(b.remove(stale),true);
  assert.deepEqual(a.load().drafts.map(d=>d.content).sort(),["from A","from B"]);
  assert.equal(a.remove(draft),true);
  assert.deepEqual(b.load().drafts.map(d=>d.content),["from B"]);
});

test("damaged entries and failed writes never replace another recoverable copy",()=>{
  // Oracle: unavailable storage preserves current text and last durable bytes.
  const db = storage(), shelf = draftShelf("test",()=>db);
  const draft = {name:"Read",content:"saved",base:null};
  assert.ok(shelf.write(draft));
  const broken = draft.id+"-broken";
  db.setItem(broken,"not json");
  db.setItem(broken+"-schema",JSON.stringify({name:5}));
  const recovered = shelf.load();
  assert.match(recovered.warning,/damaged/);
  assert.equal(recovered.drafts.length,1);
  db.setItem=()=>{throw new Error("full")};
  draft.content = "live edits";
  assert.equal(shelf.write(draft),false);
  assert.equal(draft.content,"live edits");
  assert.equal(shelf.load().drafts[0].content,"saved");
  assert.equal(db.getItem(broken),"not json");
  const blocked = draftShelf("test",()=>{throw new Error("unavailable")});
  assert.ok(blocked.load().warning);
  assert.equal(blocked.write(draft),false);
  assert.equal(blocked.clear(),false);
  assert.equal(blocked.remove(draft),false);
});

test("Markdown import preserves the original bytes and rejects binary files",async()=>{
  // Oracle: the input bytes round-trip even with a BOM, YAML and CRLFs.
  const original = "\ufeff---\r\nshelf: plans\r\n---\r\n☁️ [[Trip]]\n";
  const file = new File([original],"Field notes.MD");
  assert.deepEqual(await readMarkdown(file),{name:"Field notes",content:original});
  const text = new File([""],"no-extension");
  assert.deepEqual(await readMarkdown(text),{name:"no-extension",content:""});
  for (const bytes of [[0x00],[0xc3,0x28]]) {
    await assert.rejects(readMarkdown(new File([Uint8Array.from(bytes)],"bad.md")),/UTF-8/);
  }
  await assert.rejects(readMarkdown({size:512*1024+1}),/portable save limit/);
});

test("oracle: wikilink autocomplete detects open [[ queries and absorbs existing closing brackets",()=>{
  assert.deepEqual(findWikilinkQuery("See [[Tes",9),{start:4,end:9,query:"Tes"});
  assert.deepEqual(findWikilinkQuery("See [[Tes]] after",9),{start:4,end:11,query:"Tes"});
  assert.equal(findWikilinkQuery("Closed [[Test]] here",20),null);
  assert.equal(findWikilinkQuery("Broken [[line\nnext",18),null);
  assert.equal(findWikilinkQuery("No brackets here",5),null);

  const m = findWikilinkQuery("Plan [[Tr]] next",9);
  assert.deepEqual(applyWikilinkCompletion("Plan [[Tr]] next",m,"Trip"),{value:"Plan [[Trip]] next",cursor:13});
  const open = findWikilinkQuery("Plan [[Tr",9);
  assert.deepEqual(applyWikilinkCompletion("Plan [[Tr",open,"Trip"),{value:"Plan [[Trip]]",cursor:13});
});

test("oracle: local wikilink ranking prioritizes prefix matches and graph filter excludes external code/docs",()=>{
  const notes = new Map([
    ["Notes on trips",{name:"Notes on trips",content:""}],
    ["Trip",{name:"Trip",content:""}],
    ["Trip log",{name:"Trip log",content:""}],
  ]);
  const drafts = new Map([[Symbol(),{name:"Trip draft",content:""}],[Symbol(),{name:"Trip",content:""}]]);
  assert.deepEqual(
    rankLocalWikilinkMatches(notes,drafts,"trip").map(x=>x.label),
    ["Trip","Trip draft","Trip log","Notes on trips"],
  );

  const filtered = filterGraphWikilinkResults([
    {id:"g1",object:{kind:"note",label:"Atlas Note"}},
    {id:"c1",object:{kind:"external_code",label:"main.rs"}},
    {id:"c2",object:{kind:"external_doc",label:"README.md"}},
    {id:"c3",room:"code",object:{kind:"file",label:"app.js"}},
    {id:"g2",object:{kind:"post",label:"Forum Topic"}},
    {id:"g1",object:{kind:"note",label:"Duplicate"}},
  ]);
  assert.deepEqual(filtered.map(x=>x.id),["g1","g2"]);
  assert.deepEqual(filtered.map(x=>x.source),["graph","graph"]);
});

test("regression: clicking .vault-body-links .id-ref-token chips follows both [[...]] and @ref(target=...) without null-match crash", () => {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const prevStorage = globalThis.localStorage;
  const prevLoc = globalThis.location;
  const makeEl = (tag) => {
    const attrs = new Map();
    const listeners = new Map();
    const el = {
      tagName: tag.toUpperCase(),
      className: "",
      textContent: "",
      value: "",
      type: "",
      hidden: false,
      disabled: false,
      selectionStart: 0,
      selectionEnd: 0,
      dataset: {},
      style: {},
      children: [],
      classList: {
        toggle(c, force) {
          const set = new Set(String(el.className || "").split(/\s+/).filter(Boolean));
          const add = force === undefined ? !set.has(c) : Boolean(force);
          if (add) set.add(c); else set.delete(c);
          el.className = [...set].join(" ");
        },
        add(c) { this.toggle(c, true); },
        remove(c) { this.toggle(c, false); },
      },
      get childElementCount() { return this.children.length; },
      get firstChild() { return this.children[0] || null; },
      append(...nodes) {
        for (const n of nodes) {
          if (n == null) continue;
          if (n.tagName === "FRAGMENT") {
            for (const ch of n.children) {
              ch.parentNode = this;
              this.children.push(ch);
            }
            continue;
          }
          const node = typeof n === "string" ? { tagName: "#TEXT", textContent: n, children: [] } : n;
          node.parentNode = this;
          this.children.push(node);
        }
      },
      replaceChildren(...nodes) {
        this.children = [];
        this.append(...nodes);
      },
      remove() {},
      focus() {},
      setSelectionRange() {},
      setAttribute(k, v) { attrs.set(k, String(v)); },
      getAttribute(k) { return attrs.get(k) ?? null; },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, []);
        listeners.get(type).push(fn);
      },
      removeEventListener() {},
      querySelector(sel) { return this.querySelectorAll(sel)[0] || null; },
      querySelectorAll(sel) {
        const out = [];
        const parts = sel.trim().split(/\s+/);
        const matchClass = (node, s) => {
          if (!s.startsWith(".")) return false;
          const cls = s.slice(1);
          return String(node.className || "").split(/\s+/).includes(cls);
        };
        const walk = (node, ancestorMatched) => {
          for (const ch of node.children || []) {
            if (parts.length === 2) {
              const a = ancestorMatched || matchClass(ch, parts[0]);
              if (ancestorMatched && matchClass(ch, parts[1])) out.push(ch);
              walk(ch, a);
            } else {
              if (matchClass(ch, parts[0])) out.push(ch);
              walk(ch, false);
            }
          }
        };
        walk(this, false);
        return out;
      },
      onclick: null,
    };
    return el;
  };
  const doc = {
    createElement: makeEl,
    createDocumentFragment: () => makeEl("fragment"),
    createTextNode: (t) => ({ tagName: "#TEXT", textContent: String(t), children: [] }),
    body: makeEl("body"),
  };
  const navigated = [];
  const win = {
    document: doc,
    open(url) { navigated.push(url); },
    addEventListener() {},
    removeEventListener() {},
  };
  globalThis.document = doc;
  globalThis.window = win;
  globalThis.localStorage = storage();
  globalThis.location = { href: "https://id.test/try/player/?app=vault", origin: "https://id.test" };

  try {
    const surface = makeEl("div");
    const quotedTitle = 'a "quoted" note';
    const selectedInputs = [];
    const records = {
      active_note: "Plan",
      notes: [
        { name: "Plan", links: [] },
        { name: quotedTitle, links: [] },
      ],
      backlink_edges: [],
      events: [],
    };
    const snapshot = {
      v: "OBS1",
      notes: [
        {
          name: "Plan",
          content: 'Check [[issue:ID-42]], @ref(target="page:roadmap", source="docs"), and @ref(target="a \\"quoted\\" note", source="vault") today.',
        },
        {
          name: quotedTitle,
          content: "Quoted target body",
        },
      ],
    };
    const app = {
      records: () => records,
      snapshot: () => JSON.stringify(snapshot),
    };
    const ok = renderVault(surface, app, (msg) => selectedInputs.push(msg), false, "test-vault-chips", {
      onNavigateCrossApp: (cross) => navigated.push(cross.href),
    });
    assert.equal(ok, true);
    const chips = surface.querySelectorAll(".vault-body-links .id-ref-token");
    assert.equal(chips.length, 3, "expected 3 body link chips");
    // Clicking each chip after the regex while-loop ended must not throw TypeError on null m.
    assert.doesNotThrow(() => chips[0].onclick());
    assert.doesNotThrow(() => chips[1].onclick());
    assert.doesNotThrow(() => chips[2].onclick());
    assert.equal(navigated.length, 2);
    assert.match(navigated[0], /app=issue-board&ref=issue%3AID-42/);
    assert.match(navigated[1], /app=workspace-pages&ref=page%3Aroadmap/);
    // Oracle: parseDirectives unescapes \" inside @ref(target=...) so follow() selects the exact note title.
    assert.deepEqual(selectedInputs, [JSON.stringify({ kind: "Select", name: quotedTitle })]);
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
    globalThis.localStorage = prevStorage;
    globalThis.location = prevLoc;
  }
});
