// Environment configuration. Secrets are read by NAME from the environment
// only — never committed, never printed. The queue needs no secret in
// this process at all (#9028): dispatch talks to the fleet queue broker
// with the broker token, which stays in its token file
// (~/.config/queue-broker/token) and is read at client construction.
import { join } from "node:path";
import { requireHome } from "./home.ts";
import { parseModel, type ModelRef } from "./validate.ts";

const s = (v: string | undefined, d: string | (() => string)): string =>
  v && v.trim() !== "" ? v.trim() : typeof d === "function" ? d() : d;

/** A lazy default under HOME (#8220): resolved only when the override is unset,
 * so an explicit override never needs HOME. */
const fromHome =
  (setting: string, ...segments: string[]) =>
  (): string =>
    join(requireHome(setting, process.env), ...segments);

/** The six fleet repos dispatch may target. */
export const FLEET_REPOS = [
  "developing-today/code",
  "developing-today-forks/opencode",
  "developing-today-forks/openchamber",
  "dezren39/darwin-nix",
  "developing-today/zettel",
  "dezren39/dezren39",
] as const;

/** Repo -> queue name (repo-health pilot queues). */
export const REPO_QUEUES: Record<string, string> = {
  "developing-today/code": "repo-health-code-pilot",
  "developing-today-forks/opencode": "repo-health-opencode-pilot",
  "developing-today-forks/openchamber": "repo-health-openchamber-pilot",
  "dezren39/darwin-nix": "repo-health-nix-pilot",
  "developing-today/zettel": "repo-health-zettel-pilot",
  "dezren39/dezren39": "repo-health-dezren39-pilot",
};

/** Repo -> default session directory: the repo's laptop primary clone. */
export const REPO_DIRS: Record<string, string> = {
  "developing-today/code": "/home/user/git/code",
  "developing-today-forks/opencode": "/home/user/git/opencode",
  "developing-today-forks/openchamber": "/home/user/git/openchamber-fork",
  "dezren39/darwin-nix": "/home/user/git/nix",
  "developing-today/zettel": "/home/user/git/zettel",
  "dezren39/dezren39": "/home/user/dezren39",
};

/** Repos where the pm-stack GitHub App is installed (issue creation works):
 * the developing-today installation covers code, and the dezren39
 * installation covers dezren39/darwin-nix. developing-today/zettel and
 * dezren39/dezren39 are NOT covered, and neither are opencode and
 * openchamber since their move to developing-today-forks (the app is not
 * installed on that org yet — grants item G2) — dispatch skips issue
 * creation in all of those and returns a warning instead of failing. */
export const APP_INSTALLED_REPOS: ReadonlySet<string> = new Set(["developing-today/code", "dezren39/darwin-nix"]);

export interface Config {
  port: number;
  /** Bind addresses (DISPATCH_HOSTS, comma-separated). Default loopback. */
  hosts: string[];
  buildVersion: string;
  /** Static bearer token (DISPATCH_API_TOKEN); null disables bearer auth. */
  apiToken: string | null;
  /** Expected OIDC audience for GitHub Actions tokens. */
  oidcAudience: string;
  /** Repos either auth form may dispatch for. */
  repoAllowlist: string[];
  /** Queue broker base URL (QUEUE_BROKER_URL). */
  queueBrokerUrl: string;
  /** File holding the queue broker token (QUEUE_BROKER_TOKEN_FILE). */
  queueBrokerTokenFile: string;
  /** Inline queue broker token (QUEUE_BROKER_TOKEN); wins over the file. */
  queueBrokerToken: string | null;
  opencodeUrl: string;
  /** File holding the OpenCode server's state incl. its password (read at
   * runtime on the laptop; the value is never logged or stored here). */
  opencodeAuthFile: string;
  githubAppId: string | null;
  /** Decoded PEM for the GitHub App private key (memory only). */
  githubAppPrivateKeyPem: string | null;
  /** Where launches into a primary clone get their own worktree
   * (PM_DISPATCH_WORKTREE_ROOT, default ~/git/fleet; "off" runs in the
   * requested directory as before). code#12213. */
  worktreeRoot: string | null;
  /** Registry file holding the worktree <-> task/session association
   * the cleanup lifecycle retires trees from (code#12217). Only
   * meaningful when worktreeRoot is set. */
  worktreeRegistryFile: string;
  /** Seconds between worktree cleanup sweeps (PM_DISPATCH_WORKTREE_
   * SWEEP_SECONDS, default 900; "off" disables the timer — the
   * failure-path cleanup still runs). code#12217. */
  worktreeSweepSeconds: number | null;
  /** Whether session launch checks the monthly placement guard (#2732). */
  placementGuardEnabled: boolean;
  /** The packaged placement-record executable. */
  placementRecordExecutable: string;
  /** Policy-of-record YAML passed to placement-record. */
  placementPolicyFile: string;
  /** Quota gatherer's latest quota-current.json snapshot. */
  quotaCurrentFile: string;
  /** Steward hard-stop registry consumed by placement-record (#16612);
   * empty means the source is not wired on this seat. */
  placementHardStopsFile: string;
  /** The dispatcher's default route (PM_DISPATCH_PLACEMENT_DEFAULT_MODEL,
   * "provider/model"), resolved before the placement guard for launches
   * whose request names no model (#16612). Null when unset: no-model
   * launches then stay unrecorded, exactly as before this setting. */
  placementDefaultModel: ModelRef | null;
}

