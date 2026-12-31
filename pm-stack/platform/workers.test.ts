// The list of Workers against the repository it describes.
//
// Oracles: the repository itself. Every wrangler file that is tracked
// has to be in the list under the name it gives and the directory it
// is in, and the list may name nothing that is not there; a workflow
// the list says deploys a Worker has to exist, be startable by hand,
// and work in that Worker's directory. So a Worker added or moved
// without the list being told fails here (in the nightly run of the
// pm-stack tests), and the Platform screen cannot quietly go stale.
import { expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { workersList } from "../console/src/platform.ts";

const ROOT = join(import.meta.dir, "..", "..");
const listed = workersList(JSON.parse(readFileSync(join(import.meta.dir, "workers.json"), "utf8")));
const tracked = Bun.spawnSync(
  ["git", "ls-files", "--", "*wrangler.toml", "*wrangler.jsonc", "*wrangler.json", "*wrangler.*.jsonc"],
  {
    cwd: ROOT,
  },
)
  .stdout.toString()
  .split("\n")
  .filter(Boolean);
/** The `name` a wrangler file gives its Worker. */
const nameIn = (file: string) =>
  /^\s*"?name"?\s*[:=]\s*"([^"]+)"/m.exec(readFileSync(join(ROOT, file), "utf8"))?.[1] ?? "";
/** The `main` entrypoint a wrangler file declares. */
const mainIn = (file: string) =>
  /^\s*"?main"?\s*[:=]\s*"([^"]+)"/m.exec(readFileSync(join(ROOT, file), "utf8"))?.[1] ?? "";
/** Non-wrangler Workers built with a prebuilt manifest generator in-repo. */
const NON_WRANGLER_GENERATORS: readonly { file: string; dir: string; namePattern: RegExp }[] = [
  {
    file: "pkgs/bedside-and-away/external/cf-build.mjs",
    dir: "pkgs/bedside-and-away",
    namePattern: /BEDAWAY_WORKER_NAME\|\|'([^']+)'/,
  },
  {
    file: "nixos/services/id-mail/worker/worker-config.json",
    dir: "nixos/services/id-mail/worker",
    namePattern: /"retire"\s*:\s*\[\s*"([^"]+)"\s*\]/,
  },
];
/** Whether a Worker's tracked wrangler config + main module declare an internal-only RPC Worker (workers_dev = false, WorkerEntrypoint, no default fetch export). */
const isInternalRpcOnly = (name: string, dir: string): boolean => {
  const cfg = tracked.find((f) => dirname(f) === dir && nameIn(f) === name);
  if (!cfg) return false;
  const raw = readFileSync(join(ROOT, cfg), "utf8");
  if (!/^\s*"?workers_dev"?\s*[:=]\s*false\b/m.test(raw)) return false;
  const main = mainIn(cfg);
  if (!main) return false;
  const entry = join(ROOT, dir, main);
  if (!existsSync(entry)) return false;
  const src = readFileSync(entry, "utf8");
  return /\bextends\s+WorkerEntrypoint\b/.test(src) && !/^\s*export\s+default\b/m.test(src);
};

test("the list reads whole: every entry is well formed, and no name is there twice", () => {
  expect(listed.malformed).toBe(0);
  expect(listed.workers.length).toBeGreaterThan(10);
  expect(listed.checked).toMatch(/^\d{4}-\d{2}-\d{2}$/);
});

// Oracle: tracked repo wrangler files and non-wrangler generator configs match workers.json 1:1.
test("every Worker in the repository is in the list, under its own name and directory", () => {
  expect(tracked.length).toBeGreaterThan(10);
  const inRepo = new Map<string, string[]>();
  for (const file of tracked) {
    const name = nameIn(file);
    expect([file, name]).not.toEqual([file, ""]);
    // A generated room template has no concrete account deployment.
    if (file === "pkgs/id/examples/roc-kit-live/room/wrangler.jsonc" && name === "id-live-__KIT_APP_ID__") continue;
    inRepo.set(name, [...(inRepo.get(name) ?? []), dirname(file)]);
  }
  for (const gen of NON_WRANGLER_GENERATORS) {
    expect([gen.file, existsSync(join(ROOT, gen.file))]).toEqual([gen.file, true]);
    const name = gen.namePattern.exec(readFileSync(join(ROOT, gen.file), "utf8"))?.[1] ?? "";
    expect([gen.file, name]).not.toEqual([gen.file, ""]);
    inRepo.set(name, [...(inRepo.get(name) ?? []), gen.dir]);
  }
  const names = listed.workers.map((w) => w.name).sort();
  // Nothing in the repository is missing from the list, and nothing in
  // the list is missing from the repository.
  expect(names).toEqual([...inRepo.keys()].sort());
  for (const w of listed.workers) {
    // Its directory holds its wrangler file (a Worker stood up from a
    // second, empty one keeps that beside it, under the same name).
    expect([w.name, inRepo.get(w.name)]).toEqual([w.name, expect.arrayContaining([w.path])]);
  }
});

