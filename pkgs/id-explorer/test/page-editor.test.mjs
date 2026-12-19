import test from "node:test";
import assert from "node:assert/strict";
import {EditorState} from "prosemirror-state";
import {collab, getVersion, sendableSteps} from "prosemirror-collab";
import {emptyDoc, schema, validateDoc, validLink} from "../pages/schema.mjs";
import {MAX_STEP_BYTES, mapSelection, outbound, receive, sizeOf} from "../pages/collaboration.mjs";

const paragraph = (...content) => ({type:"doc", content:[{type:"paragraph", content}]});
const text = (value, marks = []) => ({type:"text", text:value, marks});
const a = "a".repeat(32), b = "b".repeat(32);
const start = (clientID, value = emptyDoc) => EditorState.create({
  doc:validateDoc(value), plugins:[collab({version:0, clientID})],
});
const write = (state, value, pos = state.doc.content.size - 1) => state.apply(state.tr.insertText(value, pos));

test("pages preserve supported marks, lists and raster images through JSON", () => {
  const src = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";
  const doc = validateDoc({type:"doc", content:[
    {type:"heading", attrs:{level:2}, content:[text("Title")]},
    {type:"ordered_list", attrs:{order:4}, content:[{type:"list_item",content:[
      {type:"paragraph",content:[text("Hello", [{type:"strong"}]), {type:"image",attrs:{src, alt:"Dot"}}]},
    ]}]},
    {type:"paragraph",content:[text("ID", [{type:"link", attrs:{href:"/try/pages/"}}])]},
  ]});
  assert.ok(validateDoc(doc.toJSON()).eq(doc));
  assert.equal(validateDoc(doc), doc);
  assert.equal(doc.child(1).attrs.order, 4);
  assert.equal(doc.child(1).firstChild.firstChild.lastChild.attrs.src, src);
});

test("pages reject untrusted markup, URL schemes, forged attrs and deep trees", () => {
  assert.ok(validLink("https://example.com/page?a=b#part"));
  for (const href of ["javascript:alert(1)", "//evil.test/", "/try/../admin", "https://me@evil.test/",
      "data:text/html,Bad", ["img", {src:"/try/"}]]) {
    assert.equal(validLink(href), false);
    assert.throws(() => validateDoc(paragraph(text("bad", [{type:"link", attrs:{href}}]))));
  }
  for (const src of ["https://example.com/a.png", "data:image/png;base64,AAAA",
      "data:image/svg+xml;base64,PHN2Zy8+", ["img", {src:"/try/"}]]) {
    assert.throws(() => validateDoc(paragraph({type:"image", attrs:{src}})));
  }
  for (const child of [{type:"html", html:"<script>"}, {type:"constructor"},
      text(1), {type:"text",text:"xxx",attrs:{onclick:"bad"}},
      {type:"heading", attrs:{level:7}}, text("x", [{type:"em", attrs:{style:"bad"}}])]) {
    assert.throws(() => validateDoc(paragraph(child)));
  }
  let child = {type:"paragraph"};
  for (let i=0; i<50; i++) child = {type:"blockquote", content:[child]};
  assert.throws(() => validateDoc({type:"doc",content:[child]}));
  const bogus = schema.node("doc", null, [schema.node("heading", {level:20})]);
  assert.throws(() => validateDoc(bogus));
});

test("step batch count and UTF-8 byte limits hold, with additional edits pending after ACK", () => {
  let state = start(a);
  for (let i=0; i<54; i++) state = write(state, "x");
  const steps = outbound(state);
  assert.equal(steps.length, 48);
  const {next} = receive(state, {steps,clients:steps.map(() => a),version:48,more:false}, a);
  assert.equal(getVersion(next), 48);
  assert.equal(outbound(next).length, 6);
  const big = "界".repeat(100000);
  const batch = outbound(write(write(start(a), big), big));
  assert.equal(batch.length, 1);
  assert.ok(sizeOf(batch) <= MAX_STEP_BYTES);
  assert.throws(() => outbound(write(start(a), big + big)));
});

test("concurrent writers converge, rebase cursor offsets and acknowledge duplicate delivery once", () => {
  const draftA = write(start(a), "A");
  const draftB = write(start(b), "B");
  const first = {steps:outbound(draftA), clients:[a], version:1, more:false};
  const rebasedB = receive(draftB, first, b);
  assert.equal(rebasedB.next.doc.textContent, "AB");
  assert.equal(outbound(rebasedB.next).length, 1);
  const local = sendableSteps(rebasedB.next).steps;
  assert.deepEqual(mapSelection({anchor:1,head:1,version:0}, rebasedB.next, rebasedB.maps, local), {anchor:3, head:3});
  assert.equal(mapSelection({anchor:1,head:1,version:0}, rebasedB.next, [], local), null);
  assert.equal(mapSelection({anchor:null,head:null,version:1}, rebasedB.next, [], local), null);
  const second = {steps:outbound(rebasedB.next), clients:[b], version:2, more:false};
  const savedB = receive(rebasedB.next, second, b);
  // A timed out, so the server echoes A's accepted step before B's new edit.
  const savedA = receive(draftA, {steps:[...first.steps, ...second.steps], clients:[a,b], version:2, more:false}, a);
  assert.ok(savedA.next.doc.eq(savedB.next.doc));
  assert.equal(savedA.next.doc.textContent, "AB");
  assert.deepEqual(outbound(savedA.next), []);
  assert.deepEqual(outbound(savedB.next), []);
  const partial = receive(draftA, {...first, version:2, more:true}, a);
  assert.equal(getVersion(partial.next), 1);
  assert.ok(receive(partial.next, second, a).next.doc.eq(savedA.next.doc));
  assert.throws(() => receive(draftA, {...first, version:2}, a));
});

