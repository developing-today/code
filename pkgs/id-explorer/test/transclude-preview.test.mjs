import test from "node:test";
import assert from "node:assert/strict";

import {
  digestStr,
  digestStrAsync,
  parseDirectives,
  formatDirective,
  sortArgs,
  canonicalizeTemplateBody,
  buildManifest,
  instantiate,
  editTemplate,
  pinSnapshot,
  reopen,
  isDayRollover,
  checkCycle,
  resolveTransclusions,
  createTranscludeBar,
} from "../player/transclude.mjs";

import {
  extractBracketQuery,
  extractAtRefQuery,
  extractHintTrigger,
  applyHintInsertion,
  mergeHintCandidates,
  attachAutoHints,
} from "../player/auto-hints.mjs";

import {
  normalizePreviewTarget,
  resolvePreviewData,
  createLinkPreview,
} from "../player/link-preview.mjs";

import {
  ATLAS_NOTES_CLI_COMMANDS,
  MEETING_PLANNER_CLI_COMMANDS,
  ATLAS_NOTES_BRIDGE,
  MEETING_PLANNER_BRIDGE,
  NON_ROC_APPS,
  buildDateSelectionEnvelope,
  parseDateSelectionEnvelope,
  getNonRocBridge,
} from "../player/non-roc-bridge.mjs";

// Minimal DOM mock for Node unit tests of DOM helpers.
function createFakeDoc() {
  class FakeElement {
    constructor(tag) {
      this.tagName = tag.toUpperCase();
      this.className = "";
      this.textContent = "";
      this.hidden = false;
      this.value = "";
      this.title = "";
      this.dataset = {};
      this.style = {};
      this.attrs = new Map();
      this.children = [];
      this.parentNode = null;
      this.listeners = new Map();
      this.ownerDocument = doc;
      this.selectionStart = 0;
    }
    get firstChild() {
      return this.children[0] || null;
    }
    setAttribute(k, v) {
      this.attrs.set(k, String(v));
    }
    getAttribute(k) {
      return this.attrs.get(k) ?? null;
    }
    appendChild(child) {
      child.parentNode = this;
      this.children.push(child);
      return child;
    }
    removeChild(child) {
      const idx = this.children.indexOf(child);
      if (idx >= 0) {
        this.children.splice(idx, 1);
        child.parentNode = null;
      }
      return child;
    }
    addEventListener(type, fn) {
      if (!this.listeners.has(type)) this.listeners.set(type, []);
      this.listeners.get(type).push(fn);
    }
    removeEventListener(type, fn) {
      const arr = this.listeners.get(type);
      if (!arr) return;
      const idx = arr.indexOf(fn);
      if (idx >= 0) arr.splice(idx, 1);
    }
    dispatchEvent(ev) {
      const arr = this.listeners.get(ev.type) || [];
      for (const fn of arr) fn(ev);
    }
    click() {
      this.dispatchEvent({ type: "click", preventDefault() {} });
    }
    setSelectionRange(pos) {
      this.selectionStart = pos;
    }
    getBoundingClientRect() {
      return { left: 20, top: 30, bottom: 50, right: 120 };
    }
    queryByClass(cls) {
      const out = [];
      const walk = (el) => {
        if (String(el.className || "").split(/\s+/).includes(cls)) out.push(el);
        for (const c of el.children) walk(c);
      };
      walk(this);
      return out;
    }
  }

  const doc = {
    body: null,
    createElement(tag) {
      return new FakeElement(tag);
    },
  };
  doc.body = new FakeElement("body");
  return doc;
}

// --- transclude.mjs tests ---

test("digestStr matches BLAKE3 golden vectors (parity with Transclude.roc)", async () => {
  assert.equal(
    digestStr(""),
    "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
  );
  assert.equal(
    digestStr("abc"),
    "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85",
  );
  assert.equal(await digestStrAsync("abc"), digestStr("abc"));
});

