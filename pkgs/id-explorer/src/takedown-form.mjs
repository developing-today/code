// #32552. Trusted, isolated top-level host only. Neither path is mounted
// on the public Worker. A host supplies the active principal and signer.
import { contactRecord, validateCopyright } from "./takedown-copyright.mjs";
import { categories, maxEvidence, maxTargets, validateTakedownRequest } from "./takedown-request.mjs";

export const formPaths = Object.freeze({ filing: "/takedown", official: "/dmca" });

function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

export function takedownForm(path) {
  const dedicated = path === formPaths.official;
  check(dedicated || path === formPaths.filing);
  return `<form method="dialog" autocomplete="off" aria-labelledby="intake-title">
    <h1 id="intake-title">${dedicated ? "File a DMCA claim" : "Report abuse"}</h1>
    <p>Sign in with your ID account to submit a private report for review.</p>
    ${dedicated ? '<input type="hidden" name="track" value="official">' :
      `<label>Report type<select name="track">
        <option value="general">General takedown</option>
        <option value="regular">Copyright report</option>
        <option value="official">Official DMCA claim</option>
      </select></label>`}
    <fieldset><legend>What happened?</legend>
      <label>Category<select name="type">
        ${Object.entries(categories).map(([type, text]) =>
          '<option value="' + type + '"' + (dedicated && type === "T2" ? " selected" : "") + ">" + text + "</option>").join("")}
      </select></label>
      <label>Reason<textarea name="reason" rows="4" maxlength="2048" required></textarea></label>
    </fieldset>
    <section data-targets>
      <h2>What should we review?</h2>
      <p>Choose the narrowest scope for each target. You can include up to ${maxTargets}.</p>
      <fieldset><legend>Target 1</legend>
        <label>Scope<select name="scope">
          <option value="object">Object</option><option value="binding">Binding</option>
          <option value="name">Name</option><option value="namespace-resolution">Namespace resolution</option>
        </select></label>
        <label>Exact target hash<input name="target" spellcheck="false"></label>
        <label>Namespace ID, if applicable<input name="namespace" spellcheck="false"></label>
      </fieldset>
      <button type="button" disabled>Add target</button>
    </section>
    <section data-evidence>
      <h2>Evidence</h2>
      <p>For misattribution, include a first publication or provenance record.
        Include up to ${maxEvidence} records in total, including claim and ownership evidence.</p>
      <fieldset><legend>Record 1</legend>
        <label>Evidence type<select name="kind">
          <option value="first-publish">First publication</option>
          <option value="provenance">Provenance</option><option value="support">Supporting record</option>
        </select></label>
        <label>Evidence record ID<input name="evidence" spellcheck="false"></label>
      </fieldset>
      <button type="button" disabled>Add evidence</button>
    </section>
    <fieldset data-official${dedicated ? "" : " hidden disabled"}><legend>Official DMCA claim</legend>
      <p>Give the exact object hash above or a claim record that identifies the target.
        Ownership evidence is required in both cases.</p>
      <label>Real name<input name="realName" required maxlength="256"></label>
      <label>Postal address<textarea name="address" required maxlength="2048"></textarea></label>
      <label>Claim evidence ID<input name="claim" spellcheck="false"></label>
      <label>Ownership evidence ID<input name="ownership" spellcheck="false" required></label>
      <p>Contact details are restricted to authorized copyright reviewers. Keep them out of your reason.</p>
    </fieldset>
    <button disabled>Review report</button><p role="status" aria-live="polite"></p>
  </form>`;
}