test("oracle: Pages [[ and ![[ autocomplete query parsing, local ranking, graph-only filtering, and completion", async () => {
  const {
    applyWikilinkCompletion,
    filterGraphWikilinkResults,
    findWikilinkQuery,
    rankLocalPageTitles,
  } = await import("../pages/editor.mjs");

  const match = findWikilinkQuery("See [[Squir", 11);
  assert.deepEqual(match, { start: 4, end: 11, query: "Squir", embed: false });
  const embedMatch = findWikilinkQuery("Embed ![[abc", 12);
  assert.deepEqual(embedMatch, { start: 6, end: 12, query: "abc", embed: true });
  assert.equal(findWikilinkQuery("Closed [[note]] here", 20), null);
  assert.equal(findWikilinkQuery("Line1 [[note\nLine2", 18), null);

  const local = rankLocalPageTitles([
    { id: "p1", title: "Field Notes" },
    { id: "p2", title: "Squirrel" },
    { id: "p3", title: "Squirrel Cache" },
  ], "squir", 8);
  assert.deepEqual(local.map(x => x.label), ["Squirrel", "Squirrel Cache"]);

  const graphId = "content/raw-blake3-256." + "a".repeat(64);
  const filtered = filterGraphWikilinkResults([
    { id: graphId, object: { kind: "file", label: "Graph Note" }, room: "forum" },
    { id: "id:code", object: { kind: "external_code", label: "Code Blob" } },
    { id: "id:doc", object: { kind: "external_doc", label: "Doc Blob" } },
    { id: "id:pack", object: { kind: "pack", label: "Pack" } },
    { id: "id:rcode", object: { kind: "file", label: "Code Room" }, room: "code" },
  ], 8);
  assert.deepEqual(filtered.map(x => x.id), [graphId]);

  const applied = applyWikilinkCompletion("See [[Squir", match, graphId);
  assert.equal(applied.value, `See [[${graphId}]]`);
  assert.equal(applied.cursor, applied.value.length);
  const appliedEmbed = applyWikilinkCompletion("Embed ![[abc", embedMatch, graphId);
  assert.equal(appliedEmbed.value, `Embed ![[${graphId}]]`);
});

test("oracle: Atlas embed parsing and rendering handle id.atlas-quote.v1 and ![[graph-id]] with zero XSS", async () => {
  const {
    extractAtlasEmbedsFromDoc,
    parseAtlasEmbed,
    renderAtlasEmbedHTML,
  } = await import("../pages/editor.mjs");

  const graphId = "content/raw-blake3-256." + "b".repeat(64);
  const quoteJson = JSON.stringify({
    format: "id.atlas-quote.v1",
    source: { source_id: graphId, revision_id: "r2" },
    provenance_id: "pub-1",
    sha256: "c".repeat(64),
    selector: {
      type: "TextQuoteSelector",
      exact: "<script>alert('xss')</script>",
      prefix: "<b>pre</b> ",
      suffix: " <i>suf</i>",
    },
  });
  const parsedQuote = parseAtlasEmbed(quoteJson);
  assert.equal(parsedQuote.kind, "atlas-quote");
  assert.equal(parsedQuote.sourceId, graphId);
  assert.equal(parsedQuote.revisionId, "r2");
  const quoteHtml = renderAtlasEmbedHTML(parsedQuote);
  assert.ok(!quoteHtml.includes("<script>"));
  assert.ok(quoteHtml.includes("&lt;script&gt;alert(&#39;xss&#39;)&lt;/script&gt;"));
  assert.ok(quoteHtml.includes(`/try/graph/?id=${encodeURIComponent(graphId)}`));

  const parsedTransclusion = parseAtlasEmbed(`![[${graphId}]]`);
  assert.deepEqual(parsedTransclusion, { kind: "transclusion", ref: graphId });
  const offlineHtml = renderAtlasEmbedHTML(parsedTransclusion, null);
  assert.ok(offlineHtml.includes("unavailable offline"));
  assert.equal(parseAtlasEmbed("![[<script>bad</script>]]"), null);

  const liveHtml = renderAtlasEmbedHTML(parsedTransclusion, { text: "<img src=x onerror=alert(1)>" });
  assert.ok(!liveHtml.includes("<img "));
  assert.ok(liveHtml.includes("&lt;img src=x onerror=alert(1)&gt;"));

  const docJson = {
    type: "doc",
    content: [
      { type: "paragraph", content: [{ type: "text", text: `Look at ![[${graphId}]]` }] },
      { type: "code_block", content: [{ type: "text", text: quoteJson }] },
    ],
  };
  assert.equal(extractAtlasEmbedsFromDoc(docJson).length, 2);
});
