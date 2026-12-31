// Usage: node release.mjs plan|bootstrap|activate|pause|suspend-readers|forward-today|forward-com
// GitHub Actions only. Read-only plan, private storage bootstrap, checked
// release, or disable collection. No extra flags, URLs, refs or resource names.
import { mxroute, reconcileCopies } from "./mxroute.mjs";
import { reviewedGrants } from "../src/mail/grants.mjs";
import { validPersonID } from "../src/linked-ids.mjs";
import { resolveMx } from "node:dns/promises";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { account, zone, worker, guard, archiveState, checkMX, reconcileRules, desired, buckets } from "./infrastructure.mjs";

const [mode, ...extra] = process.argv.slice(2);
if (extra.length || !["plan","bootstrap","activate","pause","suspend-readers","forward-today","forward-com"].includes(mode)) {
  console.error("usage: node release.mjs plan|bootstrap|activate|pause|suspend-readers|forward-today|forward-com");
  process.exit(2);
}
const env = process.env;
const root = "/accounts/" + account + "/workers/scripts/";
const selected = ({"forward-today":"dmca@developing.today","forward-com":"dmca@developing-today.com"})[mode];
const active = mode === "activate" || Boolean(selected);
const tag = "mail-" + env.GITHUB_RUN_ID + "-" + env.GITHUB_RUN_ATTEMPT;
let stage = "release environment";