export async function formPacket(path, fields, host) {
  function values(name, limit) {
    const items = fields.getAll(name);
    check(items.length <= limit);
    return items.map(value => {
      check(typeof value === "string");
      return value.replace(/\r\n?/g, "\n").trim();
    });
  }
  const read = name => values(name, 1)[0] ?? "";
  const kind = read("track");
  check(["general", "regular", "official"].includes(kind) &&
    (path === formPaths.filing || (path === formPaths.official && kind === "official")));
  const { actor, namespace, era } = host.principal();
  const nonce = crypto.randomUUID();
  const contact = kind === "official" ? { realName: read("realName"), address: read("address") } : null;
  const claim = read("claim") || null, ownership = read("ownership") || null;
  const records = values("evidence", maxEvidence), kinds = values("kind", maxEvidence);
  check(records.length === kinds.length || !records.length && kinds.length <= 1);
  const evidence = records.length === 1 && !records[0] ? [] :
    records.map((id, i) => ({ kind: kinds[i], id }));
  for (const id of [claim, ownership]) if (id) evidence.push({ kind: "support", id });
  const type = read("type"), reason = read("reason");
  const ids = values("target", maxTargets), scopes = values("scope", maxTargets);
  const namespaces = values("namespace", maxTargets);
  // One blank row is the dedicated claim lookup. Never mix an implied
  // target with a partially filled or misaligned set of exact targets.
  let targets;
  if (ids.length <= 1 && !ids[0]) {
    check(kind === "official" && claim && scopes.length <= 1 &&
      namespaces.length <= 1 && !namespaces[0]);
    targets = [structuredClone(await host.resolveClaim(actor, claim))];
  } else {
    check(scopes.length === ids.length &&
      (namespaces.length === ids.length || ids.length === 1 && !namespaces.length));
    targets = ids.map((id, i) => ({ scope: scopes[i], id, namespace: namespaces[i] || null }));
  }
  const data = { type, targets, reason, evidence };
  if (kind !== "general") data.copyright = { claim, contact: contact ?
    contactRecord(actor, nonce, contact).commitment : null, kind, ownership };
  const event = { schema: "id.namespace.control/v1", actor, namespace, era,
    operation: "request-takedown", nonce, at: Date.now(), data };
  validateTakedownRequest(event);
  check(type !== "T2" || evidence.some(ref => ["provenance", "first-publish"].includes(ref.kind)));
  validateCopyright(event, contact);
  const active = host.principal();
  check(active.actor === actor && active.namespace === namespace && active.era === era);
  return { signed: await host.sign(event), contact };
}

// Resolve any claim before asking the filer to sign. Render only plain text,
// and never put the separate contact record in the confirmation or URL.
function confirmReport(form, event, signal) {
  const dialog = document.createElement("dialog");
  dialog.setAttribute("aria-labelledby", "confirm-title");
  dialog.innerHTML = `<h2 id="confirm-title" tabindex="-1" autofocus>Confirm private report</h2>
    <p class="track"></p><p class="category"></p><p class="report-text"></p>
    <h3>Targets</h3><ol class="targets"></ol>
    <h3>Evidence</h3><ol class="evidence"></ol>
    <div class="actions"><button type="button">Cancel</button>
    <button type="button" class="accent">Sign and file</button></div>`;
  const { targets, evidence, type, reason, copyright } = event.data;
  dialog.querySelector(".track").textContent = copyright?.kind === "official" ?
    "Official DMCA claim" : copyright ? "Copyright report" : "General takedown";
  dialog.querySelector(".category").textContent = categories[type];
  dialog.querySelector(".report-text").textContent = reason;
  function item(section, parts) {
    const entry = document.createElement("li");
    entry.className = "hash";
    entry.textContent = parts.filter(Boolean).join(" · ");
    dialog.querySelector(section).append(entry);
  }
  for (const target of targets) item(".targets", [target.scope, target.id, target.namespace]);
  for (const ref of evidence) {
    const label = ref.id === copyright?.ownership ? "Ownership" : ref.id === copyright?.claim ? "Claim" : ref.kind;
    item(".evidence", [label, ref.id]);
  }
  if (!evidence.length) item(".evidence", ["Signed statement only"]);
  form.after(dialog);
  return new Promise(resolve => {
    function cancel() { finish(false); }
    function finish(accepted) {
      signal.removeEventListener("abort", cancel);
      dialog.close();
      dialog.remove();
      resolve(accepted);
    }
    const [back, submit] = dialog.querySelectorAll("button");
    back.addEventListener("click", cancel);
    dialog.addEventListener("cancel", cancel);
    submit.addEventListener("click", click => { if (click.isTrusted) finish(true); });
    signal.addEventListener("abort", cancel, { once: true });
    dialog.showModal();
  });
}

