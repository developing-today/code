// Turso management operations from the app (#14257).
//
// Oracles: the issue's acceptance criteria, written out by hand —
// the operations run through a workflow with the organisation token
// never in the Worker/console, the workflow's outcome is visible, and
// a failed workflow is a failure, not a silent no-op. The token-name
// scan's oracle is the repository itself: the organisation token's
// secret name may appear only in explicitly allowlisted Fleet OIDC
// workflows (pm-turso-admin.yml and fleet-hosted-deploy.yml) plus the
// console source constant reference.
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { readConfig, type Config } from "../src/config.ts";
import { Ops, type Run } from "../src/ops.ts";
import {
  TURSO_ADMIN_WORKFLOW,
  TURSO_GROUP,
  TURSO_ORG_TOKEN_SECRET,
  tursoAdminInputs,
  tursoAdminRequest,
  tursoAdminRun,
} from "../src/turso-admin.ts";

const ROOT = join(import.meta.dir, "..", "..", "..");
const WORKFLOW = readFileSync(join(ROOT, ".github", "workflows", TURSO_ADMIN_WORKFLOW), "utf8");

function workflowRunScript(stepName: string): string {
  const lines = WORKFLOW.split("\n");
  const start = lines.findIndex((line) => line.trim() === `- name: ${stepName}`);
  const nextStep = lines.findIndex((line, index) => index > start && /^      - name: /.test(line));
  const end = nextStep < 0 ? lines.length : nextStep;
  const run = lines.findIndex((line, index) => index > start && index < end && line.trim() === "run: |");
  if (start < 0 || end < 0 || run < 0) throw new Error(`workflow step ${stepName} has no run block`);
  return lines
    .slice(run + 1, end)
    .map((line) => (line.startsWith("          ") ? line.slice(10) : ""))
    .join("\n");
}

const ADMIN_INPUTS = {
  INPUT_OPERATION: "cleanup-test",
  INPUT_DATABASE: "pm-acceptance-agent-next-20-14257-20261204",
  INPUT_GROUP: TURSO_GROUP,
  INPUT_EXPIRY: "1d",
  INPUT_SECRET_NAME: "TURSO_ACCEPTANCE_AGENT_NEXT_20_14257",
  INPUT_CONFIRM_DATABASE: "pm-acceptance-agent-next-20-14257-20261204",
};

function validateAdminInputs(overrides: Partial<typeof ADMIN_INPUTS> = {}) {
  return Bun.spawnSync(["bash", "-c", workflowRunScript("Refuse a malformed request")], {
    env: {
      PATH: process.env.PATH ?? "/usr/bin:/bin",
      ...ADMIN_INPUTS,
      ...overrides,
    },
    stdout: "pipe",
    stderr: "pipe",
  });
}

test("a request: what each operation must name, and what is refused", () => {
  expect(tursoAdminRequest({ operation: "create-db", database: "fleet-new" })).toEqual({
    operation: "create-db",
    database: "fleet-new",
    group: TURSO_GROUP,
    expiry: null,
    secretName: null,
  });
  expect(
    tursoAdminRequest({ operation: "mint-token", database: "fleet-new", secret_name: "turso_fleet_new_rw_token" }),
  ).toEqual({
    operation: "mint-token",
    database: "fleet-new",
    group: null,
    expiry: "4w",
    secretName: "turso_fleet_new_rw_token",
  });
  for (const bad of [
    { operation: "drop-db", database: "fleet-new" },
    { operation: "cleanup-test", database: "pm-acceptance-fleet-new" },
    { operation: "create-db", database: "Fleet New" },
    { operation: "create-db", database: "../x" },
    { operation: "create-db", database: "fleet-new", group: "other-group" },
    { operation: "mint-token", database: "fleet-new" }, // no secret name to hold the token
    { operation: "mint-token", database: "fleet-new", secret_name: "has space" },
    { operation: "mint-token", database: "fleet-new", secret_name: "bad-name" },
    { operation: "mint-token", database: "fleet-new", secret_name: "GITHUB_TOKEN" },
    { operation: "mint-token", database: "fleet-new", secret_name: "github_token" },
    { operation: "mint-token", database: "fleet-new", secret_name: "TURSO_PLATFORM_API_TOKEN" },
    { operation: "mint-token", database: "fleet-new", secret_name: "turso_platform_api_token" },
    { operation: "mint-token", database: "fleet-new", secret_name: "REPO_AUTOMATION_TOKEN" },
    { operation: "mint-token", database: "fleet-new", secret_name: "ok_name", expiry: "a while" },
  ]) {
    expect(() => tursoAdminRequest(bad)).toThrow();
  }
});