async function api(path, method = "GET", body, optional = false) {
  guard((mode !== "plan" && !selected) || method === "GET");
  const response = await fetch("https://api.cloudflare.com/client/v4" + path, {
    method, redirect:"error", signal:AbortSignal.timeout(20000),
    headers:{ "content-type":"application/json", authorization:"Bearer " + env.CLOUDFLARE_API_TOKEN },
    body:body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok && !(optional && response.status === 404)) {
    // Keep provider payloads and request details out of the public job log.
    throw Object.assign(new Error("Provider request failed"), {status:response.status});
  }
  const data = await response.json();
  if (optional && response.status === 404 && data.success === false) return null;
  guard(response.ok && data.success === true);
  return data;
}

async function head() {
  const data = (await api(root + worker + "/deployments")).result;
  const list = data.deployments ?? data;
  guard(Array.isArray(list) && list.length > 0);
  const [last] = list; // API returns the serving deployment first.
  guard(last.versions.length === 1 && last.versions[0].percentage === 100);
  const id = last.versions[0].version_id;
  guard(/^[a-f0-9-]{36}$/.test(id));
  return id;
}

async function patch(name, names, values = env) {
  const secrets = Object.fromEntries(names.map(key => [key,{name:key,type:"secret_text",text:values[key]}]));
  await api(root + name + "/secrets-bulk", "PATCH", {secrets});
  const live = (await api(root + name + "/secrets")).result;
  guard(names.every(key => live.some(s => s.name === key && s.type === "secret_text")));
}

function cf(...args) {
  // The command sees the account and a short-lived secrets file, never
  // the operator map or any other Actions secret in its environment.
  execFileSync("../node_modules/.bin/cf", args, {stdio:"ignore", timeout:120000, env:{
    HOME:env.HOME, PATH:env.PATH, CI:"true", CLOUDFLARE_ACCOUNT_ID:account,
    CLOUDFLARE_API_TOKEN:env.CLOUDFLARE_API_TOKEN,
    ID_MAIL_MODE:active ? "read-only-v1" : "off",
  }});
}

async function checkSchedule() {
  const result = (await api(root + worker + "/schedules")).result;
  const rows = result.schedules ?? result;
  guard(Array.isArray(rows) && (active ? rows.length === 1 && rows[0].cron === "*/2 * * * *" : rows.length === 0));
}

async function verifyReaders() {
  for (const name of ["id-launchpad","pm-console-edge"]) {
    const {bindings} = (await api(root + name + "/settings")).result;
    const value = key => bindings.find(b => b.name === key && b.type === "plain_text")?.text;
    guard(value("MAIL_NOTICES_SCHEMA") === "receipts-v1" && /^[a-f0-9]{12}(?:[a-f0-9]{28})?$/.test(value("VERSION")));
    if (name === "id-launchpad") {
      guard(value("RUN_ISSUER_ORIGIN") === "https://id-launchpad.developing-today.workers.dev");
    } else {
      guard(value("PUBLIC_HOST") === "pm.security.cab" &&
        bindings.some(b => b.name === "ID_LAUNCHPAD" && b.type === "service" && b.service === "id-launchpad"));
    }
    if (selected) {
      const required = name === "id-launchpad" ?
        ["MAIL_RECEIPT_TOKEN","MAIL_PM_READER_TOKEN","MAIL_NOTIFICATION_GRANTS"] : ["MAIL_PM_READER_TOKEN"];
      guard(required.every(key => bindings.some(b => b.name === key && b.type === "secret_text")));
    }
  }
}

async function verifyWorker(id, expectedMode = env.ID_MAIL_MODE) {
  const {resources} = (await api(root + worker + "/versions/" + id)).result;
  const find = name => resources.bindings.find(b => b.name === name);
  const modeValue = find("MAIL_ENABLED")?.text;
  guard(["off","read-only-v1"].includes(modeValue) && (expectedMode === null || modeValue === expectedMode));
  guard(find("ORIGINALS")?.bucket_name === "id-mail-intake-originals" &&
    find("RECOVERY")?.bucket_name === "id-mail-intake-recovery");
  guard(find("CATALOG")?.script_name === "id-launchpad" && find("CATALOG")?.class_name === "PublicLaunchpad" &&
    find("MAILBOXES")?.class_name === "Mailbox" && (find("MAILBOXES").script_name ?? worker) === worker);
  for (const name of ["MAIL_TODAY","MAIL_COM","MAIL_POLICY","MAIL_REVIEW_ACTORS","MAIL_RECEIPT_TOKEN"])
    guard(find(name)?.type === "secret_text");
  const subdomain = (await api(root + worker + "/subdomain")).result;
  guard(subdomain.enabled === false && subdomain.previews_enabled === false);
}

async function promote(secrets, previous) {
  if (previous) guard(await head() === previous);
  else guard(mode === "bootstrap");
  const dir = mkdtempSync(env.RUNNER_TEMP + "/id-mail-");
  try {
    const file = dir + "/bindings.json";
    writeFileSync(file, JSON.stringify(secrets), {flag:"wx",mode:0o600});
    const args = ["--prebuilt","--secrets-file",file,"--tag",tag,"--message",env.GITHUB_SHA];
    if (!previous) {
      // First install creates the SQLite class. It must have no triggers
      // or real credentials. Refuse to replace a running Worker.
      guard(!active && !await api(root + worker + "/settings","GET",undefined,true));
      cf("deploy",...args);
    } else cf("workers","versions","create","--worker",worker,...args);
  } finally { rmSync(dir,{recursive:true,force:true}); }

  stage = "version verification";
  const { items } = (await api(root + worker + "/versions")).result;
  const found = items.filter(v => v.annotations?.["workers/tag"] === tag &&
    v.annotations?.["workers/message"] === env.GITHUB_SHA);
  guard(found.length === 1 && /^[a-f0-9-]{36}$/.test(found[0].id));
  const id = found[0].id;
  await verifyWorker(id);
  if (previous) {
    guard(await head() === previous);
    cf("workers","deployments","create","--worker",worker,"--strategy","percentage",
      "--versions",JSON.stringify([{version_id:id,percentage:100}]));
  }
  guard(await head() === id);
  stage = "schedule";
  cf("workers","triggers","deploy","--worker",worker,"--prebuilt");
  await checkSchedule();
  console.log("Verified private Worker version", id, "with scheduled collection", active ? "enabled" : "disabled");
}

async function checkRouting() {
  const target = (await api("/zones/" + zone)).result;
  guard(target.name === "security.cab" && target.account.id === account);
  return reconcileRules(api);
}

async function plan() {
  // Inventory independent resources even if a permission is missing. The
  // aggregate fails on any error and never proceeds to a write operation.
  let failed = false;
  async function inspect(label, read) {
    try {
      const result = await read();
      console.log(label, result === undefined ? "verified" : result);
    } catch (error) {
      failed = true;
      const status = error?.status;
      console.error(label, Number.isInteger(status) && status >= 400 && status < 600
        ? "HTTP " + status : "verification failed");
    }
  }
  await inspect("Public MX records", () => checkMX(resolveMx));
  await inspect("Missing literal relay rules", checkRouting);
  await inspect("Missing private archives", () => archiveState(api));
  await inspect("Deployed PM and ID reader schemas", verifyReaders);
  await inspect("Private mail Worker", async () => {
    if (!await api(root + worker + "/settings", "GET", undefined, true)) return "not installed";
    await verifyWorker(await head(), null);
    return "installed, identity verified";
  });
  if (env.MXROUTE_API_KEY) {
    await inspect("Missing MXroute forwarders", () => reconcileCopies(mxroute(env)));
  } else {
    console.log("MXroute inventory not checked. No provider credential configured.");
  }
  if (failed) process.exitCode = 1;
}

async function main() {
  guard(env.GITHUB_ACTIONS === "true" && env.GITHUB_EVENT_NAME === "workflow_dispatch" &&
    env.GITHUB_REPOSITORY === "developing-today/code" && env.GITHUB_REF === "refs/heads/main" &&
    /^[a-f0-9]{40}$/.test(env.GITHUB_SHA) && env.GITHUB_SHA === env.REVISION &&
    env.CLOUDFLARE_ACCOUNT_ID === account && env.CLOUDFLARE_API_TOKEN?.trim() &&
    env.ID_MAIL_MODE === (active ? "read-only-v1" : "off"));
  if (env.ID_MAIL_FIRST_INSTALL !== undefined) {
    guard(env.ID_MAIL_FIRST_INSTALL === "true" && mode === "bootstrap" &&
      !Object.keys(env).some(key => /^(MAIL_|MXROUTE_)/.test(key)));
  }
  if (mode === "plan") return plan();
  const disabled = {MAIL_REVIEW_ACTORS:"[]", MAIL_POLICY:"{}", MAIL_TODAY:"disabled",
    MAIL_COM:"disabled", MAIL_RECEIPT_TOKEN:"disabled"};
  if (mode === "suspend-readers") {
    stage = "revoke notification grants";
    return patch("id-launchpad", ["MAIL_NOTIFICATION_GRANTS"], {MAIL_NOTIFICATION_GRANTS:"[]"});
  }
  stage = "existing private Worker identity";
  let prior;
  if (mode === "bootstrap") {
    guard(!await api(root + worker + "/settings","GET",undefined,true));
  } else {
    prior = await head();
    await verifyWorker(prior, selected ? "read-only-v1" : null);
    if (mode === "pause") return promote(disabled, prior);
  }

  stage = "unchanged public MX and isolated relay";
  await checkMX(resolveMx);
  const missingRules = await checkRouting();
  if (env.ID_MAIL_FIRST_INSTALL) {
    stage = "first install requires absent relay rules and archives";
    guard(missingRules === desired.length && await archiveState(api) === buckets.length);
    stage = "deployed reader schemas";
    await verifyReaders();
  }
  stage = "private archive protection";
  const missingStores = await archiveState(api, mode === "bootstrap");
  console.log("Missing before run:",missingStores,"archives and",missingRules,"literal rules");

  if (mode === "bootstrap") {
    if (env.ID_MAIL_FIRST_INSTALL) guard(missingStores === buckets.length);
    guard(await archiveState(api) === 0);
    stage = "disabled Worker installation";
    await promote(disabled, null);
    stage = "unchanged public MX and relay rules after installation";
    await checkMX(resolveMx);
    guard(await reconcileRules(api) === missingRules);
    return;
  }
  guard(missingStores === 0);
  stage = "operator and provider review";
  const {policy} = await import("../src/mail/feed.mjs");
  const reviewed = policy({...env,MAIL_ENABLED:env.ID_MAIL_MODE, ORIGINALS:{}, RECOVERY:{}}, Date.now);
  guard(reviewed.sources.every(s => s.retainLocalCopy === true && s.forwarderReviewed === true));
  await verifyReaders();
  if (selected) {
    stage = "existing intake and reviewed local-copy behavior";
    guard(missingRules === 0);
    await verifyWorker(await head());
    await checkSchedule();
    const source = reviewed.sources.find(s => s.address === selected);
    guard(source.hostname === env.MXROUTE_SERVER &&
      /^[a-zA-Z0-9_-]{12,128}$/.test(source.dualDeliveryReview ?? "") &&
      source.unchangedDomainFiltering === true && source.noCatchAllImpact === true);
    stage = "selected MXroute forwarder";
    await checkMX(resolveMx);
    const remaining = await reconcileCopies(mxroute(env),selected);
    await checkMX(resolveMx);
    guard(await reconcileRules(api) === 0);
    console.log("Provider rule inventory verified. Remaining forwarders:",remaining);
    console.log("Check actual external delivery and unaffected mail separately.");
    return;
  }
  const keys = [env.MAIL_TODAY,env.MAIL_COM,env.MAIL_RECEIPT_TOKEN,env.MAIL_PM_READER_TOKEN];
  guard(keys.every(v => v?.trim()) && new Set(keys).size === keys.length &&
    keys.slice(2).every(v => /^[!-~]{32,512}$/.test(v)));
  const actors = JSON.parse(env.MAIL_REVIEW_ACTORS);
  guard(Array.isArray(actors) && actors.every(validPersonID));
  guard(reviewedGrants(env).every(g => g.expiresAt > Date.now()));
  stage = "PM and ID bindings";
  guard(await head() === prior);
  await patch("id-launchpad", ["MAIL_RECEIPT_TOKEN","MAIL_PM_READER_TOKEN","MAIL_NOTIFICATION_GRANTS"]);
  await patch("pm-console-edge", ["MAIL_PM_READER_TOKEN"]);
  stage = "private Worker upload";
  await promote(Object.fromEntries(Object.keys(disabled).map(k => [k,env[k]])),prior);
  stage = "literal relay rules";
  await checkMX(resolveMx);
  await reconcileRules(api,true);
  await checkMX(resolveMx);
  console.log("Both literal Worker rules verified. MXroute forwarders and actual delivery require independent verification.");
}

try { await main(); } catch {
  // Never relay raw provider errors, message contents or credentials.
  console.error("Private mail release stopped during " + stage + ".");
  process.exitCode = 1;
}
