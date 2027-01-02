// Shared business logic for hosted fleet binary parity domains (P1-5) and
// typed host/commander/pool mutations. Used 1:1 by HTTP routes
// (src/routes/fleet-parity.ts, src/routes/hosts.ts) and MCP tools
// (src/extended-mcp-tools.ts, src/mcp-tools.ts).

import type { AuthDeps } from "./auth.ts";
import { requireBridgeOp } from "./bridge.ts";
import { FailClosed } from "./errors.ts";
import { fleetParityStoreFrom } from "./fleet-parity-store.ts";
import { ALLOWLISTED_WORKFLOWS, validateRepoName, validateWorkflowDispatch } from "./github.ts";
import { dispatchHostAction, hostsStoreFrom, telemetryStoreFrom } from "./host-dispatch.ts";
import {
  type HostCheckinInput,
  type HostPool,
  type HostRecord,
  type HostTransport,
  type HostTransportKind,
  type HostsStore,
  registerOrCheckinHost,
} from "./hosts.ts";
import { buildQueueEnv } from "./queue-composites.ts";
import { executeQueueVerb } from "./queue.ts";
import type { JsonObject } from "./queue-validate.ts";
import { b64urlToBytes, importStampVerifyKeys, parseStampSig, verifyStamp } from "./stamp-sig.ts";

export interface ParityCallerScope {
  agentId: string;
  bindingId: string;
  repos: readonly string[];
}

export function isRepoAllowed(repo: string, allowedRepos: readonly string[]): boolean {
  if (allowedRepos.includes(repo)) return true;
  if (allowedRepos.includes("*")) return true;
  return false;
}

export interface TestProfileDef {
  workflowId: (typeof ALLOWLISTED_WORKFLOWS)[number];
  description: string;
  allowedRefPattern: RegExp;
  allowedInputKeys: readonly string[];
}

export const TEST_PROFILES: Readonly<Record<string, TestProfileDef>> = {
  "hosted-worker-tests": {
    workflowId: "fleet-hosted-worker-tests.yml",
    description: "Run hosted Fleet worker unit and typecheck tests.",
    allowedRefPattern: /^[A-Za-z0-9._/-]+$/,
    allowedInputKeys: ["filter", "sha"],
  },
  "mcpx-worker-tests": {
    workflowId: "mcpx-worker-tests.yml",
    description: "Run MCPX worker unit and typecheck tests.",
    allowedRefPattern: /^[A-Za-z0-9._/-]+$/,
    allowedInputKeys: ["filter", "sha"],
  },
  "github-backup-tests": {
    workflowId: "github-backup-tests.yml",
    description: "Run Git replica and backup tests.",
    allowedRefPattern: /^[A-Za-z0-9._/-]+$/,
    allowedInputKeys: ["filter", "sha"],
  },
  "github-ci-worker-tests": {
    workflowId: "github-ci-worker-tests.yml",
    description: "Run GitHub CI mirror worker tests.",
    allowedRefPattern: /^[A-Za-z0-9._/-]+$/,
    allowedInputKeys: ["filter", "sha"],
  },
  "fleet-command": {
    workflowId: "fleet-command.yml",
    description: "Dispatch a typed fleet-command workflow run.",
    allowedRefPattern: /^[A-Za-z0-9._/-]+$/,
    allowedInputKeys: ["command", "sha"],
  },
};

export interface DeployUnitDef {
  name: string;
  paths: readonly string[];
  workflow: string;
}

export const DEPLOY_UNITS: readonly DeployUnitDef[] = [
  {
    name: "fleet-hosted",
    paths: ["pkgs/fleet/hosted-worker/", "pkgs/hosted-primitives/"],
    workflow: "fleet-hosted-deploy.yml",
  },
  { name: "mcpx", paths: ["pkgs/mcpx/worker/", "pkgs/hosted-primitives/"], workflow: "mcpx-auto-release.yml" },
  { name: "pm-service", paths: ["pm-stack/pm-service/", "pkgs/hosted-primitives/"], workflow: "pm-service-deploy.yml" },
  {
    name: "pm-console-edge",
    paths: ["pm-stack/console/edge/", "pm-stack/console/public/"],
    workflow: "pm-console-edge-deploy.yml",
  },
  { name: "pm-console-android", paths: ["pm-stack/console/android/"], workflow: "pm-console-android.yml" },
  {
    name: "desktop-commander",
    paths: ["pkgs/desktop-commander/worker/"],
    workflow: "desktop-commander-auto-release.yml",
  },
];

export function getDeployRegistry(): Record<string, unknown> {
  return { ok: true, units: DEPLOY_UNITS };
}

export function computeDeployPlan(pathsRaw: unknown): Record<string, unknown> {
  const paths = Array.isArray(pathsRaw) ? pathsRaw.filter((p): p is string => typeof p === "string") : [];
  const affected = DEPLOY_UNITS.filter((u) => paths.some((p) => u.paths.some((prefix) => p.startsWith(prefix))));
  return { ok: true, paths_count: paths.length, affected_units: affected };
}

// ── Orgs (real GitHub App installations + D1/memory cache; zero hardcoded literals) ─

export async function syncFleetOrgs(deps: AuthDeps, nowIso?: string): Promise<Record<string, unknown>> {
  if (!deps.githubMcp?.listOrgs) {
    throw new FailClosed(
      503,
      "github_not_configured",
      "this deployment has no GitHub App MCP surface configured for org sync; failing closed",
    );
  }
  const stamp = nowIso ?? new Date(deps.now?.() ?? Date.now()).toISOString();
  const orgs = await deps.githubMcp.listOrgs();
  await fleetParityStoreFrom(deps).saveOrgs(orgs, stamp);
  return {
    ok: true,
    source: "github_live",
    stale: false,
    synced_at: stamp,
    count: orgs.length,
    orgs,
  };
}

export async function listFleetOrgs(
  deps: AuthDeps,
  opts: { cachedOnly?: boolean } = {},
  nowIso?: string,
): Promise<Record<string, unknown>> {
  const store = fleetParityStoreFrom(deps);
  const stamp = nowIso ?? new Date(deps.now?.() ?? Date.now()).toISOString();
  if (!opts.cachedOnly && deps.githubMcp?.listOrgs) {
    try {
      const orgs = await deps.githubMcp.listOrgs();
      await store.saveOrgs(orgs, stamp);
      return {
        ok: true,
        source: "github_live",
        stale: false,
        synced_at: stamp,
        count: orgs.length,
        orgs,
      };
    } catch (err) {
      const cached = await store.listCachedOrgs();
      return {
        ok: true,
        source: "cache",
        stale: true,
        synced_at: cached.synced_at,
        count: cached.orgs.length,
        orgs: cached.orgs,
        warning: err instanceof Error ? err.message : String(err),
      };
    }
  }
  const cached = await store.listCachedOrgs();
  return {
    ok: true,
    source: "cache",
    stale: cached.synced_at === null,
    synced_at: cached.synced_at,
    count: cached.orgs.length,
    orgs: cached.orgs,
  };
}

