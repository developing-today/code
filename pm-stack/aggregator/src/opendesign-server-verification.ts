import {
  fetchOpenCodeProviderQuota,
  shouldRunOpenDesignRenewal,
  type OpenCodeProviderQuotaOptions,
} from "./opencode-provider-quota.ts";

export type Verification = { ok: true; guard: "adoption-ready" } | { ok: false; guard: string };
const record = (x: unknown): x is Record<string, any> => typeof x === "object" && x !== null && !Array.isArray(x);
const finite = (x: unknown): x is number => typeof x === "number" && Number.isFinite(x);

/** GET-only preflight. Never returns response content, credentials, or exceptions. */
export async function verifyOpenDesignServer(
  options: Omit<OpenCodeProviderQuotaOptions, "providerId"> & {
    expectedActiveCredential: string;
    now?: number;
  },
): Promise<Verification> {
  const fail = (guard: string): Verification => ({ ok: false, guard });
  const fetchImpl = options.fetchImpl ?? fetch;
  const base = options.baseUrl.replace(/\/+$/, "");
  const headers = {
    Accept: "application/json",
    Authorization: `Basic ${Buffer.from(`${options.auth.username}:${options.auth.password}`).toString("base64")}`,
  };
  async function get(path: string): Promise<unknown> {
    const response = await fetchImpl(base + path, {
      method: "GET",
      headers,
      redirect: "error",
      signal: AbortSignal.timeout(20_000),
    });
    if (!response.ok) throw new Error("response");
    return response.json();
  }
  let schema: unknown;
  try {
    schema = await get("/openapi.json");
  } catch {
    return fail("schema-response");
  }
  // Check the named credential schema, not an unrelated marker in arbitrary text.
  const cookieSchema = record(schema) && schema.components?.schemas?.["Credential.SessionCookie"];
  if (
    !record(cookieSchema) ||
    cookieSchema.type !== "object" ||
    cookieSchema.properties?.quotaOnly?.type !== "boolean" ||
    !Array.isArray(cookieSchema.properties?.type?.enum) ||
    cookieSchema.properties.type.enum.length !== 1 ||
    cookieSchema.properties.type.enum[0] !== "session-cookie"
  )
    return fail("quota-only-schema");

  async function credentials(): Promise<Record<string, any>[] | null> {
    try {
      const body = await get("/api/credential");
      return record(body) && Array.isArray(body.data) && body.data.every(record) ? body.data : null;
    } catch {
      return null;
    }
  }
  const before = await credentials();
  if (!before) return fail("credentials");
  const activeMatches = (entries: Record<string, any>[]) => {
    const active = entries.filter((e) => e.integrationID === "opendesign" && e.active === true);
    return active.length === 1 && active[0].id === options.expectedActiveCredential && active[0].value?.type === "key";
  };
  if (!activeMatches(before)) return fail("active-inference");
  const cookies = before.filter(
    (e) =>
      e.integrationID === "opendesign" &&
      e.active === false &&
      e.value?.type === "session-cookie" &&
      e.value.quotaOnly === true &&
      e.value.cookie === "" &&
      typeof e.value.workspaceID === "string" &&
      e.value.workspaceID.trim().length > 0 &&
      typeof e.id === "string",
  );
  // Ambiguous multiple quota cookies are not evidence of which binding was adopted.
  if (cookies.length !== 1) return fail("inactive-quota-cookie");
  let answer;
  try {
    answer = await fetchOpenCodeProviderQuota({
      ...options,
      providerId: "opendesign",
      fetchImpl: ((input, init) => fetchImpl(input, { ...init, method: "GET", redirect: "error" })) as typeof fetch,
    });
  } catch {
    return fail("provider-answer");
  }
  if (!answer) return fail("provider-answer");
  // An error result (HTTP failure, invalid JSON, or a providerId mismatch
  // normalized by fetchOpenCodeProviderQuota) carries no credential
  // attribution; naming it answered-credential would blame the binding
  // for the provider not answering (#30828).
  if (answer.providerId !== "opendesign" || answer.error) return fail("provider-answer");
  if (answer.credentialId !== cookies[0].id) return fail("answered-credential");
  const now = options.now ?? Date.now();
  const windows = record(answer.usage) && answer.usage.windows;
  if (
    !answer.ok ||
    !answer.configured ||
    answer.error ||
    !finite(answer.fetchedAt) ||
    answer.fetchedAt < now - 600_000 ||
    answer.fetchedAt > now + 60_000 ||
    !record(windows) ||
    !Object.values(windows).some(
      (w) => record(w) && finite(w.usedPercent) && w.usedPercent >= 0 && w.usedPercent <= 100,
    ) ||
    shouldRunOpenDesignRenewal(answer)
  )
    return fail("current-usage");
  const after = await credentials();
  if (!after) return fail("credentials");
  if (!activeMatches(after)) return fail("active-inference");
  const bound = after.find(
    (e) =>
      e.id === cookies[0].id &&
      e.integrationID === "opendesign" &&
      e.active === false &&
      e.value?.type === "session-cookie" &&
      e.value.quotaOnly === true &&
      e.value.cookie === "" &&
      e.value.workspaceID === cookies[0].value.workspaceID,
  );
  if (!bound) return fail("inactive-quota-cookie");
  return { ok: true, guard: "adoption-ready" };
}