test("dispatch inputs carry names and choices only, never a token value", () => {
  expect(tursoAdminInputs(tursoAdminRequest({ operation: "create-db", database: "fleet-new" }))).toEqual({
    operation: "create-db",
    database: "fleet-new",
    group: TURSO_GROUP,
  });
  const mint = tursoAdminInputs(
    tursoAdminRequest({
      operation: "mint-token",
      database: "fleet-new",
      secret_name: "turso_fleet_new_rw_token",
      expiry: "30d",
    }),
  );
  expect(mint).toEqual({
    operation: "mint-token",
    database: "fleet-new",
    expiry: "30d",
    secret_name: "turso_fleet_new_rw_token",
  });
  expect(JSON.stringify(mint)).not.toContain("Bearer");
});

test("a run's outcome: a failure stays a failure", () => {
  const base = { created_at: "2026-11-25T00:00:00Z", html_url: "https://example.invalid/run/1" };
  expect(tursoAdminRun({ ...base, status: "completed", conclusion: "success" })).toEqual({
    state: "success",
    failed: false,
    at: base.created_at,
    url: base.html_url,
  });
  expect(tursoAdminRun({ ...base, status: "completed", conclusion: "failure" }).failed).toBe(true);
  expect(tursoAdminRun({ ...base, status: "completed", conclusion: null }).state).toBe("unknown");
  expect(tursoAdminRun({ ...base, status: "in_progress", conclusion: null })).toEqual({
    state: "in_progress",
    failed: false,
    at: base.created_at,
    url: base.html_url,
  });
});

test("the workflow: born --tursodb in the named group, minted token straight into the secret store", () => {
  expect(WORKFLOW).toContain("workflow_dispatch");
  expect(WORKFLOW).toContain("--tursodb");
  expect(WORKFLOW).toContain("--group");
  expect(WORKFLOW).toContain("gh secret set");
  // The minted token is never printed: no step echoes the token file.
  expect(WORKFLOW).not.toMatch(/echo[^|\n]*token_file/);
  expect(WORKFLOW).not.toMatch(/cat[^|\n]*token_file/);
  // GitHub expressions never enter shell program text; inputs arrive through env.
  const runScripts: string[] = [];
  let inRun = false;
  for (const line of WORKFLOW.split("\n")) {
    if (/^        run: \|$/.test(line)) {
      inRun = true;
    } else if (inRun && line.trim() && !line.startsWith("          ")) {
      inRun = false;
    } else if (inRun) {
      runScripts.push(line.slice(10));
    }
  }
  expect(runScripts.join("\n")).not.toContain("${{");
  expect(WORKFLOW).toContain("INPUT_DATABASE: ${{ inputs.database }}");
  expect(WORKFLOW).toContain("INPUT_SECRET_NAME: ${{ inputs.secret_name }}");
  expect(WORKFLOW).toContain('== GITHUB_* || "$secret_name_upper" == TURSO_PLATFORM_API_TOKEN');
  expect(WORKFLOW).toContain("REPO_AUTOMATION_TOKEN");
});

test("cleanup-test accepts only a named throwaway database, its exact confirmation, and a temporary secret", () => {
  expect(validateAdminInputs().exitCode).toBe(0);
  for (const bad of [
    { INPUT_DATABASE: "production-db" },
    { INPUT_CONFIRM_DATABASE: "pm-acceptance-other" },
    { INPUT_SECRET_NAME: "PRODUCTION_TOKEN" },
    { INPUT_SECRET_NAME: "TURSO_ACCEPTANCE_" },
    { INPUT_OPERATION: "drop-db" },
  ]) {
    expect(validateAdminInputs(bad).exitCode).not.toBe(0);
  }

  const cleanup = workflowRunScript("Destroy the test database and temporary secret");
  expect(WORKFLOW).toContain("- cleanup-test");
  expect(WORKFLOW).toContain("confirm_database:");
  expect(WORKFLOW).toContain("INPUT_CONFIRM_DATABASE: ${{ inputs.confirm_database }}");
  expect(WORKFLOW).toContain("if: inputs.operation == 'cleanup-test'");
  expect(cleanup).toContain('turso db destroy "$INPUT_DATABASE" --yes');
  expect(cleanup).toContain('gh secret delete "$INPUT_SECRET_NAME" --repo "$GITHUB_REPOSITORY"');
  expect(cleanup).toContain('turso db list --group "$INPUT_GROUP"');
  expect(cleanup).toContain("$1 == name");
  expect(cleanup).not.toContain("gh secret list");
  expect(cleanup).not.toMatch(/echo[^\n]*\$TURSO_API_TOKEN/);
  expect(cleanup).not.toMatch(/cat[^\n]*token_file/);

  // Cleanup remains a workflow-only action, never an app-dispatched operation.
  expect(() => tursoAdminRequest({ operation: "cleanup-test", database: ADMIN_INPUTS.INPUT_DATABASE })).toThrow();
});