// ── Cert / PKI (real WebCrypto Ed25519 + stamp-sig; never exports private keys) ─

const VALID_CERT_ROLES = new Set(["root", "issuer", "leaf", "client", "host"]);

export function getCertAlgorithms(): Record<string, unknown> {
  return {
    ok: true,
    algorithms: ["Ed25519", "ECDSA-P256-SHA256", "ECDSA-P384-SHA384", "RSA-PSS-SHA256"],
  };
}

export function getCertProfile(roleRaw: unknown): Record<string, unknown> {
  const role = typeof roleRaw === "string" && roleRaw.trim() ? roleRaw.trim() : "leaf";
  if (!VALID_CERT_ROLES.has(role)) {
    throw new FailClosed(400, "invalid_args", `role must be one of: ${[...VALID_CERT_ROLES].join(", ")}`);
  }
  return {
    ok: true,
    role,
    key_algorithm: "Ed25519",
    max_ttl_days: role === "root" ? 3650 : role === "issuer" ? 730 : 90,
    san_required: role === "leaf" || role === "host",
  };
}

async function sha256BytesHex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

function decodeStrictBase64(b64: string): Uint8Array {
  const clean = b64.replace(/\s+/g, "");
  if (clean.length === 0 || clean.length % 4 !== 0 || !/^[A-Za-z0-9+/]+={0,2}$/.test(clean)) {
    throw new FailClosed(400, "invalid_cert_input", "PEM body is not valid base64");
  }
  let bin: string;
  try {
    bin = atob(clean);
  } catch {
    throw new FailClosed(400, "invalid_cert_input", "PEM body failed base64 decoding");
  }
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export async function getCertInventory(deps: AuthDeps): Promise<Record<string, unknown>> {
  const verifyKeys: Array<{
    key_id: string;
    scope: "stamp" | "direct_read";
    algorithm: string;
    byte_length: number;
    sha256_fingerprint: string;
  }> = [];

  if (deps.config.stamp.verifyKeys) {
    for (const [keyId, bytes] of deps.config.stamp.verifyKeys.entries()) {
      verifyKeys.push({
        key_id: keyId,
        scope: "stamp",
        algorithm: "Ed25519",
        byte_length: bytes.length,
        sha256_fingerprint: await sha256BytesHex(bytes),
      });
    }
  }
  if (deps.config.directRead?.verifyKeys) {
    for (const [keyId, bytes] of deps.config.directRead.verifyKeys.entries()) {
      verifyKeys.push({
        key_id: keyId,
        scope: "direct_read",
        algorithm: "Ed25519",
        byte_length: bytes.length,
        sha256_fingerprint: await sha256BytesHex(bytes),
      });
    }
  }

  const hosts = await hostsStoreFrom(deps).listHosts();
  const hostCredentialRefs: Array<{
    host_id: string;
    transport_id: string;
    transport_kind: HostTransportKind;
    ssh_key_secret?: string;
    pinned_host_key?: string;
    access_client_id_secret?: string;
    access_client_secret_secret?: string;
    bearer_secret?: string;
  }> = [];
  for (const h of hosts) {
    for (const t of h.transports) {
      if (
        t.ssh_key_secret ||
        t.pinned_host_key ||
        t.access_client_id_secret ||
        t.access_client_secret_secret ||
        t.bearer_secret
      ) {
        hostCredentialRefs.push({
          host_id: h.host_id,
          transport_id: t.id,
          transport_kind: t.kind,
          ...(t.ssh_key_secret ? { ssh_key_secret: t.ssh_key_secret } : {}),
          ...(t.pinned_host_key ? { pinned_host_key: t.pinned_host_key } : {}),
          ...(t.access_client_id_secret ? { access_client_id_secret: t.access_client_id_secret } : {}),
          ...(t.access_client_secret_secret ? { access_client_secret_secret: t.access_client_secret_secret } : {}),
          ...(t.bearer_secret ? { bearer_secret: t.bearer_secret } : {}),
        });
      }
    }
  }

  return {
    ok: true,
    stamp_signing_key_id: deps.config.stamp.signing?.keyId ?? null,
    direct_read_signing_key_id: deps.config.directRead?.signing.keyId ?? null,
    verify_keys: verifyKeys,
    host_credential_refs: hostCredentialRefs,
  };
}

function lookupConfiguredVerifyKey(
  deps: AuthDeps,
  keyId: string,
): { scope: "stamp" | "direct_read"; bytes: Uint8Array } | null {
  const stampBytes = deps.config.stamp.verifyKeys?.get(keyId);
  if (stampBytes) return { scope: "stamp", bytes: stampBytes };
  const drBytes = deps.config.directRead?.verifyKeys.get(keyId);
  if (drBytes) return { scope: "direct_read", bytes: drBytes };
  return null;
}

export async function explainCertInput(
  deps: AuthDeps,
  args: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  if (typeof args.pem === "string" && args.pem.trim()) {
    const pem = args.pem.trim();
    const match = /^-----BEGIN ([A-Z0-9 _-]+)-----\r?\n([\s\S]+?)\r?\n-----END \1-----$/.exec(pem);
    if (!match) {
      throw new FailClosed(400, "invalid_cert_input", "pem must contain a well-formed BEGIN/END PEM block");
    }
    const label = match[1]!;
    const der = decodeStrictBase64(match[2]!);
    if (der.length === 0) {
      throw new FailClosed(400, "invalid_cert_input", "decoded PEM DER payload is empty");
    }
    const isAsn1Sequence = der[0] === 0x30;
    const isPrivate = /PRIVATE/i.test(label);
    return {
      ok: true,
      format: "pem",
      pem_label: label,
      is_private_material: isPrivate,
      der_bytes: der.length,
      asn1_sequence: isAsn1Sequence,
      sha256_fingerprint: await sha256BytesHex(der),
    };
  }

  if (typeof args.stamp_sig === "string" && args.stamp_sig.trim()) {
    const parsed = parseStampSig(args.stamp_sig.trim());
    if ("status" in parsed) {
      throw new FailClosed(
        400,
        "invalid_cert_input",
        `malformed stamp_sig (${parsed.status}: ${"reason" in parsed ? parsed.reason : "invalid"})`,
      );
    }
    const found = lookupConfiguredVerifyKey(deps, parsed.keyId);
    return {
      ok: true,
      format: "stamp_sig",
      version: "v1",
      algorithm: "Ed25519",
      key_id: parsed.keyId,
      signature_bytes: parsed.signature.length,
      configured_verify_key: found !== null,
      configured_scope: found?.scope ?? null,
    };
  }

  if (typeof args.public_key_b64url === "string" && args.public_key_b64url.trim()) {
    let bytes: Uint8Array;
    try {
      bytes = b64urlToBytes(args.public_key_b64url.trim());
    } catch {
      throw new FailClosed(400, "invalid_cert_input", "public_key_b64url is not valid base64url");
    }
    if (bytes.length !== 32) {
      throw new FailClosed(400, "invalid_cert_input", `Ed25519 raw public key must be 32 bytes (got ${bytes.length})`);
    }
    const fingerprint = await sha256BytesHex(bytes);
    const matchingKeyIds: string[] = [];
    if (deps.config.stamp.verifyKeys) {
      for (const [kid, kbytes] of deps.config.stamp.verifyKeys.entries()) {
        if ((await sha256BytesHex(kbytes)) === fingerprint) matchingKeyIds.push(`stamp:${kid}`);
      }
    }
    if (deps.config.directRead?.verifyKeys) {
      for (const [kid, kbytes] of deps.config.directRead.verifyKeys.entries()) {
        if ((await sha256BytesHex(kbytes)) === fingerprint) matchingKeyIds.push(`direct_read:${kid}`);
      }
    }
    return {
      ok: true,
      format: "ed25519_raw_public_key",
      algorithm: "Ed25519",
      byte_length: bytes.length,
      sha256_fingerprint: fingerprint,
      matching_configured_keys: matchingKeyIds,
    };
  }

  if (typeof args.key_id === "string" && args.key_id.trim()) {
    const keyId = args.key_id.trim();
    const found = lookupConfiguredVerifyKey(deps, keyId);
    if (!found) {
      throw new FailClosed(404, "cert_key_not_found", `verify key '${keyId}' is not configured`);
    }
    return {
      ok: true,
      format: "configured_verify_key",
      key_id: keyId,
      scope: found.scope,
      algorithm: "Ed25519",
      byte_length: found.bytes.length,
      sha256_fingerprint: await sha256BytesHex(found.bytes),
    };
  }

  throw new FailClosed(400, "invalid_cert_input", "provide one of: pem, stamp_sig, public_key_b64url, or key_id");
}

export async function verifyCertSignature(
  deps: AuthDeps,
  args: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  // Mode 1: Stamp provenance verification via src/stamp-sig.ts
  if (args.provenance && typeof args.provenance === "object" && !Array.isArray(args.provenance)) {
    const provenance = args.provenance as Record<string, unknown>;
    const verifyKeys = deps.config.stamp.verifyKeys ? await importStampVerifyKeys(deps.config.stamp.verifyKeys) : null;
    const verification = await verifyStamp(provenance, verifyKeys);
    return {
      ok: true,
      mode: "stamp",
      verified: verification.status === "verified",
      verification,
    };
  }

  // Mode 2: Raw WebCrypto Ed25519 signature verification
  if (typeof args.message === "string" && typeof args.signature_b64url === "string") {
    let sigBytes: Uint8Array;
    try {
      sigBytes = b64urlToBytes(args.signature_b64url.trim());
    } catch {
      throw new FailClosed(400, "invalid_cert_input", "signature_b64url is not valid base64url");
    }
    if (sigBytes.length !== 64) {
      throw new FailClosed(400, "invalid_cert_input", `Ed25519 signature must be 64 bytes (got ${sigBytes.length})`);
    }

    let pubBytes: Uint8Array | null = null;
    let resolvedKeyId: string | null = null;
    if (typeof args.public_key_b64url === "string" && args.public_key_b64url.trim()) {
      try {
        pubBytes = b64urlToBytes(args.public_key_b64url.trim());
      } catch {
        throw new FailClosed(400, "invalid_cert_input", "public_key_b64url is not valid base64url");
      }
      if (pubBytes.length !== 32) {
        throw new FailClosed(400, "invalid_cert_input", `Ed25519 public key must be 32 bytes (got ${pubBytes.length})`);
      }
    } else if (typeof args.key_id === "string" && args.key_id.trim()) {
      resolvedKeyId = args.key_id.trim();
      const found = lookupConfiguredVerifyKey(deps, resolvedKeyId);
      if (!found) {
        throw new FailClosed(404, "cert_key_not_found", `verify key '${resolvedKeyId}' is not configured`);
      }
      pubBytes = found.bytes;
    } else {
      throw new FailClosed(400, "invalid_cert_input", "ed25519 verification requires public_key_b64url or key_id");
    }

    let msgBytes: Uint8Array;
    if (args.encoding === "base64url") {
      try {
        msgBytes = b64urlToBytes(args.message);
      } catch {
        throw new FailClosed(400, "invalid_cert_input", "message is not valid base64url");
      }
    } else {
      msgBytes = new TextEncoder().encode(args.message);
    }

    const pubKey = await crypto.subtle.importKey("raw", pubBytes as BufferSource, { name: "Ed25519" }, false, [
      "verify",
    ]);
    const verified = await crypto.subtle.verify(
      { name: "Ed25519" },
      pubKey,
      sigBytes as BufferSource,
      msgBytes as BufferSource,
    );
    return {
      ok: true,
      mode: "ed25519",
      algorithm: "Ed25519",
      verified,
      key_id: resolvedKeyId,
      public_key_sha256: await sha256BytesHex(pubBytes),
    };
  }

  throw new FailClosed(
    400,
    "invalid_cert_input",
    "provide either { provenance } or { message, signature_b64url, key_id | public_key_b64url }",
  );
}

export async function runCertDoctor(deps: AuthDeps): Promise<Record<string, unknown>> {
  const checks: Array<{ name: string; ok: boolean; detail: string }> = [];
  const warnings: string[] = [];

  const stampSigning = deps.config.stamp.signing;
  const stampVerify = deps.config.stamp.verifyKeys;
  const hasSigning = stampSigning !== null;
  const hasVerify = stampVerify !== null && stampVerify.size > 0;

  checks.push({
    name: "stamp_signing_configured",
    ok: hasSigning,
    detail: hasSigning ? `signing key_id=${stampSigning.keyId}` : "no STAMP_SIGNING_KEY_PKCS8 configured",
  });
  if (!hasSigning) warnings.push("stamp signing key is not configured");

  checks.push({
    name: "stamp_verify_keys_configured",
    ok: hasVerify,
    detail: hasVerify ? `${stampVerify.size} verify key(s) configured` : "no STAMP_VERIFY_KEYS_JSON configured",
  });
  if (!hasVerify) warnings.push("stamp verify keys are not configured");

  if (hasSigning) {
    const signingInVerify = Boolean(stampVerify?.has(stampSigning.keyId));
    checks.push({
      name: "stamp_signing_key_in_verify_set",
      ok: signingInVerify,
      detail: signingInVerify
        ? `signing key_id=${stampSigning.keyId} is present in verify set`
        : `signing key_id=${stampSigning.keyId} is missing from STAMP_VERIFY_KEYS_JSON`,
    });
    if (!signingInVerify) warnings.push(`signing key '${stampSigning.keyId}' missing from verify set`);
  }

  if (deps.config.directRead) {
    const drKeyId = deps.config.directRead.signing.keyId;
    const drMatched = deps.config.directRead.verifyKeys.has(drKeyId);
    checks.push({
      name: "direct_read_keys_consistent",
      ok: drMatched,
      detail: drMatched
        ? `direct-read signing key_id=${drKeyId} is present in direct-read verify set`
        : `direct-read signing key_id=${drKeyId} missing from DIRECT_READ_VERIFY_KEYS_JSON`,
    });
    if (!drMatched) warnings.push(`direct-read signing key '${drKeyId}' missing from verify set`);
  }

  // Genuine WebCrypto Ed25519 self-check (extractable: false so private key is never exportable)
  let webcryptoOk = false;
  let webcryptoDetail = "";
  try {
    const kp = (await crypto.subtle.generateKey({ name: "Ed25519" }, false, ["sign", "verify"])) as CryptoKeyPair;
    const probe = new TextEncoder().encode("fleet-cert-doctor-probe");
    const sig = await crypto.subtle.sign({ name: "Ed25519" }, kp.privateKey, probe);
    webcryptoOk = await crypto.subtle.verify({ name: "Ed25519" }, kp.publicKey, sig, probe);
    webcryptoDetail = webcryptoOk ? "WebCrypto Ed25519 sign+verify passed" : "WebCrypto Ed25519 verify returned false";
  } catch (err) {
    webcryptoOk = false;
    webcryptoDetail = `WebCrypto Ed25519 self-check error: ${err instanceof Error ? err.message : String(err)}`;
  }
  checks.push({ name: "webcrypto_ed25519_selfcheck", ok: webcryptoOk, detail: webcryptoDetail });

  return {
    ok: checks.every((c) => c.ok),
    webcrypto_ready: webcryptoOk,
    checks,
    warnings,
  };
}

// ── Agent Intake & Shortlist ────────────────────────────────────────────────

export function getAgentKinds(): Record<string, unknown> {
  return {
    ok: true,
    kinds: ["opencode", "claude", "codex", "gemini", "antigravity", "host", "http-connector"],
  };
}

export async function runAgentDoctor(deps: AuthDeps): Promise<Record<string, unknown>> {
  const store = hostsStoreFrom(deps);
  const telemetry = telemetryStoreFrom(deps);
  const parity = fleetParityStoreFrom(deps);
  const [hosts, pools, shortlist, cachedOrgs] = await Promise.all([
    store.listHosts(),
    store.listPools(),
    parity.listShortlist(),
    parity.listCachedOrgs(),
  ]);
  return {
    ok: true,
    hosts_total: hosts.length,
    hosts_online: hosts.filter((h) => h.status === "online").length,
    pools_total: pools.length,
    telemetry_backend: telemetry.backend,
    queue_configured: !!deps.queueStore,
    bridge_configured: !!deps.bridge,
    github_configured: !!deps.githubMcp,
    shortlist_count: shortlist.length,
    orgs_cached_count: cachedOrgs.orgs.length,
  };
}

export async function listAgentShortlist(deps: AuthDeps): Promise<Record<string, unknown>> {
  const items = await fleetParityStoreFrom(deps).listShortlist();
  return { ok: true, count: items.length, items };
}

export async function addAgentShortlist(
  deps: AuthDeps,
  args: Record<string, unknown>,
  addedBy: string,
  caller?: ParityCallerScope,
): Promise<Record<string, unknown>> {
  const title = typeof args.title === "string" ? args.title.trim() : "";
  if (!title || title.length > 500) {
    throw new FailClosed(400, "invalid_args", "title must be a non-empty string (<= 500 chars)");
  }
  let repo: string | undefined;
  if (args.repo !== undefined && args.repo !== null && args.repo !== "") {
    if (typeof args.repo !== "string") throw new FailClosed(400, "invalid_args", "repo must be owner/name string");
    repo = args.repo.trim();
    validateRepoName(repo);
    if (caller && !isRepoAllowed(repo, caller.repos)) {
      throw new FailClosed(403, "forbidden_capability", `caller ${caller.agentId} is not authorized for repo ${repo}`);
    }
  }
  let issueNumber: number | undefined;
  if (args.issue_number !== undefined && args.issue_number !== null) {
    if (typeof args.issue_number !== "number" || !Number.isInteger(args.issue_number) || args.issue_number < 1) {
      throw new FailClosed(400, "invalid_args", "issue_number must be a positive integer");
    }
    issueNumber = args.issue_number;
  }
  let taskId: number | undefined;
  if (args.task_id !== undefined && args.task_id !== null) {
    if (typeof args.task_id !== "number" || !Number.isInteger(args.task_id) || args.task_id < 1) {
      throw new FailClosed(400, "invalid_args", "task_id must be a positive integer");
    }
    taskId = args.task_id;
  }
  let priority = 100;
  if (args.priority !== undefined && args.priority !== null) {
    if (typeof args.priority !== "number" || !Number.isInteger(args.priority)) {
      throw new FailClosed(400, "invalid_args", "priority must be an integer");
    }
    priority = args.priority;
  }
  const notes = typeof args.notes === "string" && args.notes.trim() ? args.notes.trim() : undefined;
  const createdAt = new Date(deps.now?.() ?? Date.now()).toISOString();
  const item = await fleetParityStoreFrom(deps).addShortlistItem({
    ...(typeof args.id === "string" && args.id.trim() ? { id: args.id.trim() } : {}),
    title,
    ...(repo !== undefined ? { repo } : {}),
    ...(issueNumber !== undefined ? { issue_number: issueNumber } : {}),
    ...(taskId !== undefined ? { task_id: taskId } : {}),
    priority,
    ...(notes !== undefined ? { notes } : {}),
    added_by: addedBy,
    created_at: createdAt,
  });
  return { ok: true, item };
}

export async function removeAgentShortlist(deps: AuthDeps, idRaw: unknown): Promise<Record<string, unknown>> {
  const id = typeof idRaw === "string" ? idRaw.trim() : "";
  if (!id) throw new FailClosed(400, "invalid_args", "id is required");
  const deleted = await fleetParityStoreFrom(deps).removeShortlistItem(id);
  if (!deleted) {
    throw new FailClosed(404, "shortlist_item_not_found", `shortlist item '${id}' not found`);
  }
  return { ok: true, deleted: id };
}

export async function getAgentNext(deps: AuthDeps, opts: { queue?: string } = {}): Promise<Record<string, unknown>> {
  // Tier 1: Unread bridge commands (fail-soft if unconfigured or unreachable)
  let bridgeCommands: unknown[] = [];
  if (deps.bridge) {
    try {
      let raw: unknown;
      if (typeof deps.bridge.pipeline === "function") {
        raw = await requireBridgeOp(
          deps.bridge,
          "pipeline",
        )({
          surface: "fleet",
          kind: "command",
          unread_only: true,
          limit: 10,
          order: "desc",
        });
      } else {
        raw = await deps.bridge.messages({ kind: "command", limit: 10, order: "desc" });
      }
      if (raw && typeof raw === "object") {
        const rec = raw as Record<string, unknown>;
        if (Array.isArray(rec.items)) bridgeCommands = rec.items;
        else if (Array.isArray(rec.messages)) bridgeCommands = rec.messages;
      }
    } catch {
      bridgeCommands = [];
    }
  }

  // Tier 2: Agent shortlist items (ordered priority ASC, created_at ASC)
  const shortlist = await fleetParityStoreFrom(deps).listShortlist();

  // Tier 3: Bounded highest-priority queued tasks from QueueStore
  let queuedTasks: Array<{
    id: number;
    queue: string;
    title: string | null;
    priority: number | null;
    status: string;
    created_at: string;
  }> = [];
  if (deps.queueStore) {
    try {
      const page = await deps.queueStore.listTasksPage({
        status: "queued",
        ...(opts.queue ? { queue: opts.queue } : {}),
        order: "list",
        limit: 5,
        offset: 0,
      });
      queuedTasks = page.rows.map((r) => ({
        id: r.id,
        queue: r.queue,
        title: r.title,
        priority: r.priority,
        status: r.status,
        created_at: r.created_at,
      }));
    } catch {
      queuedTasks = [];
    }
  }

  let selectedSource: "bridge" | "shortlist" | "queue" | "none" = "none";
  let next: unknown = null;
  if (bridgeCommands.length > 0) {
    selectedSource = "bridge";
    next = bridgeCommands[0];
  } else if (shortlist.length > 0) {
    selectedSource = "shortlist";
    next = shortlist[0];
  } else if (queuedTasks.length > 0) {
    selectedSource = "queue";
    next = queuedTasks[0];
  }

  return {
    ok: true,
    selected_source: selectedSource,
    next,
    candidates: {
      bridge_commands: bridgeCommands,
      shortlist,
      queued_tasks: queuedTasks,
    },
  };
}

// ── Dispatch & Dispatch-Test ────────────────────────────────────────────────

export async function getDispatchStatus(deps: AuthDeps): Promise<Record<string, unknown>> {
  const store = hostsStoreFrom(deps);
  const [hosts, pools] = await Promise.all([store.listHosts(), store.listPools()]);
  return {
    ok: true,
    online_hosts: hosts.filter((h) => h.status === "online" && h.enabled).map((h) => h.host_id),
    enabled_pools: pools.filter((p) => p.enabled).map((p) => p.pool_id),
    github_configured: !!deps.githubMcp,
    queue_configured: !!deps.queueStore,
  };
}

function parseStringRecord(raw: unknown, field: string): Record<string, string> | undefined {
  if (raw === undefined || raw === null) return undefined;
  if (typeof raw !== "object" || Array.isArray(raw)) {
    throw new FailClosed(400, "invalid_args", `${field} must be a JSON object of string values`);
  }
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
    if (typeof v !== "string") {
      throw new FailClosed(400, "invalid_args", `${field}.${k} must be a string`);
    }
    out[k] = v;
  }
  return out;
}

