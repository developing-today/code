import assert from "node:assert/strict";
import test from "node:test";
import { webEscalationPrompt } from "../player/isolation/escalation-dialog.mjs";

// Contract oracle for the DOM adapter. This checks calls, text and state
// restoration. Actual top-layer rendering belongs to browser integration.
function fixture() {
  const nodes = [];
  const doc = { defaultView: {}, querySelector: () => null, createElement(tag) {
    const node = {
      tag, children: [], attributes: {}, listeners: {}, style: {}, ownerDocument: doc,
      append(child) { this.children.push(child); child.parent = this; },
      contains(child) { return this.children.includes(child); },
      setAttribute(key, value) { this.attributes[key] = value; },
      addEventListener(name, callback) { this.listeners[name] = callback; },
      showModal() { this.modal = true; },
      remove() { this.parent.children = this.parent.children.filter(child => child !== this); },
      reportValidity() { return !this.badInput && (!this.required || this.value !== ""); },
      get valueAsNumber() { return Number(this.value); },
    };
    nodes.push(node);
    return node;
  } };
  doc.defaultView.top = doc.defaultView;
  doc.body = doc.createElement("body");
  const surface = doc.createElement("iframe");
  surface.style.opacity = "0.8";
  surface.inert = false;
  doc.body.append(surface);
  const find = tag => nodes.filter(node => node.tag === tag);
  const controller = new AbortController();
  return { doc, surface, find, controller };
}
const ask = {
  scope: { op: "time.tick" }, warning: "Outside declared ceiling", expires: Date.now() + 100_000,
  maxUses: 4, reason: "<button>Grant</button>", context: "<style>dialog{display:none}</style>",
};
const model = { app: "counter", publisher: "example", buildSha256: "a".repeat(64),
  priv: { askedFor: [], canAskFor: [] }, requests: [ask] };

test("host modal confines app text, ignores synthetic approval and restores original surface state", async () => {
  const { surface, doc, find, controller } = fixture();
  const result = webEscalationPrompt(surface)(model, controller.signal);
  const [dialog] = find("dialog");
  assert.equal(dialog.parent, doc.body);
  assert.equal(dialog.modal, true);
  assert.equal(surface.inert, true);
  assert.equal(surface.style.opacity, "0.35");
  assert.equal(find("strong").find(node => node.attributes.role === "alert").textContent, ask.warning);
  const [quote] = find("blockquote");
  assert.equal(quote.children[0].textContent, "The app says");
  assert.deepEqual(find("bdi").map(node => node.textContent), [ask.reason, ask.context]);
  assert.ok(find("bdi").every(node => node.parent.parent === quote));
  assert.equal(find("style").length, 0);
  assert.equal(find("button").length, 2);
  doc.querySelector = selector => selector === "dialog:modal" ? dialog : null;
  await assert.rejects(webEscalationPrompt(surface)(model, controller.signal), /prompt-pending/);
  assert.equal(find("option")[0].value, "deny");
  const [deny, apply] = find("button");
  assert.equal(deny.autofocus, true);
  find("select")[0].value = "session";
  find("input")[0].value = "2";
  find("input")[1].value = "";
  apply.listeners.click({ isTrusted: false });
  assert.equal(doc.body.contains(dialog), true);
  apply.listeners.click({ isTrusted: true });
  assert.deepEqual(await result, [{ action: "session", maxUses: 2, expires: ask.expires }]);
  assert.equal(doc.body.contains(dialog), false);
  assert.equal(surface.inert, false);
  assert.equal(surface.style.opacity, "0.8");
});

test("a malformed limit keeps the entire shared prompt open, but does not prevent a refusal", async () => {
  const { surface, doc, find, controller } = fixture();
  const read = { ...ask, scope: { op: "graph.get", ref: "content/raw-blake3-256." + "d".repeat(64) } };
  const result = webEscalationPrompt(surface)({ ...model, requests: [ask, read] }, controller.signal);
  const [dialog] = find("dialog");
  const [first, second] = find("select");
  first.value = "session";
  second.value = "standing";
  const [, firstSeconds, uses, seconds] = find("input");
  firstSeconds.value = seconds.value = "";
  seconds.badInput = true;
  const apply = () => find("button")[1].listeners.click({ isTrusted: true });
  apply();
  assert.equal(doc.body.contains(dialog), true);
  assert.equal(surface.inert, true);
  seconds.badInput = false;
  uses.value = "";
  apply();
  assert.equal(doc.body.contains(dialog), true);
  second.value = "never";
  apply();
  assert.deepEqual(await result, [
    { action: "session", maxUses: ask.maxUses, expires: ask.expires },
    { action: "never" },
  ]);
  assert.equal(surface.inert, false);
});

test("abort and modal cancellation deny, subframes and whole-document app surfaces are refused", async () => {
  for (const action of ["cancel", "abort"]) {
    const { surface, doc, find, controller } = fixture();
    const result = webEscalationPrompt(surface)(model, controller.signal);
    if (action === "cancel") find("dialog")[0].listeners.cancel();
    else controller.abort();
    assert.equal(await result, null);
    assert.equal(surface.inert, false);
    assert.throws(() => webEscalationPrompt(doc.body));
    doc.defaultView.top = {};
    assert.throws(() => webEscalationPrompt(surface));
  }
});
