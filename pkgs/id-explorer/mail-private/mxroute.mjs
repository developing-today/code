// An address-specific MXroute copy is the final, separately selected step.
// No domain, catch-all, filter, existing alias or mailbox update API.
import { isDeepStrictEqual } from "node:util";
import { guard } from "./infrastructure.mjs";
import { routes } from "../src/mail/routes.mjs";

export function mxroute(env) {
  const server = env.MXROUTE_SERVER;
  guard(typeof server === "string" && /^[a-z0-9-]+\.(mxrouting\.net|mxroute\.com)$/i.test(server));
  guard(env.MXROUTE_USERNAME?.trim() && env.MXROUTE_API_KEY?.trim());
  return async (domain, resource, body) => {
    guard(routes.some(r => r.address === "dmca@" + domain));
    guard(resource === "forwarders" || (resource === "email-accounts/dmca" && !body));
    const method = body ? "POST" : "GET";
    const response = await fetch("https://api.mxroute.com/domains/" + domain + "/" + resource, {
      method, redirect:"error", signal:AbortSignal.timeout(15000),
      headers:{"X-Server":server, "X-Username":env.MXROUTE_USERNAME, "X-API-Key":env.MXROUTE_API_KEY,
        "content-type":"application/json", accept:"application/json"},
      body:body && JSON.stringify(body),
    });
    guard(response.ok);
    const text = await response.text();
    if (body && !text) return;
    const result = JSON.parse(text);
    guard(result.success === true);
    if (!body) guard(result.data != null && !result.next && !result.pagination && !result.meta?.pagination);
    return result.data;
  };
}

async function snapshot(api) {
  const inventory = [];
  for (const {address,relay} of routes) {
    const domain = address.split("@")[1];
    const box = await api(domain,"email-accounts/dmca");
    guard(box.username === "dmca" && box.email === address && box.suspended === false);
    const rows = await api(domain,"forwarders");
    guard(Array.isArray(rows));
    const aliases = new Set();
    let installed = false;
    for (const row of rows) {
      const key = row.alias.toLowerCase();
      guard(key && !key.includes("*") && !aliases.has(key) && Array.isArray(row.destinations) &&
        row.email.toLowerCase() === key + "@" + domain);
      aliases.add(key);
      if (key === "dmca") {
        guard(row.email === address && row.alias === "dmca" && isDeepStrictEqual(row.destinations,[relay]));
        installed = true;
      } else for (const destination of row.destinations) {
        guard(!routes.some(r => [r.address,r.relay].includes(destination.toLowerCase())));
      }
    }
    inventory.push({domain, address, relay, installed, others:rows.filter(r => r.alias !== "dmca")
      .sort((a,b) => a.alias.localeCompare(b.alias))});
  }
  return inventory;
}

export async function reconcileCopies(api, selected = null) {
  const before = await snapshot(api);
  if (selected !== null) {
    const target = before.find(r => r.address === selected);
    guard(target);
    if (!target.installed) {
      await api(target.domain,"forwarders",{alias:"dmca",destinations:[target.relay]});
      target.installed = true;
    }
    // Even a successful POST is not evidence. Re-read both inventories.
    guard(isDeepStrictEqual(await snapshot(api), before));
  }
  return before.filter(row => !row.installed).length;
}
