// KV binding preflight for fleet-hosted (#19872, Fleet KV Phase 2
// #13316). A pure assessment of the four settings the kv door reads
// (see pkgs/fleet/book/operations/kv-central.md, "Wire the door"):
// it answers whether a deployment's KV bindings are complete and
// well-formed before any traffic is pointed at them, so a
// non-production environment can be validated — and production can
// be checked — without deploying first and reading 503s afterwards.
//
// The assessment never carries a configured value: URLs and tokens
// are reduced to booleans, counts and group-database names (the
// operator running the preflight already holds the config; the
// report is safe to paste into an issue). Problems are stable codes,
// mirroring the door's own refusal codes where one exists.

/** The slice of the Worker env the kv door's bindings live in. */
export interface KvBindingEnv {
  KV_LIBSQL_URL?: string;
  KV_LIBSQL_AUTH_TOKEN?: string;
  KV_GROUP_LIBSQL_URLS?: string;
  KV_GROUP_LIBSQL_AUTH_TOKENS?: string;
}

export interface KvBindingAssessment {
  /** True only when the primary is configured and no problem was found. */
  ready: boolean;
  primary: {
    configured: boolean;
    auth_token_present: boolean;
  };
  groups: {
    /** Group databases whose URL entry is well-formed. */
    configured: number;
    /** Their names, sorted — deterministic output for a stable diff. */
    names: string[];
    /** How many of them carry a non-blank auth token. */
    with_auth_token: number;
  };
  /** Stable problem codes; a group name may follow a colon, never a value. */
  problems: string[];
}

/** The group-database name rule (fleet-kv's grants::valid_name,
 * mirrored in src/config.ts): a letter, then letters, digits or
 * dashes, at most 63 characters. */
const KV_GROUP_DATABASE_NAME = /^[A-Za-z][A-Za-z0-9-]{0,62}$/;

/** The URL schemes kv-central.md documents for a libsql primary or
 * group database. Anything else is a mis-paste the door would fail
 * on at open time; the preflight names it here instead. */
function isKvUrl(value: string): boolean {
  return value.startsWith("libsql://") || value.startsWith("https://");
}

/** Parses one group map strictly: unlike config.ts's door parse
 * (which silently drops malformed entries so the door fails
 * closed), the preflight must report every malformed piece, so it
 * collects a problem per defect and returns null on a map it cannot
 * trust at all. */
function parseGroupMapStrict(
  raw: string | undefined,
  setting: "KV_GROUP_LIBSQL_URLS" | "KV_GROUP_LIBSQL_AUTH_TOKENS",
  problems: string[],
): Record<string, string> | null {
  if (!raw?.trim()) return {};
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    problems.push(setting === "KV_GROUP_LIBSQL_URLS" ? "kv_group_urls_malformed" : "kv_group_tokens_malformed");
    return null;
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    problems.push(setting === "KV_GROUP_LIBSQL_URLS" ? "kv_group_urls_malformed" : "kv_group_tokens_malformed");
    return null;
  }
  const out: Record<string, string> = {};
  for (const [name, value] of Object.entries(parsed as Record<string, unknown>)) {
    if (typeof value !== "string") {
      problems.push(`kv_group_value_not_a_string:${name}`);
      continue;
    }
    out[name] = value;
  }
  return out;
}

export function assessKvBindings(env: KvBindingEnv): KvBindingAssessment {
  const problems: string[] = [];

  const primaryUrl = env.KV_LIBSQL_URL?.trim() ?? "";
  const primaryConfigured = primaryUrl !== "";
  if (!primaryConfigured) {
    // The door's own refusal code for this state (kv-central.md,
    // "What the door refuses"): no KV_LIBSQL_URL → 503.
    problems.push("kv_primary_not_configured");
  } else if (!isKvUrl(primaryUrl)) {
    problems.push("kv_primary_url_scheme_invalid");
  }
  const primaryTokenPresent = (env.KV_LIBSQL_AUTH_TOKEN?.trim() ?? "") !== "";

  const urls = parseGroupMapStrict(env.KV_GROUP_LIBSQL_URLS, "KV_GROUP_LIBSQL_URLS", problems);
  const tokens = parseGroupMapStrict(env.KV_GROUP_LIBSQL_AUTH_TOKENS, "KV_GROUP_LIBSQL_AUTH_TOKENS", problems);

  const names: string[] = [];
  let withAuthToken = 0;
  if (urls !== null) {
    for (const [name, url] of Object.entries(urls)) {
      if (!KV_GROUP_DATABASE_NAME.test(name)) {
        problems.push(`kv_group_name_invalid:${name}`);
        continue;
      }
      const trimmedUrl = url.trim();
      if (!trimmedUrl || !isKvUrl(trimmedUrl)) {
        problems.push(`kv_group_url_invalid:${name}`);
        continue;
      }
      names.push(name);
      if ((tokens?.[name]?.trim() ?? "") !== "") withAuthToken += 1;
    }
  }
  if (urls !== null && tokens !== null) {
    for (const name of Object.keys(tokens)) {
      if (!(name in urls)) problems.push(`kv_group_token_without_url:${name}`);
    }
  }
  names.sort();

  return {
    ready: primaryConfigured && problems.length === 0,
    primary: { configured: primaryConfigured, auth_token_present: primaryTokenPresent },
    groups: { configured: names.length, names, with_auth_token: withAuthToken },
    problems,
  };
}
