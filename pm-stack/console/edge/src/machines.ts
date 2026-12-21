// The machines: their keys and enrollment, the Worker checks kept
// from the stateless part, and the queue-transport probe. Split out
// of edge.ts (#16255, slice 22); the Edge keeps it fed with what only
// it has, and forgets a removed machine's report through the host.
import type { Action } from "../../src/actions.ts";
import type { EdgeConfig, PublicKey } from "../../src/edge-proto.ts";
import { keyId, MAX_MACHINES, publicKey } from "../../src/edge-proto.ts";
import { json } from "../../src/http.ts";
import type { DirectClasses } from "./direct.ts";
import {
  ENROLL_CODE_ALPHABET,
  ENROLL_CODE_MS,
  KID,
  type EdgeOptions,
  type EnrollCode,
  type KV,
  type MachineKey,
} from "./edge-shared.ts";
import {
  makeIncidentGitHub,
  parseProbeState,
  parseQueueTransport,
  probeBroker,
  QUEUE_TRANSPORT_KEY,
  QUEUE_TRANSPORT_PROBE_KEY,
  QUEUE_TRANSPORT_REPO,
  runTransportPass,
  transportVerdict,
  type QueueTransport,
} from "./queue-transport.ts";
import { parseWorkerCheckSet, WORKER_CHECKS_KEY, type WorkerCheckSet } from "./worker-checks.ts";

/** What the machine store needs of the Edge: its store and clock, the
 * doors it was wired with, its audit log and scheduling, and word of a
 * machine's removal (the report state is the Edge's). */
export interface MachineHost {
  kv: KV;
  now: () => number;
  direct: EdgeOptions["direct"];
  transport: EdgeOptions["transport"];
  fetchImpl: typeof fetch;
  audit(entry: Record<string, unknown>): Promise<void>;
  config(): Promise<EdgeConfig | null>;
  mine(cfg: EdgeConfig | null): (DirectClasses & { table: Record<string, Action> }) | null;
  ready(): Promise<void>;
  schedule(cfg: EdgeConfig | null): Promise<void>;
  onFirstMachineRemoved(): void;
  onMachineRemoved(kid: string): void | Promise<void>;
}

export class MachineStore {
  constructor(private host: MachineHost) {}

  async enroll(req: Request): Promise<Response> {
    const key = publicKey(((await req.json().catch(() => null)) as { key?: unknown } | null)?.key);
    if (!key) return json({ error: "not a key" }, 400);
    const kid = await keyId(key);
    if (await this.host.kv.get(`revoked:${kid}`)) return json({ error: "that machine was removed" }, 410);
    await this.host.kv.put("key", { kid, jwk: key });
    return json({ ok: true });
  }

  /** The enrolled machine keys: the first machine's tunnel-learned key
   * under "key", then every owner-enrolled key under its `mkey:<kid>`. */
  async machineKeys(): Promise<{ kid: string; jwk: PublicKey }[]> {
    const keys: { kid: string; jwk: PublicKey }[] = [];
    const first = (await this.host.kv.get("key")) as { kid: string; jwk: PublicKey } | undefined;
    if (first && typeof first.kid === "string" && publicKey(first.jwk)) keys.push(first);
    const index = ((await this.host.kv.get("machines:index")) as string[] | undefined) ?? [];
    for (const kid of index) {
      if (keys.some((k) => k.kid === kid)) continue;
      const kept = (await this.host.kv.get(`mkey:${kid}`)) as MachineKey | undefined;
      if (kept && kept.kid === kid && publicKey(kept.jwk)) keys.push({ kid, jwk: kept.jwk });
    }
    return keys;
  }

  /** The key a report signed with, or undefined for a stranger. */
  async machineKey(kid: string): Promise<{ kid: string; jwk: PublicKey } | undefined> {
    return (await this.machineKeys()).find((k) => k.kid === kid);
  }

  /** Whether this key id is the first machine's tunnel-learned one. */
  async isFirstKey(kid: string): Promise<boolean> {
    const first = (await this.host.kv.get("key")) as { kid: string } | undefined;
    return first?.kid === kid;
  }

