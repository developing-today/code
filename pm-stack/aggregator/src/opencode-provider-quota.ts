import type { QuotaProviderResult } from "./quota-gather-map.ts";

export interface OpenCodeServerAuth {
  username: string;
  password: string;
}

/** The managed-store keeper is compatibility maintenance only: a server
 * response is authoritative even when it reports an HTTP or schema error.
 * Only a request that fails before receiving an HTTP response permits the
 * compatibility path. */
export function shouldRunOpenDesignRenewal(serverQuota: QuotaProviderResult | null): boolean {
  return serverQuota === null;
}

function serverQuotaError(providerId: string, error: string): QuotaProviderResult {
  return {
    providerId,
    providerName: providerId === "opendesign" ? "Open Design" : providerId,
    ok: false,
    configured: true,
    usage: null,
    fetchedAt: Date.now(),
    error,
  };
}

export interface OpenCodeProviderQuotaOptions {
  baseUrl: string;
  auth: OpenCodeServerAuth;
  providerId: string;
  fetchImpl?: typeof fetch;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/**
 * Ask OpenCode to answer one provider quota request with its own credential.
 * A null result means the request failed before receiving an HTTP response;
 * only that transport failure allows the caller to use its compatibility
 * source. HTTP and schema errors remain authoritative error results.
 */
export async function fetchOpenCodeProviderQuota(
  options: OpenCodeProviderQuotaOptions,
): Promise<QuotaProviderResult | null> {
  const fetchImpl = options.fetchImpl ?? fetch;
  const token = Buffer.from(`${options.auth.username}:${options.auth.password}`).toString("base64");
  let response: Response;
  try {
    response = await fetchImpl(
      `${options.baseUrl.replace(/\/+$/, "")}/api/experimental/credential/provider/${encodeURIComponent(options.providerId)}/quota`,
      {
        headers: { Accept: "application/json", Authorization: `Basic ${token}` },
        signal: AbortSignal.timeout(20_000),
      },
    );
  } catch {
    return null;
  }
  if (!response.ok) {
    return serverQuotaError(options.providerId, `OpenCode provider quota returned HTTP ${response.status}`);
  }

  let body: unknown;
  try {
    body = await response.json();
  } catch {
    return serverQuotaError(options.providerId, "OpenCode provider quota returned invalid JSON");
  }
  const data = isRecord(body) && isRecord(body.data) ? body.data : null;
  if (
    !data ||
    data.providerId !== options.providerId ||
    typeof data.providerName !== "string" ||
    typeof data.ok !== "boolean" ||
    typeof data.configured !== "boolean" ||
    typeof data.fetchedAt !== "number" ||
    !(data.usage === null || isRecord(data.usage)) ||
    (data.error !== undefined && data.error !== null && typeof data.error !== "string")
  ) {
    return serverQuotaError(options.providerId, "OpenCode provider quota returned an invalid response");
  }
  // The server schema uses null for no error; our internal result uses an
  // optional string. Normalize at the boundary rather than leaking null.
  if (data.error === null) {
    const { error: _error, ...result } = data;
    return result as unknown as QuotaProviderResult;
  }
  return data as unknown as QuotaProviderResult;
}