test("parseDirectives handles @ref, wikilink, embed, escaping, and errors", () => {
  const body =
    'Quote: @ref(target="id.qotd/v1:daily:quote", mode="short", date="2026-12-31") ' +
    "See [[issue:ID-7]] and ![[note:arch]] " +
    'Literal \\@ref(target="x") and \\[[y]]';
  const res = parseDirectives(body);
  assert.equal(res.ok, true);
  assert.equal(res.directives.length, 3);
  assert.equal(res.directives[0].kind, "AtRef");
  assert.equal(res.directives[0].target, "id.qotd/v1:daily:quote");
  assert.equal(
    formatDirective(res.directives[0]),
    '@ref(target="id.qotd/v1:daily:quote", date="2026-12-31", mode="short")',
  );
  assert.equal(res.directives[1].kind, "Wikilink");
  assert.equal(res.directives[1].target, "issue:ID-7");
  assert.equal(res.directives[2].kind, "Embed");
  assert.equal(res.directives[2].target, "note:arch");

  assert.equal(parseDirectives('@ref(target="abc"').error.kind, "UnclosedDirective");
  assert.equal(parseDirectives('@ref(date="2026-12-31")').error.kind, "MissingTarget");
  assert.equal(parseDirectives("@ref(not_a_pair)").error.kind, "MalformedArg");
});

test("buildManifest sorts args canonically and qotd day rollover yields new SHA", () => {
  const tpl = 'Today:\n@ref(target="id.qotd/v1:daily:quote")';
  const refsAB = [
    {
      ref: "id.qotd/v1:daily:quote",
      targetSha: digestStr("quote-day-1"),
      args: [
        { key: "b", value: "2" },
        { key: "a", value: "1" },
      ],
      content: "Quote A",
    },
  ];
  const refsBA = [
    {
      ref: "id.qotd/v1:daily:quote",
      targetSha: digestStr("quote-day-1"),
      args: [
        { key: "a", value: "1" },
        { key: "b", value: "2" },
      ],
      content: "Quote A",
    },
  ];
  const mAB = buildManifest(tpl, "2026-12-31", "v1", refsAB);
  const mBA = buildManifest(tpl, "2026-12-31", "v1", refsBA);
  assert.equal(mAB.instantiationSha, mBA.instantiationSha);
  assert.deepEqual(sortArgs(refsAB[0].args), refsBA[0].args);

  const day1 = instantiate(tpl, "2026-12-31", "v1", refsAB);
  const day2 = reopen(day1, "2027-01-01", [
    {
      ref: "id.qotd/v1:daily:quote",
      targetSha: digestStr("quote-day-2"),
      args: [{ key: "date", value: "2027-01-01" }],
      content: "Quote B",
    },
  ]);
  assert.equal(isDayRollover(day1.manifest.date, day2.manifest.date), true);
  assert.equal(day1.renderedBody, "Today:\nQuote A");
  assert.equal(day2.renderedBody, "Today:\nQuote B");
  assert.notEqual(day1.manifest.instantiationSha, day2.manifest.instantiationSha);
  assert.equal(day1.manifest.templateSha, day2.manifest.templateSha);
});

test("pinSnapshot freezes SHA and body on reopen while editTemplate restores Template mode", () => {
  const tpl = 'Banner: @ref(target="id.qotd/v1:daily:quote")';
  const live = instantiate(tpl, "2026-12-31", "v1", [
    {
      ref: "id.qotd/v1:daily:quote",
      targetSha: "deadbeef1234",
      args: [{ key: "date", value: "2026-12-31" }],
      content: "Original",
    },
  ]);
  const pinned = pinSnapshot(live);
  assert.equal(pinned.mode, "Pinned");
  assert.ok(pinned.sourceBody.includes('sha="deadbeef1234"'));

  const reopened = reopen(pinned, "2027-01-01", [
    {
      ref: "id.qotd/v1:daily:quote",
      targetSha: "newsha999",
      args: [],
      content: "Updated",
    },
  ]);
  assert.equal(reopened.renderedBody, "Banner: Original");
  assert.equal(reopened.manifest.instantiationSha, pinned.manifest.instantiationSha);

  const edited = editTemplate(pinned, 'New Banner: @ref(target="id.qotd/v1:daily:quote")');
  assert.equal(edited.mode, "Template");
  assert.equal(edited.renderedBody, "New Banner: Original");
  assert.notEqual(edited.manifest.templateSha, pinned.manifest.templateSha);
});

