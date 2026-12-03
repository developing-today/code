// Read the authoritative ainventory registry through fleet-hosted's
// authenticated, fixed D1 route. The AA facts remain on Turso.
import { resolveBwsSecret } from "./secrets.ts";
import { FEED_DOOR_DEFAULT_URL, FEED_DOOR_TOKEN_NAME } from "./feed-publisher.ts";

export interface AinventorySourceRow {
  importBatch: string;
  name: string | null;
  importedAt: string | null;
  driveModifiedAt: string | null;
}

export const AINVENTORY_SOURCES_PATH = "/v1/feed/ainventory-sources";

type FetchImpl = (url: string, init: RequestInit) => Promise<Response>;

function isSourceRow(value: unknown): value is AinventorySourceRow {
  if (typeof value !== "object" || value === null) return false;
  const row = value as Record<string, unknown>;
  return typeof row.importBatch === "string" &&
    /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(row.importBatch) &&
    (row.name === null || typeof row.name === "string") &&
    (row.importedAt === null || typeof row.importedAt === "string") &&
    (row.driveModifiedAt === null || typeof row.driveModifiedAt === "string");
}

export async function fetchAinventorySources(deps: {
  token: string;
  baseUrl?: string;
  fetchImpl?: FetchImpl;
}): Promise<AinventorySourceRow[]> {
  const fetchImpl = deps.fetchImpl ?? fetch;
  const baseUrl = (deps.baseUrl ?? FEED_DOOR_DEFAULT_URL).replace(/\/+$/, "");
  const response = await fetchImpl(`${baseUrl}${AINVENTORY_SOURCES_PATH}`, {
    method: "GET",
    headers: { authorization: `Bearer ${deps.token}` },
    signal: AbortSignal.timeout(30_000),
  });
  if (!response.ok) throw new Error(`fleet-config source read failed (HTTP ${response.status})`);
  let body: unknown;
  try { body = await response.json(); } catch { throw new Error("fleet-config source read returned malformed JSON"); }
  if (typeof body !== "object" || body === null ||
      (body as Record<string, unknown>).route !== "fleet-config-ainventory-sources" ||
      !Array.isArray((body as Record<string, unknown>).batches) ||
      !(body as { batches: unknown[] }).batches.every(isSourceRow)) {
    throw new Error("fleet-config source read returned a malformed batch list");
  }
  return (body as { batches: AinventorySourceRow[] }).batches;
}

let sourceTokenPromise: Promise<string | null> | null = null;
export async function getAinventorySources(): Promise<AinventorySourceRow[]> {
  if (!sourceTokenPromise) {
    const pending = resolveBwsSecret(FEED_DOOR_TOKEN_NAME);
    sourceTokenPromise = pending;
    void pending.then(
      (token) => { if (!token && sourceTokenPromise === pending) sourceTokenPromise = null; },
      () => { if (sourceTokenPromise === pending) sourceTokenPromise = null; },
    );
  }
  const token = await sourceTokenPromise;
  if (!token) throw new Error("fleet-config source credential unavailable");
  return fetchAinventorySources({
    token,
    baseUrl: process.env.FLEET_FEED_DOOR_URL ?? FEED_DOOR_DEFAULT_URL,
  });
}
