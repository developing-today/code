/**
 * Data-only policy compiler for PM Stack managed MCPX clients.
 * Caller must supply the authoritative, server-owned tool catalog; neither
 * OAuth clients nor stored policy can invent upstream tools or parameters.
 */
import { MAX_AUTHZ_SCOPES } from "../../../pkgs/hosted-primitives/src/authz.ts";

export type Scalar = null | boolean | number | string;
export type JsonValue = Scalar | JsonValue[] | { [key: string]: JsonValue };
export interface CatalogTool {
  scopes: readonly string[];
  params: readonly string[];
  required: readonly string[];
}
export type Catalog = ReadonlyMap<string, CatalogTool>;
type Rule =
  | { kind: "forward" }
  | { kind: "fixed" | "default"; value: Scalar }
  | { kind: "one_of"; values: readonly Scalar[] };
export interface Alias {
  name: string;
  tool: string;
  scopes: readonly string[];
  rules: ReadonlyMap<string, Rule>;
}
export interface Policy {
  name: string;
  scopes: ReadonlySet<string>;
  aliases: ReadonlyMap<string, Alias>;
}
export type Routed =
  | { ok: true; tool: string; alias: string; args: Record<string, JsonValue> }
  | { ok: false; reason: "not_allowed" | "invalid_arguments" };

export const MCPX_POLICY_LIMITS = {
  maxScopes: MAX_AUTHZ_SCOPES,
  maxAliases: 512,
  maxParams: 48,
  maxScalarLength: 16384,
  maxJsonDepth: 6,
  maxJsonArrayLength: 64,
  maxJsonObjectKeys: 64,
} as const;

const id = /^[A-Za-z0-9][A-Za-z0-9_.:-]{0,95}$/;
const unsafe = new Set(["__proto__", "prototype", "constructor"]);
const validId = (s: unknown): s is string => typeof s === "string" && id.test(s) && !unsafe.has(s);
const scalar = (v: unknown): v is Scalar =>
  v === null ||
  typeof v === "boolean" ||
  (typeof v === "number" && Number.isFinite(v)) ||
  (typeof v === "string" && v.length <= MCPX_POLICY_LIMITS.maxScalarLength);
function isBoundedJsonValue(v: unknown, depth = 0): v is JsonValue {
  if (scalar(v)) return true;
  if (depth >= MCPX_POLICY_LIMITS.maxJsonDepth) return false;
  if (Array.isArray(v)) {
    if (v.length > MCPX_POLICY_LIMITS.maxJsonArrayLength) return false;
    return v.every((item) => isBoundedJsonValue(item, depth + 1));
  }
  const obj = record(v);
  if (!obj) return false;
  const keys = Object.keys(obj);
  if (keys.length > MCPX_POLICY_LIMITS.maxJsonObjectKeys) return false;
  return keys.every((key) => !unsafe.has(key) && isBoundedJsonValue(obj[key], depth + 1));
}
function record(v: unknown): Record<string, unknown> | null {
  if (!v || typeof v !== "object" || Array.isArray(v)) return null;
  const prototype = Object.getPrototypeOf(v);
  return prototype === Object.prototype || prototype === null ? (v as Record<string, unknown>) : null;
}
function only(v: Record<string, unknown>, keys: readonly string[]): boolean {
  return Object.keys(v).every((key) => keys.includes(key));
}
function stringSet(raw: unknown, max: number): Set<string> | null {
  if (!Array.isArray(raw) || raw.length > max || !raw.every(validId)) return null;
  const s = new Set<string>(raw);
  return s.size === raw.length ? s : null;
}
function parseRule(raw: unknown): Rule | null {
  const rule = record(raw);
  if (!rule) return null;
  if (rule.kind === "forward" && only(rule, ["kind"])) return { kind: "forward" };
  if ((rule.kind === "fixed" || rule.kind === "default") && only(rule, ["kind", "value"]) && scalar(rule.value)) {
    return { kind: rule.kind, value: rule.value };
  }
  if (
    rule.kind !== "one_of" ||
    !only(rule, ["kind", "values"]) ||
    !Array.isArray(rule.values) ||
    !rule.values.length ||
    rule.values.length > 32 ||
    !rule.values.every(scalar) ||
    new Set(rule.values).size !== rule.values.length
  )
    return null;
  return { kind: "one_of", values: [...rule.values] };
}