test("checkCycle and resolveTransclusions enforce cycle and maxDepth limits", () => {
  assert.equal(checkCycle("note:c", ["note:a", "note:b"], 2, 4).ok, true);
  assert.equal(checkCycle("note:a", ["note:a", "note:b"], 2, 4).error.kind, "CycleDetected");
  assert.equal(checkCycle("note:c", ["note:a"], 5, 4).error.kind, "MaxDepthExceeded");

  const cyclic = resolveTransclusions("![[note:a]]", (d) => {
    if (d.target === "note:a") return { content: "![[note:b]]" };
    if (d.target === "note:b") return { content: "![[note:a]]" };
    return null;
  });
  assert.equal(cyclic.ok, false);
  assert.equal(cyclic.error.kind, "CycleDetected");
});

test("canonicalizeTemplateBody and resolveTransclusions produce identical SHAs for reordered @ref named args while preserving prose verbatim", () => {
  const prose = 'Prose b="2", a="1" and escaped \\@ref(target="qotd", b="2", a="1"): ';
  const bodyAB = `${prose}@ref(target="qotd", a="1", b="2")`;
  const bodyBA = `${prose}@ref(target="qotd", b="2", a="1")`;

  assert.equal(canonicalizeTemplateBody(bodyAB), canonicalizeTemplateBody(bodyBA));
  assert.equal(
    canonicalizeTemplateBody(bodyBA),
    `${prose}@ref(target="qotd", a="1", b="2")`,
  );

  const resolver = () => ({ content: "ok", targetSha: "sha_qotd" });
  const rAB = resolveTransclusions(bodyAB, resolver, { date: "2026-12-31" });
  const rBA = resolveTransclusions(bodyBA, resolver, { date: "2026-12-31" });
  assert.equal(rAB.ok, true);
  assert.equal(rBA.ok, true);
  assert.equal(rAB.snapshot.manifest.templateSha, rBA.snapshot.manifest.templateSha);
  assert.equal(rAB.snapshot.manifest.instantiationSha, rBA.snapshot.manifest.instantiationSha);
  assert.equal(rAB.snapshot.renderedBody, rBA.snapshot.renderedBody);

  // Also verify buildManifest directly with reordered args in templateBody.
  const mAB = buildManifest(bodyAB, "2026-12-31", "v1", []);
  const mBA = buildManifest(bodyBA, "2026-12-31", "v1", []);
  assert.equal(mAB.templateSha, mBA.templateSha);
  assert.equal(mAB.instantiationSha, mBA.instantiationSha);
});

test("resolveTransclusions preserves duplicate targets with different args distinctly", () => {
  const body = '@ref(target="x", a="2") and @ref(target="x", a="1")';
  const res = resolveTransclusions(
    body,
    (d) => {
      const a = d.args.find((arg) => arg.key === "a")?.value ?? "";
      return { content: `X(${a})`, targetSha: `sha_x_${a}` };
    },
    { date: "2026-12-31" },
  );
  assert.equal(res.ok, true);
  assert.equal(res.snapshot.renderedBody, "X(2) and X(1)");
  assert.equal(res.snapshot.manifest.resolvedRefs.length, 2);
  assert.deepEqual(
    res.snapshot.manifest.resolvedRefs.map((r) => ({ ref: r.ref, targetSha: r.targetSha, args: r.args })),
    [
      { ref: "x", targetSha: "sha_x_1", args: [{ key: "a", value: "1" }] },
      { ref: "x", targetSha: "sha_x_2", args: [{ key: "a", value: "2" }] },
    ],
  );
});

