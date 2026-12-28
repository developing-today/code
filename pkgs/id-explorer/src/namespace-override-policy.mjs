// #32435 F1. Private policy writer and prepared, context-bound reader
// for the authenticated admin host. Guests only see resolution results.
import { overrideConfig } from "./namespace-overrides.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";

const schema = "id.namespace.override-policy/v1";
const utf8 = new TextEncoder();
const payload = event => utf8.encode(schema + "\n" + JSON.stringify(event));
const hex = data => Array.from(new Uint8Array(data), b => b.toString(16).padStart(2, "0")).join("");
const unhex = s => Uint8Array.from(s.match(/../g), pair => parseInt(pair, 16));
const publicKey = k => typeof k === "string" && /^[a-f0-9]{64}$/.test(k);
const id = signed => graphRecord({ schema: "id.namespace.signed-policy/v1", signed }).id;
const safe = (s, length) => typeof s === "string" && s.length <= length && s.trim().length > 0 &&
  !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(s);

function check(ok) {
  if (!ok) throw Error("Invalid namespace resolution policy");
}

function eventOf({ admin, context, previous, reason, settings }) {
  check(publicKey(admin) && safe(context, 128) && safe(reason, 512) &&
    (previous === null || (typeof previous === "string" && stableId.test(previous))));
  check(settings && !Object.hasOwn(settings, "version"));
  // The final policy version commits to the signed event including
  // predecessor and context. Use the settings ID for parser validation.
  const version = graphRecord({ schema, settings }).id;
  const parsed = overrideConfig({ ...settings, version });
  const { strategies, combine, stable, pre1, nonSemVer, tie, preferences } = parsed;
  return Object.freeze({ schema, admin, context, previous, reason,
    settings: Object.freeze({ strategies, combine, stable, pre1, nonSemVer, tie,
      ...(preferences ? { preferences } : {}) }) });
}

export async function signOverridePolicy(privateKey, input) {
  const event = eventOf(input);
  const signature = hex(await crypto.subtle.sign("Ed25519", privateKey, payload(event)));
  return Object.freeze({ event, signature });
}

async function verify(input, admin) {
  const { signature } = input, event = eventOf(input.event);
  check(event.admin === admin && JSON.stringify(event) === JSON.stringify(input.event) &&
    Object.keys(input).length === 2 && typeof signature === "string" && /^[0-9a-f]{128}$/.test(signature));
  const key = await crypto.subtle.importKey("raw", unhex(admin), "Ed25519", false, ["verify"]);
  check(await crypto.subtle.verify("Ed25519", key, unhex(signature), payload(event)));
  return Object.freeze({ event, signature });
}

export class OverridePolicies {
  #authority;
  #admin;

  constructor(authority, admin) {
    check(publicKey(admin));
    this.#authority = authority;
    this.#admin = admin;
    const { sql } = authority;
    sql(`CREATE TABLE IF NOT EXISTS namespace_override_policy(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, context TEXT NOT NULL,
      admin TEXT NOT NULL, signed TEXT NOT NULL)`);
    sql("CREATE INDEX IF NOT EXISTS current_override_policy ON namespace_override_policy(context,seq)");
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS immutable_override_policy_${op}
      BEFORE ${op} ON namespace_override_policy BEGIN SELECT RAISE(ABORT,'immutable override policy'); END`);
  }

  #head(context) {
    return this.#authority.sql(`SELECT id,admin,signed FROM namespace_override_policy
      WHERE context=? ORDER BY seq DESC LIMIT 1`, context)[0];
  }

  async commit(input) {
    const signed = await verify(input, this.#admin);
    const { context, previous, admin } = signed.event, version = id(signed);
    return this.#authority.atomic(() => {
      check((this.#head(context)?.id ?? null) === previous);
      this.#authority.sql("INSERT INTO namespace_override_policy(id,context,admin,signed) VALUES(?,?,?,?)",
        version, context, admin, JSON.stringify(signed));
      return version;
    });
  }

  async prepare(context) {
    check(safe(context, 128));
    const row = this.#head(context);
    check(row && row.admin === this.#admin);
    const signed = await verify(JSON.parse(row.signed), this.#admin);
    check(row.id === id(signed) && signed.event.context === context && JSON.stringify(signed) === row.signed);
    const policy = overrideConfig({ ...signed.event.settings, version: row.id });
    const read = active => {
      const head = this.#head(context);
      check(active === context && head?.id === row.id && head.signed === row.signed && head.admin === row.admin);
      return policy;
    };
    read(context);
    return read;
  }
}