export async function launchDispatch(
  deps: AuthDeps,
  args: Record<string, unknown>,
  caller?: ParityCallerScope,
): Promise<{ status: number; body: Record<string, unknown> }> {
  // Workflow mode: repo + workflow_id + ref
  if (typeof args.workflow_id === "string" && args.workflow_id.trim()) {
    const repo = typeof args.repo === "string" ? args.repo.trim() : "";
    if (!repo) throw new FailClosed(400, "invalid_args", "repo is required for workflow dispatch launch");
    validateRepoName(repo);
    if (caller && !isRepoAllowed(repo, caller.repos)) {
      throw new FailClosed(403, "forbidden_capability", `caller ${caller.agentId} is not authorized for repo ${repo}`);
    }
    const workflowId = args.workflow_id.trim();
    const ref = typeof args.ref === "string" && args.ref.trim() ? args.ref.trim() : "main";
    const inputs = parseStringRecord(args.inputs, "inputs");
    validateWorkflowDispatch({ workflowId, ref, ...(inputs ? { inputs } : {}) }, true);
    if (!deps.githubMcp) {
      throw new FailClosed(503, "github_not_configured", "GitHub MCP surface is not configured");
    }
    const dispatched = await deps.githubMcp.dispatchWorkflow(
      repo,
      { workflowId, ref, ...(inputs ? { inputs } : {}) },
      { allowAnyWorkflow: true },
    );
    return {
      status: 200,
      body: {
        ok: true,
        mode: "workflow",
        repo,
        workflow_id: workflowId,
        ref,
        dispatch: dispatched,
      },
    };
  }

  // Host/pool mode: (host or pool) + command
  if (
    (typeof args.host === "string" || typeof args.pool === "string") &&
    typeof args.command === "string" &&
    args.command.trim()
  ) {
    const res = await dispatchHostAction(deps, {
      host: typeof args.host === "string" ? args.host : undefined,
      pool: typeof args.pool === "string" ? args.pool : undefined,
      session_id: typeof args.session_id === "string" ? args.session_id : undefined,
      capability: "builds",
      purpose: "builds",
      action: "exec",
      tool_name: "fleet.dispatch.launch",
      transport_kind: typeof args.transport_kind === "string" ? (args.transport_kind as HostTransportKind) : undefined,
      payload: {
        endpoint_path: "/v1/exec",
        command: args.command,
        cwd: args.cwd,
        env: args.env,
      },
    });
    return { status: res.status, body: { mode: "host", ...res.body } };
  }

  throw new FailClosed(
    400,
    "invalid_args",
    "fleet.dispatch.launch requires either { repo, workflow_id, ref?, inputs? } or { host | pool, command }",
  );
}