test("pinSnapshot, instantiate, and editTemplate keep duplicate targets with different args distinct", () => {
  const dupBody =
    'D1: @ref(target="qotd", date="2026-12-31") | D2: @ref(target="qotd", date="2027-01-01")';
  const res = resolveTransclusions(
    dupBody,
    (d) => {
      const dateArg = d.args.find((a) => a.key === "date")?.value ?? "";
      return { content: `Q(${dateArg})`, targetSha: `sha_${dateArg}` };
    },
    { date: "2026-12-31" },
  );
  assert.equal(res.ok, true);

  const pinned = pinSnapshot(res.snapshot);
  assert.equal(pinned.mode, "Pinned");
  assert.equal(
    pinned.sourceBody,
    'D1: @ref(target="qotd", date="2026-12-31", sha="sha_2026-12-31") | D2: @ref(target="qotd", date="2027-01-01", sha="sha_2027-01-01")',
  );

  const inst = instantiate(dupBody, "2026-12-31", "v1", [
    {
      ref: "qotd",
      targetSha: "sha_2027-01-01",
      args: [{ key: "date", value: "2027-01-01" }],
      content: "Q(2027-01-01)",
    },
    {
      ref: "qotd",
      targetSha: "sha_2026-12-31",
      args: [{ key: "date", value: "2026-12-31" }],
      content: "Q(2026-12-31)",
    },
  ]);
  assert.equal(inst.renderedBody, "D1: Q(2026-12-31) | D2: Q(2027-01-01)");

  const edited = editTemplate(res.snapshot, dupBody);
  assert.equal(edited.mode, "Template");
  assert.equal(edited.renderedBody, "D1: Q(2026-12-31) | D2: Q(2027-01-01)");
});

test("instantiate and pinSnapshot preserve escaped @ref literal before identical live @ref", () => {
  const escBody = 'Lit: \\@ref(target="qotd", a="1") | Live: @ref(target="qotd", a="1")';
  const inst = instantiate(escBody, "2026-12-31", "v1", [
    {
      ref: "qotd",
      targetSha: "sha_q",
      args: [{ key: "a", value: "1" }],
      content: "LIVE_VAL",
    },
  ]);
  assert.equal(inst.renderedBody, 'Lit: \\@ref(target="qotd", a="1") | Live: LIVE_VAL');

  const pinned = pinSnapshot(inst);
  assert.equal(
    pinned.sourceBody,
    'Lit: \\@ref(target="qotd", a="1") | Live: @ref(target="qotd", a="1", sha="sha_q")',
  );
});

test("resolveTransclusions does not let empty d.args shadow entry.args", () => {
  const resEmbed = resolveTransclusions(
    "![[id.qotd/v1:daily:quote]]",
    () => ({
      content: "Daily Quote",
      targetSha: "sha_quote",
      args: [
        { key: "date", value: "2026-12-31" },
        { key: "mode", value: "short" },
      ],
    }),
    { date: "2026-12-31" },
  );
  assert.equal(resEmbed.ok, true);
  assert.equal(resEmbed.snapshot.manifest.resolvedRefs.length, 1);
  assert.deepEqual(resEmbed.snapshot.manifest.resolvedRefs[0].args, [
    { key: "date", value: "2026-12-31" },
    { key: "mode", value: "short" },
  ]);

  const resBareAtRef = resolveTransclusions(
    '@ref(target="id.qotd/v1:daily:quote")',
    () => ({
      content: "Daily Quote",
      targetSha: "sha_quote",
      args: [{ key: "date", value: "2026-12-31" }],
    }),
    { date: "2026-12-31" },
  );
  assert.equal(resBareAtRef.ok, true);
  assert.deepEqual(resBareAtRef.snapshot.manifest.resolvedRefs[0].args, [
    { key: "date", value: "2026-12-31" },
  ]);
});

test("createTranscludeBar renders badge, SHA chip, rollover, and mode buttons", () => {
  const doc = createFakeDoc();
  let chosen = null;
  const bar = createTranscludeBar({
    doc,
    mode: "Template",
    instantiationSha: "0123456789abcdef",
    dayRollover: true,
    date: "2026-12-31",
    onModeChange: (m) => {
      chosen = m;
    },
  });
  assert.equal(bar.dataset.mode, "Template");
  assert.equal(bar.queryByClass("id-tc-badge")[0].textContent, "Template");
  assert.equal(bar.queryByClass("id-tc-sha")[0].textContent, "sha:01234567");
  assert.equal(bar.queryByClass("id-tc-rollover").length, 1);

  bar.queryByClass("id-tc-btn-pin")[0].click();
  assert.equal(chosen, "Pinned");
});