// Oracle: each Actions-deployed workflow exists, allows workflow_dispatch, references the Worker's path, and invokes a real deploy driver.
test("a Worker said to be deployed from Actions has a workflow that deploys it and can be started by hand", () => {
  const fromActions = listed.workers.filter((w) => w.deploy === "actions");
  expect(fromActions.length).toBeGreaterThan(0);
  for (const w of fromActions) {
    const file = join(ROOT, ".github", "workflows", w.workflow as string);
    expect([w.name, existsSync(file)]).toEqual([w.name, true]);
    const workflow = readFileSync(file, "utf8");
    expect([w.name, workflow.includes("workflow_dispatch")]).toEqual([w.name, true]);
    expect([w.name, workflow.includes(w.path)]).toEqual([w.name, true]);
    // Resolve the repository's named versions wrapper only for a matching target.
    if (workflow.includes("uses: ./.github/workflows/cf-worker-versions-release.yml")) {
      expect(workflow.match(/^ +worker: (\S+)$/m)?.[1]).toBe(w.name);
      expect(workflow).toMatch(/^ +operation: deploy$/m);
      const shared = readFileSync(join(ROOT, ".github/workflows/cf-worker-versions-release.yml"), "utf8");
      expect(shared).toContain("workflow_call:");
      expect(shared).toContain("inputs.worker");
      expect(shared).toContain("cf-worker-version-release.sh");
      continue;
    }
    // A deploy runs wrangler, native `cf workers versions create`, the shared
    // `.github/scripts/cf-worker-version-release.sh` driver, uploads a
    // version, or runs the Worker's own deploy entry point: its flake deploy
    // app (`nix run .#<name>-deploy`, as message-bridge does) or its
    // package's upload/deploy script (`npm run upload`, as voice-line does).
    const invokesSharedReleaseScript =
      /(?:bash\s+[^\n]*|\.\/)\.github\/scripts\/cf-worker-version-release\.sh\b/.test(workflow);
    if (invokesSharedReleaseScript) {
      const releaseScriptPath = join(ROOT, ".github/scripts/cf-worker-version-release.sh");
      expect([w.name, existsSync(releaseScriptPath)]).toEqual([w.name, true]);
      const releaseScript = readFileSync(releaseScriptPath, "utf8");
      expect(releaseScript).toContain("workers versions create");
      expect(releaseScript).toContain("workers deployments create");
      const escapedWorkerName = w.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      expect([
        w.name,
        new RegExp(`--worker\\s+["']?${escapedWorkerName}["']?(?:\\s|$)`).test(workflow),
      ]).toEqual([w.name, true]);
    }
    expect([
      w.name,
      /wrangler|cf workers versions create|(?:bash\s+[^\n]*|\.\/)\.github\/scripts\/cf-worker-version-release\.sh\b|upload-version|nix run [^\n]*#[\w-]+-deploy|(?:npm|bun) run (?:upload|deploy)\b/.test(
        workflow,
      ),
    ]).toEqual([w.name, true]);
  }
});

test("every in-service PM Worker deploys from Actions, including pm-notify", () => {
  const pmWorkers = listed.workers.filter((worker) => worker.name.startsWith("pm-") && worker.state === "in service");
  expect(pmWorkers.map((worker) => [worker.name, worker.deploy]).filter(([, deploy]) => deploy !== "actions")).toEqual(
    [],
  );

  const notify = pmWorkers.find((worker) => worker.name === "pm-notify");
  expect(notify).toMatchObject({ deploy: "actions", workflow: "pm-notify-deploy.yml" });
  const wrapper = readFileSync(join(ROOT, ".github", "workflows", "pm-notify-deploy.yml"), "utf8");
  expect(wrapper).toContain("pm-stack/notify-relay/**");
  expect(wrapper).toContain("uses: ./.github/workflows/cf-worker-versions-release.yml");
  expect(wrapper).toContain("worker: pm-notify");
});

test("oracle: the separately released Launchpad Worker is discoverable by the live census", () => {
  const config = readFileSync(join(ROOT, "pkgs/id-explorer/wrangler.launchpad.jsonc"), "utf8");
  expect(config).toContain('"name": "id-launchpad"');
  expect(listed.workers.find((worker) => worker.name === "id-launchpad")).toMatchObject({
    path: "pkgs/id-explorer",
    state: "in service",
    deploy: "actions",
    workflow: "id-explorer-deploy.yml",
    address: "https://id-launchpad.developing-today.workers.dev",
  });
});

test("what is not deployed or internal RPC-only has no address, and public in-service Workers have one", () => {
  for (const w of listed.workers) {
    const expectAddress = w.state === "in service" && !isInternalRpcOnly(w.name, w.path);
    expect([w.name, w.state, expectAddress, w.address !== null]).toEqual([
      w.name,
      w.state,
      expectAddress,
      expectAddress,
    ]);
  }
});