/** Compile stored JSON fail-closed; unknown fields are not silently ignored. */
export function compileMcpxPolicy(raw: unknown, catalog: Catalog): Policy | null {
  const input = record(raw);
  if (
    !input ||
    !only(input, ["name", "scopes", "aliases"]) ||
    typeof input.name !== "string" ||
    !input.name.trim() ||
    input.name.length > 120 ||
    /[\x00-\x1f\x7f]/.test(input.name)
  )
    return null;
  const scopes = stringSet(input.scopes, MCPX_POLICY_LIMITS.maxScopes);
  if (
    !scopes ||
    scopes.size === 0 ||
    !Array.isArray(input.aliases) ||
    input.aliases.length === 0 ||
    input.aliases.length > MCPX_POLICY_LIMITS.maxAliases
  )
    return null;
  const aliases = new Map<string, Alias>();
  const usedScopes = new Set<string>();
  for (const rawAlias of input.aliases) {
    const a = record(rawAlias);
    if (
      !a ||
      !only(a, ["name", "tool", "params"]) ||
      !validId(a.name) ||
      !validId(a.tool) ||
      aliases.has(a.name) ||
      (a.name !== a.tool && catalog.has(a.name))
    )
      return null;
    const target = catalog.get(a.tool);
    if (!target || !target.scopes.length || !target.scopes.every((s) => validId(s) && scopes.has(s))) return null;
    const params = record(a.params);
    if (!params || Object.keys(params).length > MCPX_POLICY_LIMITS.maxParams) return null;
    const rules = new Map<string, Rule>();
    for (const [key, rawRule] of Object.entries(params)) {
      if (!validId(key) || !target.params.includes(key)) return null;
      const rule = parseRule(rawRule);
      if (!rule) return null;
      rules.set(key, rule);
    }
    if (!target.required.every((key) => rules.has(key))) return null;
    for (const scope of target.scopes) usedScopes.add(scope);
    aliases.set(a.name, { name: a.name, tool: a.tool, scopes: [...target.scopes], rules });
  }
  if (scopes.size !== usedScopes.size) return null;
  return { name: input.name.trim(), scopes, aliases };
}

export function visibleMcpxAliases(policy: Policy, grantedScopes: ReadonlySet<string>): string[] {
  return [...policy.aliases.values()]
    .filter((a) => a.scopes.every((scope) => grantedScopes.has(scope)))
    .map((a) => a.name);
}

/** The canonical provider must still validate the resulting arguments against its schema. */
export function routeMcpxAlias(
  policy: Policy,
  grantedScopes: ReadonlySet<string>,
  catalog: Catalog,
  name: unknown,
  args: unknown,
): Routed {
  const alias = validId(name) ? policy.aliases.get(name) : undefined;
  if (!alias || !alias.scopes.every((scope) => grantedScopes.has(scope))) {
    return { ok: false, reason: "not_allowed" };
  }
  const current = catalog.get(alias.tool);
  if (
    !current ||
    !current.scopes.length ||
    !current.scopes.every((scope) => alias.scopes.includes(scope) && grantedScopes.has(scope)) ||
    ![...alias.rules.keys()].every((key) => current.params.includes(key))
  ) {
    return { ok: false, reason: "not_allowed" };
  }
  const invalid = { ok: false, reason: "invalid_arguments" } as const;
  const input = args === undefined ? {} : record(args);
  if (!input || Object.keys(input).length > MCPX_POLICY_LIMITS.maxParams) return invalid;
  const result: Record<string, JsonValue> = Object.create(null);
  for (const [key, value] of Object.entries(input)) {
    const rule = alias.rules.get(key);
    if (!rule || rule.kind === "fixed") return invalid;
    if (rule.kind === "forward") {
      if (!isBoundedJsonValue(value)) return invalid;
    } else if (!scalar(value) || (rule.kind === "one_of" && !rule.values.includes(value))) {
      return invalid;
    }
    result[key] = value;
  }
  for (const [key, rule] of alias.rules) {
    if (rule.kind === "fixed" || (rule.kind === "default" && !Object.hasOwn(input, key))) {
      result[key] = rule.value;
    }
  }
  if (!current.required.every((key) => Object.hasOwn(result, key))) return invalid;
  return { ok: true, tool: alias.tool, alias: alias.name, args: result };
}