export async function enqueueDispatch(
  deps: AuthDeps,
  args: Record<string, unknown>,
  bindingId: string,
  caller?: ParityCallerScope,
): Promise<Record<string, unknown>> {
  if (!deps.queueStore) {
    throw new FailClosed(503, "queue_store_not_configured", "queue store is not configured");
  }
  const innerPayload =
    args.payload && typeof args.payload === "object" && !Array.isArray(args.payload)
      ? (args.payload as Record<string, unknown>)
      : {};
  const repoCandidate =
    typeof args.repo === "string" && args.repo.trim()
      ? args.repo.trim()
      : typeof innerPayload.repo === "string" && innerPayload.repo.trim()
        ? innerPayload.repo.trim()
        : undefined;
  if (repoCandidate) {
    validateRepoName(repoCandidate);
    if (caller && !isRepoAllowed(repoCandidate, caller.repos)) {
      throw new FailClosed(
        403,
        "forbidden_capability",
        `caller ${caller.agentId} is not authorized for repo ${repoCandidate}`,
      );
    }
  }
  const queueReq: JsonObject = {
    ...(args as JsonObject),
    ...(repoCandidate && !innerPayload.repo
      ? { payload: { ...(innerPayload as JsonObject), repo: repoCandidate } }
      : {}),
  };
  const resp = await executeQueueVerb(deps.queueStore, "enqueue", queueReq, buildQueueEnv(deps, bindingId));
  return { ok: resp["ok"] === true, enqueue: resp };
}

