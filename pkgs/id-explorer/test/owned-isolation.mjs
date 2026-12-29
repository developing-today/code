// Run in the staged Chromium player with its actual CSP. The ephemeral key
// authorizes just the catalog-pinned fixture inside this test, never releases.
import assert from "node:assert/strict";

export async function verifyOwnedIsolation(page) {
  const title = "<b>Milk</b>";
  const probe = await page.evaluateHandle(async title => {
    const { runIsolated } = await import("./isolation/sandbox.mjs");
    const { renderChecklist } = await import("./checklist.mjs");
    const { WebWasmApp, computeWasmSha256 } = await import("./runtime.mjs");
    const catalog = await (await fetch("./catalog.json")).json();
    const buildSha256 = catalog.find(entry => entry.id === "checklist").wasmSha256;
    const bytes = new Uint8Array(await (await fetch("./apps/checklist-web.wasm")).arrayBuffer());
    if (await computeWasmSha256(bytes) !== buildSha256) throw Error("untrusted catalog fixture");
    const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const record = JSON.stringify({
      schema: "id.roc.admission/v1", app: "checklist", publisher: "id-ci",
      route: "first-party", buildSha256, approval: buildSha256, expires: Date.now() + 60_000,
      abi: "id.roc-web-wasm/v1", libraries: [],
      priv: { askedFor: [], canAskFor: [], noAdditional: true },
    });
    const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey,
      new TextEncoder().encode(record)));
    const host = { authority: keys.publicKey, status: () => "active",
      budget: { source: "owned-browser-fixture", timeMs: 15000 } };
    const seed = 13n;
    const invoke = async (actions, replay) => {
      const run = await runIsolated({ bytes, seed, record, signature, actions, replay }, host);
      if (!run.ok) throw Error("Checklist isolation failed " + run.reason);
      return run;
    };
    const input = "add m1 " + title;
    const actions = [{ op: "input", text: input, participant: 1 }, { op: "view" },
      { op: "records" }, { op: "snapshot" }];
    const first = await invoke(actions);
    const [view, records, save] = first.results;
    const replay = await invoke(actions, first.events);
    // The existing loader supplies an independent oracle for this owned fixture.
    const reference = await WebWasmApp.instantiate(bytes, seed);
    reference.update(1, input);
    // Render only this worker's records. Capture the real control's command
    // independently of the player below, which has its own unsaved state.
    const surface = document.createElement("dialog");
    surface.id = "isolated-checklist";
    const commands = [];
    let touched = false;
    surface.addEventListener("pointerdown", event => {
      touched = event.isTrusted && event.pointerType === "touch";
    });
    renderChecklist(surface, { records: () => JSON.parse(records) },
      command => commands.push(command), false, "isolated-checklist");
    document.body.append(surface);
    surface.showModal();
    return async () => {
      if (!touched || commands.length !== 1 || commands[0] !== "check m1") throw Error("missing Checklist tap");
      const reload = await invoke([{ op: "restore", text: save }, { op: "snapshot" },
        { op: "touch", text: commands[0], participant: 1 }, { op: "records" }]);
      return {
        buildSha256, metering: first.metering,
        equivalent: reference.view() === view && reference.recordsRaw() === records && reference.snapshot() === save,
        saved: save.length > 0 && reload.results[0] === save,
        replayed: JSON.stringify(replay.results) === JSON.stringify(first.results),
        changed: JSON.parse(reload.results[1]).tasks.some(task =>
          task.id === "m1" && task.text === title && task.done === true),
      };
    };
  }, title);
  const surface = page.locator("#isolated-checklist");
  try {
    const row = surface.locator('.task-row[data-task="m1"]');
    assert.equal(await row.locator(".task-name span").textContent(), title);
    assert.equal(await row.locator("b").count(), 0);
    const toggle = row.getByRole("checkbox");
    assert.equal(await toggle.getAttribute("aria-checked"), "false");
    await toggle.tap();
    const proof = await probe.evaluate(finish => finish());
    assert.ok(proof.equivalent && proof.saved && proof.replayed && proof.changed, JSON.stringify(proof));
    assert.ok(proof.metering.fuel > 0 && proof.metering.memoryBytes > 0);
    console.log("Checklist isolated worker", proof);
  } finally {
    await probe.dispose();
    await surface.evaluate(dialog => { dialog.close(); dialog.remove(); });
  }
}