  /** A second machine enrolls with an enrollment code the owner minted
   * and its public key. The code is the approval: the owner made it on
   * the Machines screen for whoever holds the new machine. Single use;
   * a code unknown here, or past its time, enrolls nothing. */
  async enrollMachine(req: Request): Promise<Response> {
    const body = (await req.json().catch(() => null)) as { key?: unknown; code?: unknown } | null;
    const key = publicKey(body?.key);
    const code = typeof body?.code === "string" ? body.code.toUpperCase().trim() : "";
    if (!key || code === "") return json({ error: "a machine key and its enrollment code" }, 400);
    const kept = (await this.host.kv.get(`enroll:${code}`)) as EnrollCode | undefined;
    if (!kept || typeof kept.expires !== "number" || this.host.now() >= kept.expires) {
      if (kept) await this.host.kv.delete(`enroll:${code}`);
      return json({ error: "that code is not one the owner minted, or it ran out" }, 410);
    }
    const kid = await keyId(key);
    // Beside the first machine, so many and no more (edge-proto.ts): a
    // key already listed, or the first machine's own, is taken again.
    // The code is kept, so it can be used once one is removed.
    const listed = ((await this.host.kv.get("machines:index")) as string[] | undefined) ?? [];
    if (listed.length >= MAX_MACHINES && !listed.includes(kid) && !(await this.isFirstKey(kid))) {
      return json({ error: `the platform takes ${MAX_MACHINES} machines beside the first: remove one first` }, 409);
    }
    await this.host.kv.delete(`enroll:${code}`);
    // A fresh code is fresh approval, even for a key removed before.
    await this.host.kv.delete(`revoked:${kid}`);
    await this.host.kv.put(`mkey:${kid}`, {
      kid,
      jwk: key,
      enrolledAt: this.host.now(),
      by: kept.by,
    } satisfies MachineKey);
    // Enrolling the first machine's key changes nothing: its
    // tunnel-learned copy stays the record of it, and no second entry
    // is listed for it.
    if (!(await this.isFirstKey(kid))) {
      const index = new Set(((await this.host.kv.get("machines:index")) as string[] | undefined) ?? []);
      index.add(kid);
      await this.host.kv.put("machines:index", [...index].sort());
    }
    return json({ ok: true, kid });
  }

  /** The owner mints an enrollment code for a second machine: shown on
   * the Machines screen, typed on the machine, used once. */
  async mintEnrollCode(by: string): Promise<Response> {
    for (let attempt = 0; attempt < 3; attempt++) {
      const bytes = crypto.getRandomValues(new Uint8Array(6));
      let code = "";
      for (const b of bytes) code += ENROLL_CODE_ALPHABET[b % ENROLL_CODE_ALPHABET.length];
      if (await this.host.kv.get(`enroll:${code}`)) continue;
      const expires = this.host.now() + ENROLL_CODE_MS;
      await this.host.kv.put(`enroll:${code}`, { expires, by } satisfies EnrollCode);
      return json({ ok: true, code, expiresAt: new Date(expires).toISOString() });
    }
    return json({ error: "mint another code" }, 503);
  }