// --- auto-hints.mjs @ref( + async merge tests ---

test("extractAtRefQuery, extractHintTrigger, and applyHintInsertion support @ref(", () => {
  const text = 'Top: @ref(target="iss';
  const q = extractAtRefQuery(text, text.length);
  assert.deepEqual(q, {
    start: 5,
    end: text.length,
    prefix: "iss",
    kind: "any",
    mode: "atref",
    hasTargetKey: true,
  });
  assert.equal(extractBracketQuery("[[closed]]", 10), null);
  assert.equal(extractHintTrigger("See [[note:a and @ref(iss", 25).mode, "atref");
  assert.equal(extractHintTrigger("See @ref(done) and [[iss", 24).mode, "wikilink");

  const inserted = applyHintInsertion(text, q.start, q.end, "issue:ID-7", "atref");
  assert.equal(inserted.value, 'Top: @ref(target="issue:ID-7")');

  const merged = mergeHintCandidates(
    [{ ref: "note:local", label: "Local", source: "graph" }],
    [
      { ref: "note:local", label: "Local Cached", source: "cache" },
      { ref: "issue:ID-7", label: "Issue 7", source: "board" },
    ],
    "",
  );
  assert.deepEqual(
    merged.map((m) => [m.ref, m.source]),
    [
      ["note:local", "cache"],
      ["issue:ID-7", "board"],
    ],
  );
});

test("attachAutoHints merges async remote hints and supports @ref( popup insertion", async () => {
  const doc = createFakeDoc();
  const wrapper = doc.createElement("div");
  const input = doc.createElement("input");
  wrapper.appendChild(input);

  let selected = null;
  const ctrl = attachAutoHints(input, {
    fetchHints: () => [{ ref: "note:arch", label: "Arch", source: "graph" }],
    fetchRemoteHints: async () => [{ ref: "issue:ID-9", label: "Issue 9", source: "cache" }],
    onSelect: (item) => {
      selected = item;
    },
  });

  input.value = "@ref(";
  input.selectionStart = 5;
  await ctrl.refresh();
  const popup = wrapper.queryByClass("id-autohints-popup")[0];
  assert.equal(popup.hidden, false);
  assert.equal(popup.dataset.mode, "atref");
  assert.equal(popup.queryByClass("id-ah-row").length, 2);
  assert.equal(
    popup.queryByClass("id-ah-ref")[0].textContent,
    '@ref(target="issue:ID-9")',
  );

  input.dispatchEvent({ type: "keydown", key: "Enter", preventDefault() {} });
  assert.equal(input.value, '@ref(target="issue:ID-9")');
  assert.equal(selected.ref, "issue:ID-9");
  ctrl.destroy();
});

// --- link-preview.mjs tests ---

test("normalizePreviewTarget and resolvePreviewData work with local records and offline fallback", async () => {
  assert.deepEqual(normalizePreviewTarget('@ref(target="note:arch", sha="abc123")'), {
    ref: "note:arch",
    kind: "note",
    targetSha: "abc123",
    args: [{ key: "sha", value: "abc123" }],
  });

  const localHit = await resolvePreviewData("[[note:arch]]", {
    localRecords: {
      notes: [{ id: "arch", title: "Architecture", content: "Graph-backed Zettel note." }],
    },
    offline: true,
  });
  assert.equal(localHit.title, "Architecture");
  assert.equal(localHit.kind, "note");
  assert.equal(localHit.offline, false);

  const fallback = await resolvePreviewData("[[issue:MISSING-1]]", { offline: true });
  assert.equal(fallback.ref, "issue:MISSING-1");
  assert.equal(fallback.offline, true);
  assert.equal(fallback.source, "offline");
});