export async function scanDispatchTest(
  deps: AuthDeps,
  opts: { repo?: string; workflow_id?: string } = {},
  caller?: ParityCallerScope,
): Promise<Record<string, unknown>> {
  const store = hostsStoreFrom(deps);
  const [hosts, pools] = await Promise.all([store.listHosts(), store.listPools()]);
  const onlineBuildHosts = hosts
    .filter((h) => h.enabled && h.status === "online" && h.purposes.builds)
    .map((h) => ({ host_id: h.host_id, hostname: h.hostname, tags: h.tags }));
  const enabledPools = pools
    .filter((p) => p.enabled)
    .map((p) => ({
      pool_id: p.pool_id,
      name: p.name,
      active_members: p.members.filter((m) => !m.drained).length,
      total_members: p.members.length,
    }));

  let githubRuns: { repo: string; in_progress: number; queued: number; total_active: number } | null = null;
  if (opts.repo) {
    const repo = opts.repo.trim();
    validateRepoName(repo);
    if (caller && !isRepoAllowed(repo, caller.repos)) {
      throw new FailClosed(403, "forbidden_capability", `caller ${caller.agentId} is not authorized for repo ${repo}`);
    }
    if (deps.githubMcp?.listWorkflowRuns) {
      const [inProgress, queued] = await Promise.all([
        deps.githubMcp.listWorkflowRuns(repo, {
          status: "in_progress",
          perPage: 50,
          ...(opts.workflow_id ? { workflowId: opts.workflow_id } : {}),
        }),
        deps.githubMcp.listWorkflowRuns(repo, {
          status: "queued",
          perPage: 50,
          ...(opts.workflow_id ? { workflowId: opts.workflow_id } : {}),
        }),
      ]);
      githubRuns = {
        repo,
        in_progress: inProgress.items.length,
        queued: queued.items.length,
        total_active: inProgress.items.length + queued.items.length,
      };
    }
  }

  return {
    ok: true,
    available_profiles: Object.keys(TEST_PROFILES),
    online_build_hosts: onlineBuildHosts,
    enabled_pools: enabledPools,
    github_runs: githubRuns,
  };
}