  /** The owner removes a machine: its key stops verifying, its last
   * report leaves the Machines screen, and the tunnel never learns it
   * again without a fresh enrollment code. What it reported stays in
   * the shared copies, as the app's state. */
  async removeMachine(kid: string, by: string): Promise<Response> {
    if (!KID.test(kid)) return json({ error: "not a machine" }, 400);
    if (!(await this.machineKey(kid))) return json({ error: "no such machine" }, 404);
    if (await this.isFirstKey(kid)) {
      await this.host.kv.delete("key");
      await this.host.kv.delete("host");
      // The shared section copies and their freshness stay: what the
      // removed machine reported is still the app's state until another
      // machine's reports replace it.
      this.host.onFirstMachineRemoved();
    } else {
      await this.host.kv.delete(`mkey:${kid}`);
      await this.host.kv.delete(`mhost:${kid}`);
      const index = new Set(((await this.host.kv.get("machines:index")) as string[] | undefined) ?? []);
      index.delete(kid);
      await this.host.kv.put("machines:index", [...index].sort());
      await this.host.onMachineRemoved(kid);
    }
    await this.host.kv.put(`revoked:${kid}`, { at: this.host.now(), by });
    await this.host.audit({
      at: new Date(this.host.now()).toISOString(),
      by,
      action: "machine.remove",
      kid,
      phase: "done",
      ok: true,
    });
    return json({ ok: true, removed: kid });
  }
  /** The stateless part's round of Worker checks (#15793): it asks
   * each bound Worker by its service binding and hands the set here
   * to keep. Only a set in the shape worker-checks.ts writes is
   * kept; anything else is refused, so the health answer never
   * shows a shape it cannot vouch for. */
  async workerChecksStore(req: Request): Promise<Response> {
    const set = parseWorkerCheckSet(await req.json().catch(() => null));
    if (!set) return json({ error: "not a worker-check set" }, 400);
    await this.host.kv.put(WORKER_CHECKS_KEY, set);
    return json({ ok: true });
  }

  /** The last set of Worker checks kept, or null before the first
   * round has run (or when what is stored is not a set). */
  async lastWorkerChecks(): Promise<WorkerCheckSet | null> {
    return parseWorkerCheckSet(await this.host.kv.get(WORKER_CHECKS_KEY));
  }

  /** One queue-transport probe pass (#13503 slice 2, #16242): the
   * stateless part's scheduled tick asks this object to probe the
   * broker itself — the retired queue-transport-alert Worker's job,
   * taken over. The pass advances the kept probe state, files or
   * comments the GitHub incident and enqueues the recovery triage
   * task through this side's own doors (its GitHub token, its queue
   * door), and leaves the verdict the health answer shows and the
   * alarm tells the owner from. A probe that cannot authenticate
   * itself is skipped and keeps nothing new: a watchdog that cannot
   * ask does not alert. */
  async queueTransportProbe(): Promise<Response> {
    const transport = this.host.transport;
    if (!transport) return json({ ok: true, skipped: "queue transport watch not configured" });
    const probe = await probeBroker(this.host.fetchImpl, transport);
    if ("skipped" in probe) return json({ ok: true, skipped: probe.skipped });
    const now = this.host.now();
    const repo = transport.repo ?? QUEUE_TRANSPORT_REPO;
    const cfg = await this.host.config();
    const github =
      this.host.direct?.enabled === true && this.host.direct.githubToken
        ? makeIncidentGitHub(this.host.direct.githubToken, repo, this.host.fetchImpl, this.host.direct.githubApi)
        : null;
    const direct = cfg ? this.host.mine(cfg) : null;
    const enqueue = direct
      ? async (packet: unknown) => {
          const res = await direct.queueEnqueue(packet);
          if (res.code !== 0) throw new Error(res.stderr || "the queue store refused the triage task");
        }
      : null;
    const prev = parseProbeState(await this.host.kv.get(QUEUE_TRANSPORT_PROBE_KEY));
    const pass = await runTransportPass(prev, probe, { github, enqueue }, now, {
      repo,
      probeDesc: `GET ${transport.brokerUrl}/healthz through Cloudflare Access, from the PM console edge`,
    });
    await this.host.kv.put(QUEUE_TRANSPORT_PROBE_KEY, pass.state);
    const verdict = transportVerdict(pass.state, now, repo);
    await this.host.kv.put(QUEUE_TRANSPORT_KEY, verdict);
    await this.host.ready();
    await this.host.schedule(cfg);
    return json({ ok: true, event: pass.event, status: verdict.status, errors: pass.errors });
  }

  /** The last queue-transport verdict kept, or null before the first
   * scheduled probe has run (or when what is stored is not one). */
  async lastQueueTransport(): Promise<QueueTransport | null> {
    return parseQueueTransport(await this.host.kv.get(QUEUE_TRANSPORT_KEY));
  }
}