test("the organisation token comes from the scoped Fleet OIDC lookup", () => {
  const FLEET_HOSTED_DEPLOY_WORKFLOW = "fleet-hosted-deploy.yml";
  const fleetHostedWorkflow = readFileSync(join(ROOT, ".github", "workflows", FLEET_HOSTED_DEPLOY_WORKFLOW), "utf8");

  expect(WORKFLOW).toContain(TURSO_ORG_TOKEN_SECRET);
  expect(WORKFLOW).toContain("id-token: write");
  expect(WORKFLOW).toContain("fleet-secrets-turso-admin");
  expect(WORKFLOW).not.toContain("secrets.TURSO_PLATFORM_API_TOKEN");

  // M4-A (#35999) legitimately uses Fleet OIDC (`id-token: write` + `fleet-secrets-turso-admin`)
  // in fleet-hosted-deploy.yml to idempotently provision `fleet-host-telemetry` (P3-1) without
  // ever reading a raw `secrets.TURSO_PLATFORM_API_TOKEN` GitHub secret.
  expect(fleetHostedWorkflow).toContain(TURSO_ORG_TOKEN_SECRET);
  expect(fleetHostedWorkflow).toContain("id-token: write");
  expect(fleetHostedWorkflow).toContain("fleet-secrets-turso-admin");
  expect(fleetHostedWorkflow).not.toContain("secrets.TURSO_PLATFORM_API_TOKEN");

  const tracked = Bun.spawnSync(["git", "ls-files", "--", ".github/workflows", "pm-stack/console"], { cwd: ROOT })
    .stdout.toString()
    .split("\n")
    .filter(Boolean);
  const holders = tracked.filter((f) => readFileSync(join(ROOT, f), "utf8").includes(TURSO_ORG_TOKEN_SECRET));
  expect(holders.sort()).toEqual(
    [
      `.github/workflows/${TURSO_ADMIN_WORKFLOW}`,
      `.github/workflows/${FLEET_HOSTED_DEPLOY_WORKFLOW}`,
      "pm-stack/console/src/turso-admin.ts",
    ].sort(),
  );
  // The console names it (documentation of the split) but never reads a secret value.
  const consoleSrc = tracked
    .filter((f) => f.startsWith("pm-stack/console/src/"))
    .map((f) => readFileSync(join(ROOT, f), "utf8"))
    .join("\n");
  expect(consoleSrc).not.toMatch(/secrets.*TURSO|TURSO.*secret store value/);
});

const CFG: Config = readConfig({
  HOME: "/h",
  PM_CONSOLE_OWNER_EMAILS: "owner@example.com",
  PM_CONSOLE_ANDROID_SHA256: Array(32).fill("AB").join(":"),
});

test("Ops dispatches the admin workflow on main and reads its last run", async () => {
  const calls: { argv: string[]; stdin?: string }[] = [];
  const run: Run = async (argv, opts) => {
    calls.push({ argv, stdin: opts?.stdin });
    const path = argv.find((a) => a.startsWith("repos/")) ?? "";
    if (path.includes("/runs")) {
      return {
        code: 0,
        stdout: JSON.stringify({
          workflow_runs: [
            {
              status: "completed",
              conclusion: "failure",
              created_at: "2026-11-25T00:00:00Z",
              html_url: "https://example.invalid/run/9",
            },
          ],
        }),
        stderr: "",
      };
    }
    return { code: 0, stdout: "", stderr: "" };
  };
  const ops = new Ops(CFG, run);
  expect(await ops.tursoAdmin({ operation: "create-db", database: "fleet-new" })).toEqual({
    started: "create-db",
    database: "fleet-new",
  });
  const dispatch = calls.find((c) => c.argv.some((a) => a.includes("/dispatches")));
  expect(dispatch?.argv).toContain(`repos/developing-today/code/actions/workflows/${TURSO_ADMIN_WORKFLOW}/dispatches`);
  expect(JSON.parse(dispatch?.stdin ?? "null")).toEqual({
    ref: "main",
    inputs: { operation: "create-db", database: "fleet-new", group: TURSO_GROUP },
  });
  // A failed last run is reported as failed, not hidden.
  expect(await ops.tursoAdminLastRun()).toEqual({
    state: "failure",
    failed: true,
    at: "2026-11-25T00:00:00Z",
    url: "https://example.invalid/run/9",
  });
  // A refused request never reaches GitHub.
  const before = calls.length;
  await expect(ops.tursoAdmin({ operation: "drop-db", database: "fleet-new" })).rejects.toThrow();
  expect(calls.length).toBe(before);
});
