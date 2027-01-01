// GitHub Actions owns this resource set. Neither public zone's MX nor the
// agent inbox is a managed resource. Never replace an existing rule.
import { isDeepStrictEqual } from "node:util";
import { routes } from "../src/mail/routes.mjs";

export const worker = "id-mail-intake";
export const buckets = [worker + "-originals", worker + "-recovery"];
export const zone = "d9632853730f95d9c252c7c637051fe7"; // security.cab
export const account = "234b866b99ce2b142d7963d8d139cbfa";
export const desired = routes.map(({relay}, i) => ({
  name: worker + ": " + relay, enabled:true, priority:31 + i,
  matchers:[{type:"literal", field:"to", value:relay}],
  actions:[{type:"worker", value:[worker]}],
}));
export function guard(ok) {
  if (!ok) throw Error("Mail infrastructure precondition failed");
}

export async function checkMX(resolveMx) {
  const expected = {
    "developing.today": ["10 monday.mxrouting.net","20 monday-relay.mxrouting.net"],
    "developing-today.com": ["10 monday.mxrouting.net","20 monday-relay.mxrouting.net"],
    "agents.security.cab": ["14 route2.mx.cloudflare.net","5 route3.mx.cloudflare.net","56 route1.mx.cloudflare.net"],
  };
  for (const [domain, records] of Object.entries(expected)) {
    const mx = await resolveMx(domain);
    guard(isDeepStrictEqual(mx.map(({priority,exchange}) =>
      priority + " " + exchange.toLowerCase().replace(/\.$/,"")).sort(), records));
  }
}

// The zone has a disabled default drop and seven literal agent rules.
// Refuse unknown matcher kinds, duplicates, or any cross-Worker ownership.
export function planRules(rules) {
  guard(Array.isArray(rules));
  const ids = new Set(), byAddress = new Map();
  for (const rule of rules) {
    guard(rule.id && !ids.has(rule.id) && rule.matchers?.length === 1);
    ids.add(rule.id);
    const [m] = rule.matchers;
    if (m.type === "all") {
      guard(rule.enabled === false);
      continue;
    }
    guard(m.type === "literal" && m.field === "to" && typeof m.value === "string");
    const key = m.value.toLowerCase();
    guard(!byAddress.has(key));
    byAddress.set(key, rule);
    const wanted = desired.find(r => r.matchers[0].value === key);
    if (!wanted) {
      guard(!desired.some(r => r.name === rule.name || r.priority === rule.priority));
      guard(!rule.actions.some(a => a.type === "worker" && a.value.includes(worker)));
      continue;
    }
    for (const k of Object.keys(wanted)) guard(isDeepStrictEqual(rule[k],wanted[k]));
  }
  for (const name of ["inbox","codes","alerts","builds","signups","vendor","test"]) {
    const rule = byAddress.get(name + "@agents.security.cab");
    guard(rule?.enabled === true && isDeepStrictEqual(rule.actions,[{type:"worker",value:["agent-inbox"]}]));
  }
  return desired.filter(r => !byAddress.has(r.matchers[0].value));
}

export async function reconcileRules(api, apply = false) {
  const path = "/zones/" + zone + "/email/routing/rules";
  const read = async () => {
    const all = [];
    for (let page = 1; page <= 100; page++) {
      const { result, result_info:info } = await api(path + "?page=" + page + "&per_page=50");
      guard(Array.isArray(result) && info?.page === page && info.count === result.length &&
        Number.isSafeInteger(info.total_count) && info.total_count >= all.length + result.length);
      all.push(...result);
      if (all.length === info.total_count) return all;
      guard(result.length > 0);
    }
    throw Error("Incomplete routing inventory");
  };
  let before = await read();
  const missing = planRules(before);
  if (apply) for (const rule of missing) {
    const { result } = await api(path, "POST", rule);
    const after = await read();
    guard(result.id && after.length === before.length + 1 &&
      before.every(old => isDeepStrictEqual(after.find(r => r.id === old.id),old)) &&
      after.some(r => r.id === result.id && r.name === rule.name));
    guard(!planRules(after).includes(rule));
    before = after;
  }
  if (apply) guard(planRules(before).length === 0);
  return missing.length;
}

export function checkArchive({lock, lifecycle, custom, managed}) {
  guard(managed.enabled === false && Array.isArray(custom.domains) && custom.domains.length === 0);
  guard(lock.rules.some(r => r.enabled === true && (r.prefix ?? "") === "" &&
    r.condition?.type === "Indefinite"));
  // The provider may install an incomplete multipart upload cleanup rule.
  // Never allow a policy that could expire a completed original.
  guard(lifecycle.rules.every(r => r.enabled === false || ((r.abortMultipartUploadsTransition || r.abort_multipart_uploads_transition) &&
    Object.keys(r).every(k => ["id","enabled","conditions","abortMultipartUploadsTransition","abort_multipart_uploads_transition"].includes(k)))));
}

export async function archiveState(api, create = false) {
  const root = "/accounts/" + account + "/r2/buckets";
  let missing = 0;
  for (const name of buckets) {
    const path = root + "/" + name;
    const current = await api(path, "GET", undefined, true);
    if (!current) {
      missing++;
      if (!create) continue;
      // A conflict or interrupted setup is never permission to adopt or
      // change an existing retention policy.
      const created = await api(root, "POST", { name });
      guard(created.result.name === name);
      await api(path + "/lock", "PUT", {rules:[{
        id:"retain-private-mail", prefix:"", enabled:true, condition:{type:"Indefinite"},
      }]});
    } else guard(current.result.name === name);
    const read = async suffix => (await api(path + "/" + suffix)).result;
    checkArchive({lock:await read("lock"), lifecycle:await read("lifecycle"),
      custom:await read("domains/custom"), managed:await read("domains/managed")});
  }
  return missing;
}