export async function submitDispatchTest(
  deps: AuthDeps,
  args: Record<string, unknown>,
  caller?: ParityCallerScope,
): Promise<Record<string, unknown>> {
  const repo = typeof args.repo === "string" ? args.repo.trim() : "";
  if (!repo) throw new FailClosed(400, "invalid_args", "repo is required");
  validateRepoName(repo);
  if (caller && !isRepoAllowed(repo, caller.repos)) {
    throw new FailClosed(403, "forbidden_capability", `caller ${caller.agentId} is not authorized for repo ${repo}`);
  }
  const ref = typeof args.ref === "string" && args.ref.trim() ? args.ref.trim() : "main";
  const inputs = parseStringRecord(args.inputs, "inputs");

  let workflowId: string;
  let profileName: string | null = null;
  if (typeof args.profile === "string" && args.profile.trim()) {
    profileName = args.profile.trim();
    const profile = TEST_PROFILES[profileName];
    if (!profile) {
      throw new FailClosed(
        400,
        "invalid_args",
        `unknown test profile '${profileName}' (known: ${Object.keys(TEST_PROFILES).join(", ")})`,
      );
    }
    if (!profile.allowedRefPattern.test(ref)) {
      throw new FailClosed(400, "invalid_args", `ref '${ref}' does not match profile '${profileName}' pattern`);
    }
    if (inputs) {
      for (const key of Object.keys(inputs)) {
        if (!profile.allowedInputKeys.includes(key)) {
          throw new FailClosed(
            400,
            "invalid_args",
            `input '${key}' is not allowed for profile '${profileName}' (allowed: ${profile.allowedInputKeys.join(", ")})`,
          );
        }
      }
    }
    workflowId = profile.workflowId;
  } else if (typeof args.workflow_id === "string" && args.workflow_id.trim()) {
    workflowId = args.workflow_id.trim();
  } else {
    throw new FailClosed(400, "invalid_args", "profile or allowlisted workflow_id is required");
  }

  validateWorkflowDispatch({ workflowId, ref, ...(inputs ? { inputs } : {}) }, false);
  if (!deps.githubMcp) {
    throw new FailClosed(503, "github_not_configured", "GitHub MCP surface is not configured");
  }
  const dispatched = await deps.githubMcp.dispatchWorkflow(
    repo,
    { workflowId, ref, ...(inputs ? { inputs } : {}) },
    { allowAnyWorkflow: false },
  );
  return {
    ok: true,
    profile: profileName,
    repo,
    workflow_id: workflowId,
    ref,
    run_id: dispatched.runId,
    run_url: dispatched.runUrl,
    head_sha: dispatched.headSha,
    match_status: dispatched.matchStatus,
  };
}

