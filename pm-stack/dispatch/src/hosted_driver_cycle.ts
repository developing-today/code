import { randomUUID } from "node:crypto";
import { outboundTimeout } from "./fetchTimeout.ts";

export const DEFAULT_PM_DISPATCH_HOSTED_URL =
  "https://pm-dispatch-hosted.developing-today.workers.dev";

export type DoorBody = Record<string, unknown>;
export type DoorFetch = (input: string | URL | Request, init?: RequestInit) => Promise<Response>;

export interface LaptopDriverProbeOptions {
  baseUrl?: string;
  token: string;
  fetcher?: DoorFetch;
  now?: () => Date;
  cycleId?: () => string;
}

export interface LaptopDriverProbeResult {
  status: number;
  body: DoorBody;
}

function objectBody(value: unknown): DoorBody {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as DoorBody)
    : {};
}

async function doorRequest(
  fetcher: DoorFetch,
  baseUrl: string,
  token: string,
  path: string,
  method: "GET" | "POST",
  body?: DoorBody,
): Promise<{ status: number; body: DoorBody }> {
  const response = await fetcher(`${baseUrl}${path}`, {
    method,
    headers: {
      authorization: `Bearer ${token}`,
      "content-type": "application/json",
    },
    ...(body ? { body: JSON.stringify(body) } : {}),
    signal: outboundTimeout(),
  });
  let decoded: unknown;
  try {
    decoded = await response.json();
  } catch {
    decoded = {};
  }
  return { status: response.status, body: objectBody(decoded) };
}

/**
 * Run one local pm-dispatch lease/cycle probe through the hosted door.
 * This operation deliberately does not inspect or launch jobs; null
 * counts mark it as a control-plane probe rather than a wake evaluation.
 * The hosted Worker remains authoritative and refuses pre-emption.
 */
export async function runLaptopDriverProbe(
  options: LaptopDriverProbeOptions,
): Promise<LaptopDriverProbeResult> {
  const baseUrl = (options.baseUrl ?? DEFAULT_PM_DISPATCH_HOSTED_URL).replace(/\/+$/, "");
  const token = options.token.trim();
  if (!token) return { status: 503, body: { error: "laptop driver token is empty" } };

  const fetcher = options.fetcher ?? fetch;
  const now = options.now ?? (() => new Date());
  const makeCycleId = options.cycleId ?? (() => `laptop-probe-${Date.now()}-${randomUUID()}`);

  let current: { status: number; body: DoorBody };
  try {
    current = await doorRequest(fetcher, baseUrl, token, "/driver", "GET");
  } catch {
    return { status: 502, body: { error: "hosted driver door could not be read" } };
  }
  if (current.status !== 200) {
    return {
      status: 502,
      body: { error: "hosted driver door returned an unreadable status", status: current.status },
    };
  }

  const holder = typeof current.body.holder === "string" ? current.body.holder : null;
  if (holder !== null) {
    return {
      status: 409,
      body: { claimed: false, holder, reason: "a live driver already holds the lease" },
    };
  }

  const startedAt = now().toISOString();
  let claim: { status: number; body: DoorBody };
  try {
    claim = await doorRequest(fetcher, baseUrl, token, "/driver/claim", "POST", {
      driver: "laptop",
      cadence_minutes: 15,
    });
  } catch {
    return { status: 502, body: { error: "hosted driver lease claim failed" } };
  }
  if (claim.status === 409) {
    return {
      status: 409,
      body: {
        claimed: false,
        holder: typeof claim.body.holder === "string" ? claim.body.holder : null,
        reason: "another driver won the lease claim",
      },
    };
  }
  if (claim.body.claimed !== true) {
    return {
      status: claim.status === 200 ? 409 : 502,
      body: {
        claimed: false,
        holder: typeof claim.body.holder === "string" ? claim.body.holder : null,
        reason: claim.status === 200 ? "another driver won the lease claim" : "driver lease claim was not confirmed",
      },
    };
  }
  if (claim.status !== 200) {
    let released = false;
    try {
      const release = await doorRequest(fetcher, baseUrl, token, "/driver/release", "POST", {
        driver: "laptop",
      });
      released = release.status === 200 && release.body.released === true;
    } catch {
      // Report the uncertain claim below; do not hide it behind a thrown fetch error.
    }
    return {
      status: 502,
      body: {
        error: "hosted driver lease claim returned an unexpected status",
        status: claim.status,
        released,
      },
    };
  }

  const cycleId = makeCycleId();
  let cycleRecorded = false;
  let cycleError: string | null = null;
  try {
    const record = await doorRequest(fetcher, baseUrl, token, "/cycles", "POST", {
      cycle_id: cycleId,
      driver: "laptop",
      started_at: startedAt,
      finished_at: now().toISOString(),
      evaluated: null,
      dispatch_due: null,
      stale: null,
      decisions: [],
      notes: "One-shot laptop pm-dispatch lease probe; this endpoint did not read, evaluate, or launch jobs.",
    });
    cycleRecorded = record.status === 201 && record.body.recorded === true;
    if (!cycleRecorded) cycleError = `cycle record refused (HTTP ${record.status})`;
  } catch {
    cycleError = "cycle record request failed";
  }

  let released = false;
  let releaseError: string | null = null;
  try {
    const release = await doorRequest(fetcher, baseUrl, token, "/driver/release", "POST", {
      driver: "laptop",
    });
    released = release.status === 200 && release.body.released === true;
    if (!released) releaseError = `driver lease release refused (HTTP ${release.status})`;
  } catch {
    releaseError = "driver lease release request failed";
  }

  if (!cycleRecorded || !released) {
    return {
      status: 502,
      body: { cycle_id: cycleId, recorded: cycleRecorded, released, error: cycleError ?? releaseError },
    };
  }
  return {
    status: 201,
    body: { cycle_id: cycleId, driver: "laptop", recorded: true, released: true },
  };
}