test("createLinkPreview renders title, kind, snippet, SHA chip, and action buttons", async () => {
  const doc = createFakeDoc();
  let opened = null;
  let pinned = null;
  let graphed = null;
  const preview = createLinkPreview({
    doc,
    container: doc.body,
    localRecords: {
      issues: [{ id: "ID-42", title: "Fix nets", summary: "Solid FieldC nets", sha: "abcdef123456" }],
    },
    offline: true,
    onOpen: (d) => { opened = d; },
    onPin: (d) => { pinned = d; },
    onInspectGraph: (d) => { graphed = d; },
  });

  const anchor = doc.createElement("button");
  await preview.show(anchor, "[[issue:ID-42]]");
  assert.equal(preview.el.hidden, false);
  assert.equal(preview.el.queryByClass("id-lp-title")[0].textContent, "Fix nets");
  assert.equal(preview.el.queryByClass("id-lp-kind")[0].textContent, "issue");
  assert.equal(preview.el.queryByClass("id-lp-sha")[0].textContent, "sha:abcdef12");

  preview.el.queryByClass("id-lp-open")[0].click();
  assert.equal(opened.ref, "issue:ID-42");

  await preview.show(anchor, "[[issue:ID-42]]");
  preview.el.queryByClass("id-lp-pin")[0].click();
  assert.equal(pinned.ref, "issue:ID-42");

  await preview.show(anchor, "[[issue:ID-42]]");
  preview.el.queryByClass("id-lp-graph")[0].click();
  assert.equal(graphed.ref, "issue:ID-42");
  preview.destroy();
});

// --- non-roc-bridge.mjs tests ---

test("non-roc-bridge exposes exact atlas-notes (34 cmds) and meeting-planner (8 cmds) contracts", () => {
  assert.equal(NON_ROC_APPS.length, 2);
  assert.equal(ATLAS_NOTES_CLI_COMMANDS.length, 34);
  assert.equal(MEETING_PLANNER_CLI_COMMANDS.length, 8);
  assert.equal(getNonRocBridge("atlas-notes"), ATLAS_NOTES_BRIDGE);
  assert.equal(getNonRocBridge("meeting-planner"), MEETING_PLANNER_BRIDGE);
  assert.equal(getNonRocBridge("unknown"), null);

  assert.equal(ATLAS_NOTES_BRIDGE.httpRoute, "/atlas-notes");
  assert.equal(ATLAS_NOTES_BRIDGE.hasCommand("cite"), true);
  assert.equal(ATLAS_NOTES_BRIDGE.hasCommand("graph"), true);
  assert.equal(
    ATLAS_NOTES_BRIDGE.buildUrl("search", { q: "graph" }),
    "/atlas-notes/search?q=graph",
  );
  assert.equal(
    ATLAS_NOTES_BRIDGE.toCitation({ id: "doc-1" }),
    '@ref(target="atlas-note:doc-1", source="atlas-notes")',
  );

  const env = buildDateSelectionEnvelope({
    selectedDate: "2027-01-15",
    timeZone: "America/Los_Angeles",
    windowStart: "10:00",
    windowEnd: "12:00",
    participants: ["alice", "bob"],
    noteRef: "note:planning",
  });
  const parsed = parseDateSelectionEnvelope(JSON.stringify(env));
  assert.equal(parsed.ok, true);
  assert.deepEqual(parsed.envelope, env);
  assert.equal(parseDateSelectionEnvelope('{"v":"bad"}').ok, false);
  assert.throws(() => buildDateSelectionEnvelope({ selectedDate: "not-a-date" }));
  assert.throws(() => buildDateSelectionEnvelope({ selectedDate: "2026-99-99" }));
  assert.throws(() => buildDateSelectionEnvelope({ selectedDate: "2026-02-30" }));
  assert.equal(
    parseDateSelectionEnvelope(JSON.stringify({ v: "json-date-selection/v1", selected_date: "2026-99-99" })).ok,
    false,
  );
  assert.equal(
    ATLAS_NOTES_BRIDGE.toCitation({ ref: "atlas-note:foo" }),
    '@ref(target="atlas-note:foo", source="atlas-notes")',
  );
  assert.equal(
    ATLAS_NOTES_BRIDGE.toCitation({ id: 'foo", x="1' }),
    '@ref(target="atlas-note:foo\\", x=\\"1", source="atlas-notes")',
  );
});