export function loadConfig(env: Record<string, string | undefined> = process.env): Config {
  const portValue = s(env.DISPATCH_PORT, "4879");
  if (!/^\d+$/.test(portValue) || Number(portValue) < 1 || Number(portValue) > 65535) {
    throw new Error(`Invalid DISPATCH_PORT "${portValue}": expected a decimal integer from 1 to 65535`);
  }
  const port = Number(portValue);
  const rawHosts = env.DISPATCH_HOSTS && env.DISPATCH_HOSTS.trim() !== "" ? env.DISPATCH_HOSTS : "127.0.0.1";
  const hosts = rawHosts
    .split(",")
    .map((h) => h.trim())
    .filter(Boolean);
  if (hosts.length === 0) {
    throw new Error(`Invalid DISPATCH_HOSTS "${rawHosts}": expected at least one host`);
  }

  const allowlist = s(env.DISPATCH_REPO_ALLOWLIST, FLEET_REPOS.join(","))
    .split(",")
    .map((r) => r.trim())
    .filter(Boolean);
  let appPem: string | null = null;
  const appB64 = env.GITHUB_APP_PRIVATE_KEY_BASE64?.trim();
  if (appB64) {
    try {
      appPem = Buffer.from(appB64, "base64").toString("utf8");
    } catch {
      appPem = null;
    }
  }
  return {
    port,
    hosts,
    buildVersion: s(env.DISPATCH_BUILD_VERSION, "dev"),
    apiToken: env.DISPATCH_API_TOKEN?.trim() ? env.DISPATCH_API_TOKEN.trim() : null,
    oidcAudience: s(env.DISPATCH_OIDC_AUDIENCE, "pm-dispatch"),
    repoAllowlist: allowlist,
    queueBrokerUrl: s(env.QUEUE_BROKER_URL, "http://100.99.113.103:4801").replace(/\/$/, ""),
    queueBrokerTokenFile: s(
      env.QUEUE_BROKER_TOKEN_FILE,
      fromHome("QUEUE_BROKER_TOKEN_FILE", ".config", "queue-broker", "token"),
    ),
    queueBrokerToken: env.QUEUE_BROKER_TOKEN?.trim() ? env.QUEUE_BROKER_TOKEN.trim() : null,
    opencodeUrl: s(env.OPENCODE_URL, "http://127.0.0.1:13420").replace(/\/$/, ""),
    opencodeAuthFile: s(
      env.OPENCODE_AUTH_FILE,
      fromHome("OPENCODE_AUTH_FILE", ".local", "state", "opencode", "service-prod.json"),
    ),
    githubAppId: env.GITHUB_APP_ID?.trim() ? env.GITHUB_APP_ID.trim() : null,
    githubAppPrivateKeyPem: appPem,
    worktreeRoot:
      env.PM_DISPATCH_WORKTREE_ROOT?.trim().toLowerCase() === "off"
        ? null
        : s(env.PM_DISPATCH_WORKTREE_ROOT, fromHome("PM_DISPATCH_WORKTREE_ROOT", "git", "fleet")),
    worktreeRegistryFile: s(
      env.PM_DISPATCH_WORKTREE_REGISTRY,
      fromHome("PM_DISPATCH_WORKTREE_REGISTRY", ".local", "state", "pm-dispatch", "worktree-registry.json"),
    ),
    worktreeSweepSeconds: (() => {
      const v = s(env.PM_DISPATCH_WORKTREE_SWEEP_SECONDS, "900");
      if (v.toLowerCase() === "off") return null;
      if (!/^\d+$/.test(v) || Number(v) < 1 || Number(v) > 2_147_483) {
        throw new Error(
          `Invalid PM_DISPATCH_WORKTREE_SWEEP_SECONDS "${v}": expected a positive integer from 1 to 2147483, or "off"`,
        );
      }
      return Number(v);
    })(),
    placementGuardEnabled: /^(1|true|yes)$/i.test(env.PM_DISPATCH_PLACEMENT_GUARD?.trim() ?? ""),
    placementRecordExecutable: s(env.PM_DISPATCH_PLACEMENT_RECORD, "placement-record"),
    placementPolicyFile: s(env.PM_DISPATCH_PLACEMENT_POLICY, ""),
    quotaCurrentFile: s(
      env.QUOTA_CURRENT_PATH,
      fromHome("QUOTA_CURRENT_PATH", ".local", "state", "pm-aggregator", "quota-current.json"),
    ),
    placementHardStopsFile: s(env.PM_DISPATCH_PLACEMENT_HARD_STOPS, ""),
    placementDefaultModel: (() => {
      const raw = env.PM_DISPATCH_PLACEMENT_DEFAULT_MODEL?.trim();
      if (!raw) return null;
      try {
        return parseModel(raw);
      } catch {
        throw new Error(
          `Invalid PM_DISPATCH_PLACEMENT_DEFAULT_MODEL "${raw}": expected "provider/model"`,
        );
      }
    })(),
  };
}