// ── Remote Parity (backed by HostsStore) ────────────────────────────────────

export async function listFleetRemotes(deps: AuthDeps): Promise<Record<string, unknown>> {
  return { ok: true, remotes: await hostsStoreFrom(deps).listHosts() };
}

export async function showFleetRemote(deps: AuthDeps, nameRaw: unknown): Promise<Record<string, unknown>> {
  const name = typeof nameRaw === "string" ? nameRaw.trim() : "";
  if (!name) throw new FailClosed(400, "invalid_args", "name is required");
  const host = await hostsStoreFrom(deps).findHostByName(name);
  if (!host) throw new FailClosed(404, "remote_not_found", `remote '${name}' not found`);
  return { ok: true, remote: host };
}

export async function getFleetRemoteStats(deps: AuthDeps): Promise<Record<string, unknown>> {
  const hosts = await hostsStoreFrom(deps).listHosts();
  const telemetry = telemetryStoreFrom(deps);
  return {
    ok: true,
    total: hosts.length,
    online: hosts.filter((h) => h.status === "online").length,
    offline: hosts.filter((h) => h.status === "offline").length,
    degraded: hosts.filter((h) => h.status === "degraded").length,
    draining: hosts.filter((h) => h.status === "draining").length,
    telemetry_backend: telemetry.backend,
  };
}

export async function addFleetRemote(
  deps: AuthDeps,
  args: Record<string, unknown>,
): Promise<{ status: number; body: Record<string, unknown> }> {
  const { client_secret: _stripped, ...clean } = args;
  const hostname =
    typeof clean.hostname === "string" && clean.hostname.trim()
      ? clean.hostname.trim()
      : typeof clean.name === "string" && clean.name.trim()
        ? clean.name.trim()
        : "";
  if (!hostname) {
    throw new FailClosed(400, "invalid_args", "hostname or name is required");
  }
  const input: HostCheckinInput = {
    ...(clean as unknown as HostCheckinInput),
    hostname,
    ...(typeof clean.host_id === "string" && clean.host_id.trim()
      ? { host_id: clean.host_id.trim() }
      : typeof clean.name === "string" && clean.name.trim()
        ? { host_id: clean.name.trim() }
        : {}),
  };
  const res = await registerOrCheckinHost(hostsStoreFrom(deps), input);
  return {
    status: res.created ? 201 : 200,
    body: { ok: true, created: res.created, remote: res.host, warnings: res.warnings },
  };
}

export async function removeFleetRemote(deps: AuthDeps, nameRaw: unknown): Promise<Record<string, unknown>> {
  const name = typeof nameRaw === "string" ? nameRaw.trim() : "";
  if (!name) throw new FailClosed(400, "invalid_args", "name is required");
  const store = hostsStoreFrom(deps);
  const host = await store.findHostByName(name);
  if (!host) throw new FailClosed(404, "remote_not_found", `remote '${name}' not found`);
  await store.deleteHost(host.host_id);
  return { ok: true, deleted: host.host_id };
}

// ── Typed Desktop Commander, Host Transport Set, Pool Update & Member Drain ─

export type TypedCommanderOp = "exec" | "read_file" | "write_file" | "list_dir" | "process_list" | "process_kill";

const DC_TOOL_MAP: Record<TypedCommanderOp, string> = {
  exec: "start_process",
  read_file: "read_file",
  write_file: "write_file",
  list_dir: "list_directory",
  process_list: "list_processes",
  process_kill: "kill_process",
};

export async function dispatchTypedCommander(
  deps: AuthDeps,
  op: TypedCommanderOp,
  args: Record<string, unknown>,
): Promise<{ status: number; body: Record<string, unknown> }> {
  let dcArgs: Record<string, unknown>;
  switch (op) {
    case "exec": {
      if (typeof args.command !== "string" || !args.command.trim()) {
        throw new FailClosed(400, "invalid_args", "command must be a non-empty string");
      }
      dcArgs = {
        command: args.command,
        ...(typeof args.timeout_ms === "number" ? { timeout_ms: args.timeout_ms } : {}),
        ...(typeof args.shell === "string" ? { shell: args.shell } : {}),
      };
      break;
    }
    case "read_file": {
      if (typeof args.path !== "string" || !args.path.trim()) {
        throw new FailClosed(400, "invalid_args", "path must be a non-empty string");
      }
      dcArgs = {
        path: args.path,
        ...(typeof args.offset === "number" ? { offset: args.offset } : {}),
        ...(typeof args.length === "number" ? { length: args.length } : {}),
      };
      break;
    }
    case "write_file": {
      if (typeof args.path !== "string" || !args.path.trim()) {
        throw new FailClosed(400, "invalid_args", "path must be a non-empty string");
      }
      if (typeof args.content !== "string") {
        throw new FailClosed(400, "invalid_args", "content must be a string");
      }
      dcArgs = {
        path: args.path,
        content: args.content,
        ...(typeof args.mode === "string" ? { mode: args.mode } : {}),
      };
      break;
    }
    case "list_dir": {
      if (typeof args.path !== "string" || !args.path.trim()) {
        throw new FailClosed(400, "invalid_args", "path must be a non-empty string");
      }
      dcArgs = {
        path: args.path,
        ...(typeof args.depth === "number" ? { depth: args.depth } : {}),
      };
      break;
    }
    case "process_list": {
      dcArgs = {};
      break;
    }
    case "process_kill": {
      if (typeof args.pid !== "number" || !Number.isInteger(args.pid) || args.pid < 1) {
        throw new FailClosed(400, "invalid_args", "pid must be a positive integer");
      }
      dcArgs = { pid: args.pid };
      break;
    }
  }

  return dispatchHostAction(deps, {
    host: typeof args.host === "string" ? args.host : undefined,
    pool: typeof args.pool === "string" ? args.pool : undefined,
    session_id: typeof args.session_id === "string" ? args.session_id : undefined,
    capability: "desktop_commander",
    purpose: "desktop_commander",
    tool_name: `host.commander.${op}`,
    transport_kind: "desktop_commander",
    payload: {
      tool: DC_TOOL_MAP[op],
      arguments: dcArgs,
    },
    watch:
      args.watched_pid !== undefined || args.watched_pname !== undefined
        ? {
            pid: typeof args.watched_pid === "number" ? args.watched_pid : undefined,
            pname: typeof args.watched_pname === "string" ? args.watched_pname : undefined,
          }
        : undefined,
    max_session_age_sec: typeof args.max_session_age_sec === "number" ? args.max_session_age_sec : undefined,
    allow_new_host: args.allow_new_host === true,
    allow_new: args.allow_new === true,
    allow_stale_session: args.allow_stale_session === true,
    allow_invalidated_watch: args.allow_invalidated_watch === true,
  });
}