// Keep a full row together when adding or removing inputs. A single
// row remains optional for evidence and for a claim-resolved target.
function repeated(section, label, limit, signal) {
  const add = section.querySelector("button");
  const template = section.querySelector("fieldset").cloneNode(true);
  const rows = () => [...section.querySelectorAll("fieldset")];
  function refresh() {
    const all = rows();
    add.disabled = all.length >= limit;
    all.forEach((row, index) => {
      row.querySelector("legend").textContent = label + " " + (index + 1);
      row.querySelector("input").required = all.length > 1;
      const remove = row.querySelector("button");
      remove.hidden = all.length === 1;
      remove.textContent = "Remove " + label.toLowerCase() + " " + (index + 1);
    });
  }
  function append() {
    const row = template.cloneNode(true);
    const remove = document.createElement("button");
    remove.type = "button";
    remove.onclick = () => {
      row.remove();
      refresh();
      add.focus();
    };
    row.append(remove);
    add.before(row);
    refresh();
    return row;
  }
  add.addEventListener("click", () => {
    if (!add.disabled && rows().length < limit) append().querySelector("input").focus();
  }, { signal });
  return () => {
    for (const row of rows()) row.remove();
    append();
  };
}

export function mountTakedownForm(root, path, host, signal) {
  signal.throwIfAborted();
  check(window.top === window);
  const { actor, namespace, era } = host.principal();
  root.innerHTML = takedownForm(path);
  const form = root.querySelector("form"), submit = form.querySelector(":scope > button");
  const resetTargets = repeated(form.querySelector("[data-targets]"), "Target", maxTargets, signal);
  const resetEvidence = repeated(form.querySelector("[data-evidence]"), "Record", maxEvidence, signal);
  const official = form.querySelector("[data-official]"), status = form.querySelector('[role="status"]');
  function live() {
    signal.throwIfAborted();
    const current = host.principal();
    if (!root.contains(form) || current.actor !== actor || current.namespace !== namespace || current.era !== era) {
      form.remove();
      throw Error("Account changed");
    }
  }
  const sync = () => {
    official.hidden = official.disabled = form.elements.namedItem("track").value !== "official";
  };
  function reset() {
    resetTargets();
    resetEvidence();
    sync();
  }
  reset();
  submit.disabled = false;
  form.addEventListener("change", sync, { signal });
  signal.addEventListener("abort", () => form.remove(), { once: true });
  form.addEventListener("submit", async event => {
    event.preventDefault();
    if (!event.isTrusted || submit.disabled) return;
    submit.disabled = true;
    form.inert = true;
    status.textContent = "";
    let cancelled = false, reviewed = false;
    try {
      live();
      const packet = await formPacket(path, new FormData(form), {
        principal: () => host.principal(),
        resolveClaim: (who, id) => host.resolveClaim(who, id, signal),
        sign: async event => {
          live();
          reviewed = true;
          cancelled = !await confirmReport(form, event, signal);
          live();
          check(!cancelled);
          return host.sign(event, signal);
        },
      });
      live();
      const saved = await host.submit(path, packet, signal);
      live();
      check(saved?.id);
      form.reset();
      reset();
      status.textContent = "Your report was submitted for review.";
    } catch {
      status.textContent = cancelled ? "Report cancelled. Nothing was signed." :
        !reviewed ? "Check the category and reason. Enter complete, distinct targets and evidence IDs." :
        "The report could not be filed. Check the details and your active account.";
    } finally {
      submit.disabled = false;
      form.inert = false;
    }
  }, { signal });
}

// The host parses the bounded packet and supplies the original Request.
// TakedownIntake independently checks origin, active account, signature,
// contact commitment, evidence and standing before accepting a filing.
export function submitTakedownForm(intake, request, packet) {
  const { pathname } = new URL(request.url);
  check(pathname === formPaths.filing || (pathname === formPaths.official &&
    packet?.signed?.event?.data?.copyright?.kind === "official"));
  return intake.file(request, packet.signed, packet.contact);
}
