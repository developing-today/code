// #32552. Trusted, isolated top-level host only. Neither path is mounted
// on the public Worker. A host supplies the active principal and signer.
import { contactRecord, validateCopyright } from "./takedown-copyright.mjs";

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
        <option value="T1">Impersonation</option>
        <option value="T2"${dedicated ? " selected" : ""}>Misattribution of my work</option>
        <option value="T3">Abuse in my namespace</option>
        <option value="T4">Abuse I witnessed</option>
      </select></label>
      <label>Reason<textarea name="reason" rows="4" maxlength="2048" required></textarea></label>
    </fieldset>
    <fieldset><legend>What should we review?</legend>
      <label>Scope<select name="scope">
        <option value="object">Object</option><option value="binding">Binding</option>
        <option value="name">Name</option><option value="namespace-resolution">Namespace resolution</option>
      </select></label>
      <label>Exact target hash<input name="target" spellcheck="false"></label>
      <label>Namespace ID, if applicable<input name="namespace" spellcheck="false"></label>
      <label>Evidence type<select name="kind">
        <option value="first-publish">First publication</option>
        <option value="provenance">Provenance</option><option value="support">Supporting record</option>
      </select></label>
      <label>Evidence record ID<input name="evidence" spellcheck="false"></label>
      <p>For misattribution, include a first publication or provenance record.</p>
    </fieldset>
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
  const read = name => {
    const values = fields.getAll(name);
    check(values.length <= 1 && (!values.length || typeof values[0] === "string"));
    return (values[0] ?? "").replace(/\r\n?/g, "\n").trim();
  };
  const kind = read("track");
  check(["general", "regular", "official"].includes(kind) &&
    (path === formPaths.filing || (path === formPaths.official && kind === "official")));
  const { actor, namespace, era } = host.principal();
  const nonce = crypto.randomUUID();
  const contact = kind === "official" ? { realName: read("realName"), address: read("address") } : null;
  const claim = read("claim") || null, ownership = read("ownership") || null;
  const evidence = read("evidence") ? [{ kind: read("kind"), id: read("evidence") }] : [];
  for (const id of [claim, ownership]) if (id) evidence.push({ kind: "support", id });
  const type = read("type"), reason = read("reason"), id = read("target");
  check(id || (kind === "official" && claim));
  const target = id ? { scope: read("scope"), id, namespace: read("namespace") || null } :
    await host.resolveClaim(actor, claim);
  const data = { type, targets: [target], reason, evidence };
  if (kind !== "general") data.copyright = { claim, contact: contact ?
    contactRecord(actor, nonce, contact).commitment : null, kind, ownership };
  const event = { schema: "id.namespace.control/v1", actor, namespace, era,
    operation: "request-takedown", nonce, at: Date.now(), data };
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
  dialog.innerHTML = `<h2 id="confirm-title">Confirm private report</h2>
    <p class="track"></p><p class="hash"></p><p class="report-text"></p>
    <div class="actions"><button autofocus type="button">Cancel</button>
    <button type="button" class="accent">Sign and file</button></div>`;
  const target = event.data.targets[0];
  dialog.querySelector(".track").textContent = event.data.copyright?.kind === "official" ?
    "Official DMCA claim" : event.data.copyright ? "Copyright report" : "General takedown";
  dialog.querySelector(".hash").textContent = [target.scope, target.id, target.namespace].filter(Boolean).join(" · ");
  dialog.querySelector(".report-text").textContent = event.data.reason;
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

export function mountTakedownForm(root, path, host, signal) {
  signal.throwIfAborted();
  check(window.top === window);
  const { actor, namespace, era } = host.principal();
  root.innerHTML = takedownForm(path);
  const form = root.querySelector("form"), submit = form.querySelector("button");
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
  sync();
  submit.disabled = false;
  form.addEventListener("change", sync, { signal });
  signal.addEventListener("abort", () => form.remove(), { once: true });
  form.addEventListener("submit", async event => {
    event.preventDefault();
    if (!event.isTrusted || submit.disabled) return;
    submit.disabled = true;
    form.inert = true;
    status.textContent = "";
    let cancelled = false;
    try {
      live();
      const packet = await formPacket(path, new FormData(form), {
        principal: () => host.principal(),
        resolveClaim: (who, id) => host.resolveClaim(who, id, signal),
        sign: async event => {
          live();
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
      sync();
      status.textContent = "Your report was submitted for review.";
    } catch {
      status.textContent = cancelled ? "Report cancelled. Nothing was signed." :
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