const VALID_TRANSPORT_KINDS = new Set<HostTransportKind>([
  "cloudflare_tunnel",
  "tailscale_relay",
  "ssh_relay",
  "desktop_commander",
]);
const PROTO_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const ALLOWED_TRANSPORT_FIELDS = new Set([
  "id",
  "kind",
  "enabled",
  "priority",
  "url",
  "tunnel_id",
  "relay_host_id",
  "target_address",
  "port",
  "ssh_user",
  "ssh_host",
  "ssh_port",
  "ssh_key_secret",
  "pinned_host_key",
  "access_client_id_secret",
  "access_client_secret_secret",
  "bearer_secret",
  "auth_secret",
]);

function validateTransportEntry(raw: unknown): HostTransport {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    throw new FailClosed(400, "invalid_transport", "transport entry must be a JSON object");
  }
  const rec = raw as Record<string, unknown>;
  const id = typeof rec.id === "string" ? rec.id.trim() : "";
  if (!id || id.length > 128 || /[\x00-\x1f\x7f]/.test(id)) {
    throw new FailClosed(400, "invalid_transport", "transport.id must be a non-empty string (<= 128 chars)");
  }
  const kind = typeof rec.kind === "string" ? (rec.kind.trim() as HostTransportKind) : ("" as HostTransportKind);
  if (!VALID_TRANSPORT_KINDS.has(kind)) {
    throw new FailClosed(
      400,
      "invalid_transport",
      `transport.kind must be one of: ${[...VALID_TRANSPORT_KINDS].join(", ")}`,
    );
  }
  const priority = typeof rec.priority === "number" && Number.isFinite(rec.priority) ? Math.trunc(rec.priority) : 100;
  const enabled = rec.enabled !== false;

  const cleaned: Record<string, unknown> = { id, kind, enabled, priority };
  for (const [k, v] of Object.entries(rec)) {
    if (
      PROTO_KEYS.has(k) ||
      !ALLOWED_TRANSPORT_FIELDS.has(k) ||
      k === "id" ||
      k === "kind" ||
      k === "enabled" ||
      k === "priority"
    ) {
      continue;
    }
    if (v === undefined || v === null) continue;
    if (k === "port" || k === "ssh_port") {
      if (typeof v !== "number" || !Number.isInteger(v) || v < 1 || v > 65535) {
        throw new FailClosed(400, "invalid_transport", `transport.${k} must be an integer 1..65535`);
      }
      cleaned[k] = v;
    } else if (typeof v === "string") {
      cleaned[k] = v.trim();
    } else {
      throw new FailClosed(400, "invalid_transport", `transport.${k} must be a string`);
    }
  }
  return cleaned as unknown as HostTransport;
}

export async function applyHostTransportSet(
  store: HostsStore,
  hostName: string,
  args: Record<string, unknown>,
): Promise<HostRecord> {
  const host = await store.findHostByName(hostName);
  if (!host) throw new FailClosed(404, "host_not_found", `host '${hostName}' not found`);

  if (Array.isArray(args.transports)) {
    host.transports = args.transports.map(validateTransportEntry).sort((a, b) => a.priority - b.priority);
  } else {
    const rawTransport =
      args.transport && typeof args.transport === "object" && !Array.isArray(args.transport)
        ? (args.transport as Record<string, unknown>)
        : args;
    const id = typeof rawTransport.id === "string" ? rawTransport.id.trim() : "";
    if (!id) {
      throw new FailClosed(400, "invalid_transport", "provide either transports[] or a transport id");
    }
    if (args.remove === true || rawTransport.remove === true) {
      host.transports = host.transports.filter((t) => t.id !== id);
    } else {
      const entry = validateTransportEntry(rawTransport);
      const next = host.transports.filter((t) => t.id !== entry.id);
      next.push(entry);
      host.transports = next.sort((a, b) => a.priority - b.priority);
    }
  }
  host.updated_at = new Date().toISOString();
  await store.upsertHost(host);
  return host;
}

export async function applyPoolUpdate(
  store: HostsStore,
  poolId: string,
  patch: Record<string, unknown>,
): Promise<HostPool> {
  const rawPatch: unknown = patch;
  if (typeof rawPatch !== "object" || rawPatch === null || Array.isArray(rawPatch)) {
    throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
  }
  const pool = await store.getPool(poolId);
  if (!pool) throw new FailClosed(404, "pool_not_found", `pool '${poolId}' not found`);
  if (typeof patch.name === "string") pool.name = patch.name.trim();
  if (typeof patch.description === "string") pool.description = patch.description;
  if (typeof patch.enabled === "boolean") pool.enabled = patch.enabled;
  if (typeof patch.auto_enroll === "boolean") pool.auto_enroll = patch.auto_enroll;
  if (typeof patch.max_session_age_sec === "number" && patch.max_session_age_sec > 0) {
    pool.max_session_age_sec = patch.max_session_age_sec;
  }
  if (Array.isArray(patch.required_capabilities)) {
    pool.required_capabilities = patch.required_capabilities.filter((x): x is string => typeof x === "string");
  }
  if (Array.isArray(patch.wanted_capabilities)) {
    pool.wanted_capabilities = patch.wanted_capabilities.filter((x): x is string => typeof x === "string");
  }
  if (Array.isArray(patch.excluded_capabilities)) {
    pool.excluded_capabilities = patch.excluded_capabilities.filter((x): x is string => typeof x === "string");
  }
  pool.updated_at = new Date().toISOString();
  await store.upsertPool(pool);
  return pool;
}

export async function applyPoolMemberDrain(
  store: HostsStore,
  poolId: string,
  hostId: string,
  drained = true,
): Promise<HostPool> {
  const pool = await store.getPool(poolId);
  if (!pool) throw new FailClosed(404, "pool_not_found", `pool '${poolId}' not found`);
  const member = pool.members.find((m) => m.host_id === hostId);
  if (!member) {
    throw new FailClosed(404, "member_not_found", `host '${hostId}' is not a member of pool '${poolId}'`);
  }
  member.drained = drained;
  pool.updated_at = new Date().toISOString();
  await store.upsertPool(pool);
  return pool;
}
