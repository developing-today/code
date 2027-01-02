// Secrets door tests (#17180). Oracles are the issue's acceptance
// criteria and the tenancy rules of design §4.1:
//   1. the door answers a by-name lookup from the Cloudflare-side
//      store with the route named in the response;
//   2. a queue-door token is refused by the secrets door, and a
//      secrets-door token is refused by the queue door (token
//      scoping, both directions);
//   3. the sync path keeps the store current — writes and deletes
//      land, and its answers name entries only, never a value.
// Plus the house fail-closed posture: no credential -> 401, no
// store wired -> 503, malformed name or sync body -> 400 before
// anything is read or written.

import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import { dispatch } from "../src/router.ts";
import { FixtureSecretsStore, KvSecretsStore, SECRETS_ROUTE_NAME } from "../src/secrets-door.ts";
import { bearerReq, BINDING_A, makeHarness } from "./helpers.ts";

const SECRETS_TOKEN = "svc-token-for-secrets-door-a-0123456789abcdef";
const QUEUE_TOKEN = "svc-token-for-queue-door-a-0123456789abcdef";

async function makeDeps(store?: FixtureSecretsStore): Promise<AuthDeps> {
  const fixture = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex(SECRETS_TOKEN),
        binding_id: BINDING_A,
        routes: ["secrets"],
        active: true,
        label: "secrets-door-test",
      },
      {
        sha256: await sha256Hex(QUEUE_TOKEN),
        binding_id: BINDING_A,
        routes: ["queue"],
        active: true,
        label: "queue-door-test",
      },
    ],
  });
  const config = configFromEnv({ TENANCY_FIXTURE_JSON: fixture });
  return store ? { config, secretsStore: store } : { config };
}

test("GitHub Actions secret lookup route exists and refuses a missing OIDC token", async () => {
  const deps = await makeDeps(new FixtureSecretsStore());
  const res = await dispatch(
    new Request("https://fleet-hosted.test/v1/secrets/actions/lookup?name=turso.platform-api-token-muse-cli"),
    deps,
  );
  assert.equal(res.status, 401);
  assert.equal(((await res.json()) as { error: string }).error, "missing_token");
});

test("only the main-branch Turso admin workflow can read the named token", async () => {
  const harness = await makeHarness();
  const store = new FixtureSecretsStore();
  await store.put("turso.platform-api-token-muse-cli", "test-value");
  const deps: AuthDeps = { ...harness.deps, secretsStore: store };
  const now = Math.floor(Date.now() / 1000);
  const claims = {
    iss: "https://token.actions.githubusercontent.com",
    aud: "fleet-secrets-turso-admin",
    sub: "repo:developing-today/code:workflow_dispatch",
    iat: now,
    exp: now + 300,
    repository: "developing-today/code",
    workflow_ref: "developing-today/code/.github/workflows/pm-turso-admin.yml@refs/heads/main",
    ref: "refs/heads/main",
    event_name: "workflow_dispatch",
  };
  const token = await harness.sign(claims);
  const allowed = await dispatch(
    new Request("https://fleet-hosted.test/v1/secrets/actions/lookup?name=turso.platform-api-token-muse-cli", {
      headers: { authorization: `Bearer ${token}` },
    }),
    deps,
  );
  assert.equal(allowed.status, 200);
  assert.equal(allowed.headers.get("cache-control"), "no-store");
  assert.equal(((await allowed.json()) as { value: string }).value, "test-value");

  const wrongRepo = await harness.sign({ ...claims, repository: "another/repo" });
  const deniedRepo = await dispatch(
    new Request("https://fleet-hosted.test/v1/secrets/actions/lookup?name=turso.platform-api-token-muse-cli", {
      headers: { authorization: `Bearer ${wrongRepo}` },
    }),
    deps,
  );
  assert.equal(deniedRepo.status, 403);
  assert.equal(((await deniedRepo.json()) as { error: string }).error, "actions_identity_denied");

  const deniedName = await dispatch(
    new Request("https://fleet-hosted.test/v1/secrets/actions/lookup?name=some-other-secret", {
      headers: { authorization: `Bearer ${token}` },
    }),
    deps,
  );
  assert.equal(deniedName.status, 403);
  assert.equal(((await deniedName.json()) as { error: string }).error, "secret_name_denied");
});

test("Actions grants: deploy workflows read their granted names, nothing else", async () => {
  const harness = await makeHarness();
  const store = new FixtureSecretsStore();
  await store.put("cloudflare.api-token-account-wide", "cf-value");
  await store.put("bitwarden-secrets-manager-access-token.bws", "bws-value");
  await store.put("onepassword.service-account-token", "op-value");
  const deps: AuthDeps = { ...harness.deps, secretsStore: store };
  const now = Math.floor(Date.now() / 1000);
  const base = {
    iss: "https://token.actions.githubusercontent.com",
    aud: "fleet-secrets-turso-admin",
    sub: "repo:developing-today/code:push",
    iat: now,
    exp: now + 300,
    repository: "developing-today/code",
    ref: "refs/heads/main",
  };
  const asWorkflow = (workflow: string, event_name: string) =>
    harness.sign({
      ...base,
      event_name,
      workflow_ref: `developing-today/code/.github/workflows/${workflow}@refs/heads/main`,
    });
  const lookup = (token: string, query: string) =>
    dispatch(
      new Request(`https://fleet-hosted.test/v1/secrets/actions/lookup?${query}`, {
        headers: { authorization: `Bearer ${token}` },
      }),
      deps,
    );

  // A deploy workflow on push reads its granted token, legacy shape.
  const deploy = await asWorkflow("fleet-hosted-deploy.yml", "push");
  const one = await lookup(deploy, "name=cloudflare.api-token-account-wide");
  assert.equal(one.status, 200);
  assert.equal(((await one.json()) as { value: string }).value, "cf-value");

  // The same workflow under an event its grant does not list is denied.
  const wrongEvent = await lookup(
    await asWorkflow("fleet-hosted-deploy.yml", "schedule"),
    "name=cloudflare.api-token-account-wide",
  );
  assert.equal(wrongEvent.status, 403);
  assert.equal(((await wrongEvent.json()) as { error: string }).error, "actions_identity_denied");

  // A granted workflow cannot read a name outside its grant.
  const wrongName = await lookup(deploy, "name=bitwarden-secrets-manager-access-token.bws");
  assert.equal(wrongName.status, 403);
  assert.equal(((await wrongName.json()) as { error: string }).error, "secret_name_denied");

  // A workflow with no grant is denied outright.
  const ungranted = await lookup(
    await asWorkflow("fleet-hosted-worker-tests.yml", "workflow_dispatch"),
    "name=cloudflare.api-token-account-wide",
  );
  assert.equal(ungranted.status, 403);
  assert.equal(((await ungranted.json()) as { error: string }).error, "actions_identity_denied");

  // A multi-name grant answers with an entries list.
  const proof = await asWorkflow("fleet-two-secret-proof.yml", "workflow_dispatch");
  const multi = await lookup(
    proof,
    "name=bitwarden-secrets-manager-access-token.bws&name=onepassword.service-account-token",
  );
  assert.equal(multi.status, 200);
  const multiBody = (await multi.json()) as { entries: { name: string; value?: string }[] };
  assert.equal(multiBody.entries.length, 2);
  assert.equal(multiBody.entries[0].value, "bws-value");
  assert.equal(multiBody.entries[1].value, "op-value");

  // One name outside the grant denies the whole multi-name request.
  const mixed = await lookup(
    proof,
    "name=bitwarden-secrets-manager-access-token.bws&name=cloudflare.api-token-account-wide",
  );
  assert.equal(mixed.status, 403);
  assert.equal(((await mixed.json()) as { error: string }).error, "secret_name_denied");

  // The id-nav release workflow (#34996) reads the id-nav service
  // token, on push and workflow_dispatch — the same name the mcpx
  // grant above hands to the mcpx release, for its own caller.
  await store.put("mcpx.id-nav-service-token", "nav-value");
  const navDeploy = await asWorkflow("id-nav-auto-release.yml", "push");
  const navRead = await lookup(navDeploy, "name=mcpx.id-nav-service-token");
  assert.equal(navRead.status, 200);
  assert.equal(((await navRead.json()) as { value: string }).value, "nav-value");
  const navDispatch = await asWorkflow("id-nav-auto-release.yml", "workflow_dispatch");
  assert.equal((await lookup(navDispatch, "name=mcpx.id-nav-service-token")).status, 200);
  const navWrongEvent = await lookup(
    await asWorkflow("id-nav-auto-release.yml", "schedule"),
    "name=mcpx.id-nav-service-token",
  );
  assert.equal(navWrongEvent.status, 403);
  const navWrongName = await lookup(navDeploy, "name=fleet.hosted-mcp-service-token");
  assert.equal(navWrongName.status, 403);
  assert.equal(((await navWrongName.json()) as { error: string }).error, "secret_name_denied");

  // The same grant also hands the workflow the Cloudflare deploy
  // token, which its release uses only for the R2 bucket-ensure step
  // (the GitHub-staged token is Workers-scoped and cannot see R2,
  // #34996) — same events; the schedule event is denied for it too.
  const navCf = await lookup(navDeploy, "name=cloudflare.api-token-account-wide");
  assert.equal(navCf.status, 200);
  assert.equal(((await navCf.json()) as { value: string }).value, "cf-value");
  assert.equal((await lookup(navDispatch, "name=cloudflare.api-token-account-wide")).status, 200);
  const navCfWrongEvent = await lookup(
    await asWorkflow("id-nav-auto-release.yml", "schedule"),
    "name=cloudflare.api-token-account-wide",
  );
  assert.equal(navCfWrongEvent.status, 403);

  // mcpx-auto-release.yml (#35123) reads fleet.hosted-secrets-token so
  // POST /admin/enroll can deliver enrolled credentials via POST /v1/secrets/sync.
  await store.put("fleet.hosted-secrets-token", "secrets-door-value");
  const mcpxDeploy = await asWorkflow("mcpx-auto-release.yml", "push");
  const mcpxRead = await lookup(mcpxDeploy, "name=fleet.hosted-secrets-token");
  assert.equal(mcpxRead.status, 200);
  assert.equal(((await mcpxRead.json()) as { value: string }).value, "secrets-door-value");
  const mcpxDispatch = await asWorkflow("mcpx-auto-release.yml", "workflow_dispatch");
  assert.equal((await lookup(mcpxDispatch, "name=fleet.hosted-secrets-token")).status, 200);
  const mcpxWrongEvent = await lookup(
    await asWorkflow("mcpx-auto-release.yml", "schedule"),
    "name=fleet.hosted-secrets-token",
  );
  assert.equal(mcpxWrongEvent.status, 403);
  const mcpxWrongName = await lookup(mcpxDeploy, "name=bws.access-token");
  assert.equal(mcpxWrongName.status, 403);
  assert.equal(((await mcpxWrongName.json()) as { error: string }).error, "secret_name_denied");
  await store.put("mcpx.id-key-vault-kek", "vault-kek-test-value");
  assert.equal((await lookup(mcpxDeploy, "name=mcpx.id-key-vault-kek")).status, 200);
  assert.equal((await lookup(mcpxDeploy, "name=cloudflare.api-token-account-wide")).status, 200);

  // id-explorer-deploy.yml reads the four android-signing entries so
  // its publish job can sign the Launchpad APK in Actions. Push and
  // workflow_dispatch on main only; the release event (tag ref) and
  // every other name stay denied.
  for (const name of [
    "android-signing.key-alias",
    "android-signing.keystore-base64",
    "android-signing.keystore-password",
    "android-signing.key-password",
  ]) {
    await store.put(name, `value-for-${name}`);
  }
  const signingQuery = [
    "android-signing.key-alias",
    "android-signing.keystore-base64",
    "android-signing.keystore-password",
    "android-signing.key-password",
  ]
    .map((name) => `name=${name}`)
    .join("&");
  const explorerDeploy = await asWorkflow("id-explorer-deploy.yml", "push");
  const signingRead = await lookup(explorerDeploy, signingQuery);
  assert.equal(signingRead.status, 200);
  const signingBody = (await signingRead.json()) as {
    entries: { name: string; found: boolean; value?: string }[];
  };
  assert.equal(signingBody.entries.length, 4);
  for (const entry of signingBody.entries) {
    assert.equal(entry.found, true);
    assert.equal(entry.value, `value-for-${entry.name}`);
  }
  const explorerDispatch = await asWorkflow("id-explorer-deploy.yml", "workflow_dispatch");
  assert.equal((await lookup(explorerDispatch, signingQuery)).status, 200);
  // The pre-existing Cloudflare grant on the same workflow still reads.
  assert.equal((await lookup(explorerDeploy, "name=cloudflare.api-token-account-wide")).status, 200);
  for (const event of ["release", "schedule"]) {
    const wrongEvent = await lookup(await asWorkflow("id-explorer-deploy.yml", event), signingQuery);
    assert.equal(wrongEvent.status, 403);
  }
  const explorerWrongName = await lookup(explorerDeploy, "name=fleet.hosted-secrets-token");
  assert.equal(explorerWrongName.status, 403);
  assert.equal(((await explorerWrongName.json()) as { error: string }).error, "secret_name_denied");
});

test("Actions grants: vendor-sync.yml reads github-cli.hosts-yml on workflow_dispatch and schedule only", async () => {
  const harness = await makeHarness();
  const store = new FixtureSecretsStore();
  await store.put("github-cli.hosts-yml", "github.com:\n  oauth_token: test-gh-token\n");
  await store.put("cloudflare.api-token-account-wide", "cf-value");
  const deps: AuthDeps = { ...harness.deps, secretsStore: store };
  const now = Math.floor(Date.now() / 1000);
  const asVendorSync = (event_name: string) =>
    harness.sign({
      iss: "https://token.actions.githubusercontent.com",
      aud: "fleet-secrets-turso-admin",
      sub: `repo:developing-today/code:${event_name}`,
      iat: now,
      exp: now + 300,
      repository: "developing-today/code",
      ref: "refs/heads/main",
      event_name,
      workflow_ref: "developing-today/code/.github/workflows/vendor-sync.yml@refs/heads/main",
    });
  const lookup = (token: string, query: string) =>
    dispatch(
      new Request(`https://fleet-hosted.test/v1/secrets/actions/lookup?${query}`, {
        headers: { authorization: `Bearer ${token}` },
      }),
      deps,
    );

  const dispatchToken = await asVendorSync("workflow_dispatch");
  const okDispatch = await lookup(dispatchToken, "name=github-cli.hosts-yml");
  assert.equal(okDispatch.status, 200);
  assert.equal(okDispatch.headers.get("cache-control"), "no-store");
  assert.equal(((await okDispatch.json()) as { value: string }).value, "github.com:\n  oauth_token: test-gh-token\n");

  const scheduleToken = await asVendorSync("schedule");
  const okSchedule = await lookup(scheduleToken, "name=github-cli.hosts-yml");
  assert.equal(okSchedule.status, 200);
  assert.equal(((await okSchedule.json()) as { value: string }).value, "github.com:\n  oauth_token: test-gh-token\n");

  const pushDenied = await lookup(await asVendorSync("push"), "name=github-cli.hosts-yml");
  assert.equal(pushDenied.status, 403);
  assert.equal(((await pushDenied.json()) as { error: string }).error, "actions_identity_denied");

  const wrongName = await lookup(dispatchToken, "name=cloudflare.api-token-account-wide");
  assert.equal(wrongName.status, 403);
  assert.equal(((await wrongName.json()) as { error: string }).error, "secret_name_denied");
});

function syncReq(token: string, body: unknown): Request {
  return bearerReq("/v1/secrets/sync", token, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

test("lookup answers by name from the store, with the route named", async () => {
  const deps = await makeDeps(new FixtureSecretsStore());
  const sync = await dispatch(
    syncReq(SECRETS_TOKEN, { entries: [{ name: "demo-secret", value: "demo-value-1" }] }),
    deps,
  );
  assert.equal(sync.status, 200);

  const res = await dispatch(bearerReq("/v1/secrets/lookup?name=demo-secret", SECRETS_TOKEN), deps);
  assert.equal(res.status, 200);
  const body = (await res.json()) as Record<string, unknown>;
  assert.equal(body.name, "demo-secret");
  assert.equal(body.found, true);
  assert.equal(body.route, SECRETS_ROUTE_NAME);
  assert.equal(body.value, "demo-value-1");
});

test("lookup of an unknown name answers found:false and no value", async () => {
  const deps = await makeDeps(new FixtureSecretsStore());
  const res = await dispatch(bearerReq("/v1/secrets/lookup?name=never-synced", SECRETS_TOKEN), deps);
  assert.equal(res.status, 200);
  const body = (await res.json()) as Record<string, unknown>;
  assert.equal(body.found, false);
  assert.equal(body.route, SECRETS_ROUTE_NAME);
  assert.ok(!("value" in body));
});

test("token scoping is refused in both directions", async () => {
  const deps = await makeDeps(new FixtureSecretsStore());
  // A queue-door token at the secrets door.
  const wrongDoor = await dispatch(bearerReq("/v1/secrets/lookup?name=demo-secret", QUEUE_TOKEN), deps);
  assert.equal(wrongDoor.status, 403);
  assert.equal(((await wrongDoor.json()) as { error: string }).error, "service_token_route_scope");
  // A secrets-door token at the queue door.
  const wrongDoorBack = await dispatch(bearerReq("/v1/queue/health", SECRETS_TOKEN, { method: "POST" }), deps);
  assert.equal(wrongDoorBack.status, 403);
  assert.equal(((await wrongDoorBack.json()) as { error: string }).error, "service_token_route_scope");
});

test("the sync path keeps the store current and answers names only", async () => {
  const deps = await makeDeps(new FixtureSecretsStore());
  const first = await dispatch(
    syncReq(SECRETS_TOKEN, {
      entries: [
        { name: "alpha-secret", value: "alpha-value-1" },
        { name: "beta-secret", value: "beta-value-1" },
      ],
    }),
    deps,
  );
  assert.equal(first.status, 200);
  const firstText = await first.text();
  const firstBody = JSON.parse(firstText) as { route: string; written: string[]; deleted: string[] };
  assert.equal(firstBody.route, SECRETS_ROUTE_NAME);
  assert.deepEqual(firstBody.written, ["alpha-secret", "beta-secret"]);
  assert.deepEqual(firstBody.deleted, []);
  // Names only: no synced value appears anywhere in the answer.
  assert.ok(!firstText.includes("alpha-value-1"));
  assert.ok(!firstText.includes("beta-value-1"));

  // A later pass rotates one value and deletes the other entry.
  const second = await dispatch(
    syncReq(SECRETS_TOKEN, {
      entries: [{ name: "alpha-secret", value: "alpha-value-2" }],
      delete: ["beta-secret"],
    }),
    deps,
  );
  assert.equal(second.status, 200);
  const secondBody = (await second.json()) as { written: string[]; deleted: string[] };
  assert.deepEqual(secondBody.written, ["alpha-secret"]);
  assert.deepEqual(secondBody.deleted, ["beta-secret"]);

  const rotated = (await (
    await dispatch(bearerReq("/v1/secrets/lookup?name=alpha-secret", SECRETS_TOKEN), deps)
  ).json()) as { found: boolean; value?: string };
  assert.equal(rotated.found, true);
  assert.equal(rotated.value, "alpha-value-2");
  const gone = (await (
    await dispatch(bearerReq("/v1/secrets/lookup?name=beta-secret", SECRETS_TOKEN), deps)
  ).json()) as { found: boolean };
  assert.equal(gone.found, false);
});

test("the door fails closed: no credential, no store, malformed input", async () => {
  const deps = await makeDeps(new FixtureSecretsStore());
  const anon = await dispatch(new Request("https://fleet-hosted.test/v1/secrets/lookup?name=x"), deps);
  assert.equal(anon.status, 401);

  const bare = await makeDeps();
  const unconfigured = await dispatch(bearerReq("/v1/secrets/lookup?name=x", SECRETS_TOKEN), bare);
  assert.equal(unconfigured.status, 503);
  assert.equal(((await unconfigured.json()) as { error: string }).error, "secrets_store_not_configured");

  const badName = await dispatch(bearerReq("/v1/secrets/lookup?name=bad%20name", SECRETS_TOKEN), deps);
  assert.equal(badName.status, 400);
  assert.equal(((await badName.json()) as { error: string }).error, "invalid_secret_name");

  const noName = await dispatch(bearerReq("/v1/secrets/lookup", SECRETS_TOKEN), deps);
  assert.equal(noName.status, 400);

  const emptyValue = await dispatch(syncReq(SECRETS_TOKEN, { entries: [{ name: "ok-name", value: "" }] }), deps);
  assert.equal(emptyValue.status, 400);
  const emptySync = await dispatch(syncReq(SECRETS_TOKEN, {}), deps);
  assert.equal(emptySync.status, 400);
});

test("the KV-backed store serves the same by-name contract", async () => {
  const backing = new Map<string, string>();
  const kv = {
    get: async (key: string) => backing.get(key) ?? null,
    put: async (key: string, value: string) => {
      backing.set(key, value);
    },
    delete: async (key: string) => {
      backing.delete(key);
    },
    list: async () => ({
      keys: [...backing.keys()].map((name) => ({ name })),
      list_complete: true,
    }),
  };
  const store = new KvSecretsStore(kv);
  assert.equal(await store.get("gamma-secret"), null);
  await store.put("gamma-secret", "gamma-value");
  assert.equal(await store.get("gamma-secret"), "gamma-value");
  assert.deepEqual(await store.listNames(), ["gamma-secret"]);
  assert.equal(await store.delete("gamma-secret"), true);
  assert.equal(await store.delete("gamma-secret"), false);
  assert.equal(await store.get("gamma-secret"), null);
});

test("the KV-backed store caches positives in-isolate, never negatives (oracle: billed KV gets)", async () => {
  const backing = new Map<string, string>();
  let gets = 0;
  const kv = {
    get: async (key: string) => {
      gets += 1;
      return backing.get(key) ?? null;
    },
    put: async (key: string, value: string) => {
      backing.set(key, value);
    },
    delete: async (key: string) => {
      backing.delete(key);
    },
    list: async () => ({ keys: [], list_complete: true }),
  };
  // A fresh store per request is the production shape (buildDeps);
  // the cache must survive across instances in one isolate.
  assert.equal(await new KvSecretsStore(kv).get("delta-secret"), null);
  assert.equal(await new KvSecretsStore(kv).get("delta-secret"), null);
  assert.equal(gets, 2, "negatives are not cached");
  backing.set("delta-secret", "delta-value");
  assert.equal(await new KvSecretsStore(kv).get("delta-secret"), "delta-value");
  assert.equal(await new KvSecretsStore(kv).get("delta-secret"), "delta-value");
  assert.equal(gets, 3, "second positive lookup skips the billed KV get");
  await new KvSecretsStore(kv).put("delta-secret", "delta-rotated");
  assert.equal(await new KvSecretsStore(kv).get("delta-secret"), "delta-rotated");
  assert.equal(gets, 3, "put through this isolate updates the cache");
  assert.equal(await new KvSecretsStore(kv).delete("delta-secret"), true);
  assert.equal(gets, 3, "delete of a cached name skips the existence get");
  assert.equal(await new KvSecretsStore(kv).get("delta-secret"), null);
  assert.equal(gets, 4, "delete evicts; the next lookup re-reads KV");
});

test("Actions OIDC write: pm-service-deploy.yml on main writes only granted names and never deletes", async () => {
  const harness = await makeHarness();
  const store = new FixtureSecretsStore();
  const deps: AuthDeps = { ...harness.deps, secretsStore: store };
  const now = Math.floor(Date.now() / 1000);
  const signFor = (workflow: string, ref: string, event_name = "push") =>
    harness.sign({
      iss: "https://token.actions.githubusercontent.com",
      aud: "fleet-secrets-turso-admin",
      sub: `repo:developing-today/code:${event_name}`,
      iat: now,
      exp: now + 300,
      repository: "developing-today/code",
      ref,
      event_name,
      workflow_ref: `developing-today/code/.github/workflows/${workflow}@${ref}`,
    });
  const sync = (token: string | null, body: unknown) =>
    dispatch(
      new Request("https://fleet-hosted.test/v1/secrets/actions/sync", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          ...(token ? { authorization: `Bearer ${token}` } : {}),
        },
        body: JSON.stringify(body),
      }),
      deps,
    );

  // Missing bearer token -> 401.
  assert.equal((await sync(null, { entries: [{ name: "pm-service.access-aud", value: "v" }] })).status, 401);

  const goodToken = await signFor("pm-service-deploy.yml", "refs/heads/main", "push");
  const ok = await sync(goodToken, {
    entries: [{ name: "pm-service.access-aud", value: "aud-123" }],
  });
  assert.equal(ok.status, 200);
  const okBody = (await ok.json()) as { written: string[]; deleted: string[] };
  assert.deepEqual(okBody.written, ["pm-service.access-aud"]);
  assert.deepEqual(okBody.deleted, []);
  assert.equal(await store.get("pm-service.access-aud"), "aud-123");

  // Pull-request ref is denied.
  const prToken = await signFor("pm-service-deploy.yml", "refs/pull/42/merge", "pull_request");
  assert.equal((await sync(prToken, { entries: [{ name: "pm-service.access-aud", value: "evil" }] })).status, 403);

  // Wrong workflow is denied.
  const otherWf = await signFor("fleet-hosted-deploy.yml", "refs/heads/main", "push");
  assert.equal((await sync(otherWf, { entries: [{ name: "pm-service.access-aud", value: "evil" }] })).status, 403);

  // Secret outside write grant is denied.
  const badName = await sync(goodToken, {
    entries: [{ name: "cloudflare.api-token-account-wide", value: "evil" }],
  });
  assert.equal(badName.status, 403);
  assert.equal(((await badName.json()) as { error: string }).error, "secret_name_denied");

  // Deletes are refused.
  const del = await sync(goodToken, { delete: ["pm-service.access-aud"] });
  assert.equal(del.status, 403);
  assert.equal(((await del.json()) as { error: string }).error, "secret_delete_denied");
});

test("dynamic OIDC grants: org wildcard, workflow, ref, read/write modes, and reserved key hidden from listNames", async () => {
  const {
    DYNAMIC_OIDC_GRANTS_KEY,
    deleteDynamicOidcGrant,
    loadDynamicOidcGrants,
    matchesDynamicOidcGrant,
    upsertDynamicOidcGrant,
  } = await import("../src/secrets-door.ts");
  const store = new FixtureSecretsStore();
  await store.put("cloudflare.api-token-account-wide", "cf-secret");
  const grant = await upsertDynamicOidcGrant(store, {
    id: "devtoday-org-read",
    repo: "developing-today/*",
    workflow: "*",
    ref: "refs/heads/main",
    events: ["push", "workflow_dispatch"],
    mode: "read",
    names: ["cloudflare.api-token-account-wide"],
    tools: ["fleet.secrets.list", "fleet.workflow.dispatch"],
    description: "Org-wide CI read grant",
  });
  assert.equal(grant.id, "devtoday-org-read");
  assert.deepEqual(await store.listNames(), ["cloudflare.api-token-account-wide"]);
  assert.equal((await store.listNames()).includes(DYNAMIC_OIDC_GRANTS_KEY), false);
  assert.equal(
    matchesDynamicOidcGrant(
      grant,
      {
        repository: "developing-today/new-repo",
        workflow_ref: "developing-today/new-repo/.github/workflows/deploy.yml@refs/heads/main",
        ref: "refs/heads/main",
        event_name: "push",
      },
      "read",
    ),
    true,
  );
  assert.equal(
    matchesDynamicOidcGrant(
      grant,
      {
        repository: "other-org/new-repo",
        workflow_ref: "other-org/new-repo/.github/workflows/deploy.yml@refs/heads/main",
        ref: "refs/heads/main",
        event_name: "push",
      },
      "read",
    ),
    false,
  );
  assert.equal(
    matchesDynamicOidcGrant(
      grant,
      {
        repository: "developing-today/new-repo",
        workflow_ref: "developing-today/new-repo/.github/workflows/deploy.yml@refs/heads/main",
        ref: "refs/heads/main",
        event_name: "push",
      },
      "write",
    ),
    false,
  );
  assert.equal(await deleteDynamicOidcGrant(store, "devtoday-org-read"), true);
  assert.deepEqual(await loadDynamicOidcGrants(store), []);
});

test("OIDC MCP grant oracle: mode=mcp allows empty names with tools/scopes, derives scopes, and matches workflow claims", async () => {
  const { deriveScopesFromTools, matchesDynamicOidcGrantForMcp, parseDynamicOidcGrant } = await import(
    "../src/secrets-door.ts"
  );
  const grant = parseDynamicOidcGrant({
    id: "devtoday-ci-mcp",
    repo: "developing-today/*",
    workflow: "ci.yml",
    ref: "refs/heads/*",
    events: ["push", "workflow_dispatch"],
    mode: "mcp",
    tools: ["fleet.repo.git.push", "fleet.repo.patch.apply", "cf.zones.list"],
  });
  assert.equal(grant.mode, "mcp");
  assert.deepEqual(grant.names, []);
  const derived = deriveScopesFromTools(grant.tools ?? []);
  assert.equal(derived.includes("fleet:pr:write"), true);
  assert.equal(derived.includes("cf:read"), true);

  assert.equal(
    matchesDynamicOidcGrantForMcp(grant, {
      repository: "developing-today/code",
      workflow_ref: "developing-today/code/.github/workflows/ci.yml@refs/heads/feat/x",
      ref: "refs/heads/feat/x",
      event_name: "push",
    }),
    true,
  );
  assert.equal(
    matchesDynamicOidcGrantForMcp(grant, {
      repository: "other-org/code",
      workflow_ref: "other-org/code/.github/workflows/ci.yml@refs/heads/main",
      ref: "refs/heads/main",
      event_name: "push",
    }),
    false,
  );
  assert.throws(
    () =>
      parseDynamicOidcGrant({
        id: "empty-mcp",
        repo: "developing-today/code",
        workflow: "ci.yml",
        ref: "refs/heads/main",
        events: ["push"],
        mode: "mcp",
      }),
    /mcp grants require at least one tool or scope/,
  );
});

test("canonical authz parity oracle: FLEET_SCOPES matches FLEET_CANONICAL_SCOPES and deriveScopesFromTools covers all 29 MCPX scopes", async () => {
  const { FLEET_CANONICAL_SCOPES, MCPX_CANONICAL_SCOPES } = await import("../../../hosted-primitives/src/authz.ts");
  const { FLEET_SCOPES } = await import("../src/mcp-tools.ts");
  const { deriveScopesFromTools } = await import("../src/secrets-door.ts");

  assert.deepEqual([...FLEET_SCOPES], [...FLEET_CANONICAL_SCOPES]);

  const allDerived = new Set(deriveScopesFromTools(["*"]));
  for (const scope of MCPX_CANONICAL_SCOPES) {
    assert.equal(allDerived.has(scope), true, `deriveScopesFromTools(['*']) missing ${scope}`);
  }
  assert.equal(allDerived.size, MCPX_CANONICAL_SCOPES.length);

  const fleetDerived = new Set(deriveScopesFromTools(["fleet.*"]));
  assert.deepEqual(fleetDerived, new Set(FLEET_SCOPES));

  // Regression checks for the 12 scopes previously omitted by deriveScopesFromTools.
  assert.equal(deriveScopesFromTools(["fleet.queue.cancel"]).includes("fleet:queue:admin"), true);
  assert.equal(deriveScopesFromTools(["fleet.secrets.list"]).includes("fleet:secrets:meta"), true);
  assert.equal(deriveScopesFromTools(["fleet.bridge.send"]).includes("fleet:bridge"), true);
  assert.equal(deriveScopesFromTools(["fleet.kv.pipeline"]).includes("fleet:kv"), true);
  assert.equal(deriveScopesFromTools(["fleet.decisions.feed"]).includes("fleet:decisions"), true);
  assert.equal(deriveScopesFromTools(["fleet.feed.get"]).includes("fleet:feed"), true);
  assert.equal(deriveScopesFromTools(["fleet.repo.milestones.create"]).includes("fleet:github:admin"), true);
  assert.equal(deriveScopesFromTools(["launchpad.catalog.search"]).includes("launchpad:catalog:read"), true);
  assert.equal(deriveScopesFromTools(["launchpad.app.publish"]).includes("launchpad:write"), true);
  assert.equal(deriveScopesFromTools(["id.nav"]).includes("id:nav:read"), true);
  assert.equal(deriveScopesFromTools(["id.record.write"]).includes("id:write"), true);
  assert.equal(deriveScopesFromTools(["atlas.admin.reindex"]).includes("atlas:admin"), true);
});

test("OIDC verify oracle: preserves all verified GitHub claims in oidc_claims and enforces strict grant intersection", async () => {
  const { handleOidcVerifyForMcp, upsertDynamicOidcGrant, MCPX_OIDC_AUDIENCE } = await import("../src/secrets-door.ts");
  const ACTIONS_OIDC_ISSUER = "https://token.actions.githubusercontent.com";

  const keyPair = await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  );
  const pubJwk = {
    ...(await crypto.subtle.exportKey("jwk", keyPair.publicKey)),
    kid: "oidc-test-kid",
    kty: "RSA",
    alg: "RS256",
    use: "sig",
  };
  const b64u = (obj: unknown) => btoa(JSON.stringify(obj)).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
  const nowSec = Math.floor(Date.now() / 1000);
  const fullClaims = {
    iss: ACTIONS_OIDC_ISSUER,
    aud: MCPX_OIDC_AUDIENCE,
    sub: "repo:developing-today/code:ref:refs/heads/feat/oidc",
    jti: "jti-abc-123",
    ref: "refs/heads/feat/oidc",
    head_ref: "feat/oidc",
    base_ref: "main",
    ref_type: "branch",
    sha: "deadbeef1234",
    repository: "developing-today/code",
    repository_owner: "developing-today",
    repository_owner_id: "123",
    repository_id: "456",
    repository_visibility: "private",
    run_id: "7890",
    run_number: "42",
    run_attempt: "2",
    actor: "octocat",
    actor_id: "99",
    workflow: "CI",
    workflow_ref: "developing-today/code/.github/workflows/ci.yml@refs/heads/feat/oidc",
    job_workflow_ref: "developing-today/code/.github/workflows/ci.yml@refs/heads/feat/oidc",
    event_name: "push",
    environment: "production",
    runner_environment: "github-hosted",
    custom_extra_claim: "keep-me",
    iat: nowSec - 10,
    exp: nowSec + 300,
  };
  const header = b64u({ alg: "RS256", kid: "oidc-test-kid", typ: "JWT" });
  const payload = b64u(fullClaims);
  const sigBuf = await crypto.subtle.sign(
    "RSASSA-PKCS1-v1_5",
    keyPair.privateKey,
    new TextEncoder().encode(`${header}.${payload}`),
  );
  let sigBin = "";
  for (const b of new Uint8Array(sigBuf)) sigBin += String.fromCharCode(b);
  const sig = btoa(sigBin).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
  const jwt = `${header}.${payload}.${sig}`;

  const kv = new Map<string, string>();
  const store = {
    get: async (k: string) => kv.get(k) ?? null,
    put: async (k: string, v: string) => {
      kv.set(k, v);
    },
    delete: async (k: string) => {
      kv.delete(k);
    },
    list: async () => [...kv.keys()],
  };
  await upsertDynamicOidcGrant(store, {
    id: "g-full-claims",
    repo: "developing-today/code",
    workflow: "ci.yml",
    ref: "refs/heads/*",
    events: ["push"],
    mode: "mcp",
    scopes: ["fleet:read"],
    tools: ["fleet.repo.branches.list"],
  });

  const deps: any = {
    secretsStore: store,
    jwksFetcher: async () => ({ keys: [pubJwk] }),
    now: () => nowSec * 1000,
  };

  const res = await handleOidcVerifyForMcp(
    new Request("https://fleet-hosted.internal/v1/oidc/verify", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ oidc_jwt: jwt, requested_scopes: ["fleet:read", "fleet:pr:merge"] }),
    }),
    { kind: "service", bindingId: "b1", roles: [], serviceLabel: "mcpx" } as any,
    deps,
  );
  assert.equal(res.status, 200);
  const body = (await res.json()) as any;
  assert.equal(body.ok, true);
  assert.equal(body.issuer, ACTIONS_OIDC_ISSUER);
  // Scope intersection cannot widen beyond grant
  assert.deepEqual(body.scopes, ["fleet:read"]);
  // Every standard + custom claim preserved in oidc_claims
  assert.equal(body.oidc_claims.jti, "jti-abc-123");
  assert.equal(body.oidc_claims.run_attempt, "2");
  assert.equal(body.oidc_claims.sha, "deadbeef1234");
  assert.equal(body.oidc_claims.runner_environment, "github-hosted");
  assert.equal(body.oidc_claims.custom_extra_claim, "keep-me");
});

test("actions secrets lookup oracle: accepts both repeated name= and CSV names= and rejects unknown keys or disallowed names", async () => {
  const { handleActionsSecretsLookup, upsertDynamicOidcGrant } = await import("../src/secrets-door.ts");
  const ACTIONS_OIDC_ISSUER = "https://token.actions.githubusercontent.com";
  const ACTIONS_OIDC_AUDIENCE = "fleet-secrets-turso-admin";

  const keyPair = await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  );
  const pubJwk = {
    ...(await crypto.subtle.exportKey("jwk", keyPair.publicKey)),
    kid: "lookup-kid",
    kty: "RSA",
    alg: "RS256",
    use: "sig",
  };
  const b64u = (obj: unknown) => btoa(JSON.stringify(obj)).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
  const nowSec = Math.floor(Date.now() / 1000);
  const header = b64u({ alg: "RS256", kid: "lookup-kid", typ: "JWT" });
  const payload = b64u({
    iss: ACTIONS_OIDC_ISSUER,
    aud: ACTIONS_OIDC_AUDIENCE,
    sub: "repo:developing-today/code:ref:refs/heads/main",
    repository: "developing-today/code",
    workflow_ref: "developing-today/code/.github/workflows/ci.yml@refs/heads/main",
    ref: "refs/heads/main",
    event_name: "push",
    iat: nowSec - 10,
    exp: nowSec + 300,
  });
  const sigBuf = await crypto.subtle.sign(
    "RSASSA-PKCS1-v1_5",
    keyPair.privateKey,
    new TextEncoder().encode(`${header}.${payload}`),
  );
  let sigBin = "";
  for (const b of new Uint8Array(sigBuf)) sigBin += String.fromCharCode(b);
  const jwt = `${header}.${payload}.${btoa(sigBin).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "")}`;

  const kv = new Map<string, string>([
    ["secret.one", "val-one"],
    ["secret.two", "val-two"],
  ]);
  const store = {
    get: async (k: string) => kv.get(k) ?? null,
    put: async (k: string, v: string) => {
      kv.set(k, v);
    },
    delete: async (k: string) => {
      kv.delete(k);
    },
    list: async () => [...kv.keys()],
  };
  await upsertDynamicOidcGrant(store, {
    id: "g-lookup",
    repo: "developing-today/code",
    workflow: "ci.yml",
    ref: "refs/heads/main",
    events: ["push"],
    mode: "read",
    names: ["secret.one", "secret.two"],
  });

  const deps: any = {
    secretsStore: store,
    jwksFetcher: async () => ({ keys: [pubJwk] }),
    now: () => nowSec * 1000,
  };

  // Repeated name=
  const r1 = await handleActionsSecretsLookup(
    new Request("https://fleet-hosted.internal/v1/secrets/actions/lookup?name=secret.one&name=secret.two", {
      headers: { authorization: `Bearer ${jwt}` },
    }),
    deps,
  );
  assert.equal(r1.status, 200);
  const b1 = (await r1.json()) as any;
  assert.equal(b1.entries.length, 2);

  // CSV names=
  const r2 = await handleActionsSecretsLookup(
    new Request("https://fleet-hosted.internal/v1/secrets/actions/lookup?names=secret.one,secret.two", {
      headers: { authorization: `Bearer ${jwt}` },
    }),
    deps,
  );
  assert.equal(r2.status, 200);
  const b2 = (await r2.json()) as any;
  assert.equal(b2.entries.length, 2);

  // Unknown query param still rejected
  await assert.rejects(
    () =>
      handleActionsSecretsLookup(
        new Request("https://fleet-hosted.internal/v1/secrets/actions/lookup?name=secret.one&extra=1", {
          headers: { authorization: `Bearer ${jwt}` },
        }),
        deps,
      ),
    (err: any) => err?.status === 403 && err?.code === "secret_name_denied",
  );
});

test("Actions OIDC grants oracle (P0-1/P3-1/P3-5): read and write policies for fleet-hosted-deploy, cf-worker-versions-release, pm-service-deploy, and id-explorer-deploy", async () => {
  // Oracle (P0-1 / P3-1 / P3-5): each workflow on refs/heads/main may read
  // and write ONLY the exact secrets declared in ACTIONS_GRANTS and
  // ACTIONS_WRITE_GRANTS under its allowed events; ungranted secrets,
  // ungranted events, pull_request refs, and delete operations fail closed 403.
  const {
    FLEET_HOSTED_HOSTS_TOKEN_NAME,
    ROC_PROVENANCE_SIGNING_NAMES,
    TURSO_PLATFORM_MUSE_TOKEN_NAME,
    TURSO_TELEMETRY_TOKEN_NAME,
    TURSO_TELEMETRY_URL_NAME,
  } = await import("../src/secrets-door.ts");

  const harness = await makeHarness();
  const store = new FixtureSecretsStore();
  await store.put("cloudflare.api-token-account-wide", "cf-secret-val");
  await store.put("bitwarden-secrets-manager-access-token.bws", "bws-secret-val");
  await store.put("fleet.hosted-secrets-token", "secrets-door-val");
  await store.put(FLEET_HOSTED_HOSTS_TOKEN_NAME, "hosts-token-initial");
  await store.put(TURSO_PLATFORM_MUSE_TOKEN_NAME, "turso-platform-val");
  await store.put(TURSO_TELEMETRY_URL_NAME, "https://fleet-host-telemetry-dezren39.turso.io");
  await store.put(TURSO_TELEMETRY_TOKEN_NAME, "turso-telemetry-jwt-initial");
  await store.put(ROC_PROVENANCE_SIGNING_NAMES[0], "PRIVATE-PEM-INITIAL");
  await store.put(ROC_PROVENANCE_SIGNING_NAMES[1], "PUBLIC-PEM-INITIAL");

  const deps: AuthDeps = { ...harness.deps, secretsStore: store };
  const now = Math.floor(Date.now() / 1000);
  const signFor = (workflow: string, event_name: string, ref = "refs/heads/main") =>
    harness.sign({
      iss: "https://token.actions.githubusercontent.com",
      aud: "fleet-secrets-turso-admin",
      sub: `repo:developing-today/code:${event_name}`,
      iat: now,
      exp: now + 300,
      repository: "developing-today/code",
      ref,
      event_name,
      workflow_ref: `developing-today/code/.github/workflows/${workflow}@${ref}`,
    });

  const lookup = (token: string, query: string) =>
    dispatch(
      new Request(`https://fleet-hosted.test/v1/secrets/actions/lookup?${query}`, {
        headers: { authorization: `Bearer ${token}` },
      }),
      deps,
    );

  const sync = (token: string, body: unknown) =>
    dispatch(
      new Request("https://fleet-hosted.test/v1/secrets/actions/sync", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: `Bearer ${token}`,
        },
        body: JSON.stringify(body),
      }),
      deps,
    );

  const fleetReadQuery = [
    "cloudflare.api-token-account-wide",
    FLEET_HOSTED_HOSTS_TOKEN_NAME,
    TURSO_PLATFORM_MUSE_TOKEN_NAME,
    TURSO_TELEMETRY_URL_NAME,
    TURSO_TELEMETRY_TOKEN_NAME,
  ].join(",");

  // 1. fleet-hosted-deploy.yml (push & workflow_dispatch): read 5, write 3.
  for (const event of ["push", "workflow_dispatch"]) {
    const tok = await signFor("fleet-hosted-deploy.yml", event);
    const readRes = await lookup(tok, `names=${fleetReadQuery}`);
    assert.equal(readRes.status, 200);
    const readBody = (await readRes.json()) as { entries: { name: string; found: boolean; value?: string }[] };
    assert.equal(readBody.entries.length, 5);
    assert.ok(readBody.entries.every((e) => e.found && typeof e.value === "string"));

    const writeRes = await sync(tok, {
      entries: [
        { name: FLEET_HOSTED_HOSTS_TOKEN_NAME, value: `hosts-token-${event}` },
        { name: TURSO_TELEMETRY_URL_NAME, value: `https://telemetry-${event}.turso.io` },
        { name: TURSO_TELEMETRY_TOKEN_NAME, value: `telemetry-jwt-${event}` },
      ],
    });
    assert.equal(writeRes.status, 200);
    const writeText = await writeRes.text();
    assert.equal(writeText.includes(`hosts-token-${event}`), false);
    assert.equal(writeText.includes(`telemetry-jwt-${event}`), false);
    const writeBody = JSON.parse(writeText) as { written: string[]; deleted: string[] };
    assert.deepEqual(writeBody.written, [
      FLEET_HOSTED_HOSTS_TOKEN_NAME,
      TURSO_TELEMETRY_URL_NAME,
      TURSO_TELEMETRY_TOKEN_NAME,
    ]);
    assert.deepEqual(writeBody.deleted, []);
    assert.equal(await store.get(FLEET_HOSTED_HOSTS_TOKEN_NAME), `hosts-token-${event}`);

    // Cannot write read-only Turso platform token or CF deploy token.
    const denyWritePlatform = await sync(tok, {
      entries: [{ name: TURSO_PLATFORM_MUSE_TOKEN_NAME, value: "overwrite" }],
    });
    assert.equal(denyWritePlatform.status, 403);
    assert.equal(((await denyWritePlatform.json()) as { error: string }).error, "secret_name_denied");

    // Cannot delete even a write-granted secret.
    const denyDel = await sync(tok, { delete: [FLEET_HOSTED_HOSTS_TOKEN_NAME] });
    assert.equal(denyDel.status, 403);
    assert.equal(((await denyDel.json()) as { error: string }).error, "secret_delete_denied");
  }

  // 2. cf-worker-versions-release.yml (workflow_dispatch only): read 5, write 3; push denied.
  const releaseDispatch = await signFor("cf-worker-versions-release.yml", "workflow_dispatch");
  const releaseRead = await lookup(releaseDispatch, `names=${fleetReadQuery}`);
  assert.equal(releaseRead.status, 200);
  assert.equal(((await releaseRead.json()) as { entries: unknown[] }).entries.length, 5);

  const releaseWrite = await sync(releaseDispatch, {
    entries: [
      { name: FLEET_HOSTED_HOSTS_TOKEN_NAME, value: "hosts-token-release" },
      { name: TURSO_TELEMETRY_URL_NAME, value: "https://telemetry-release.turso.io" },
      { name: TURSO_TELEMETRY_TOKEN_NAME, value: "telemetry-jwt-release" },
    ],
  });
  assert.equal(releaseWrite.status, 200);
  assert.equal(await store.get(TURSO_TELEMETRY_TOKEN_NAME), "telemetry-jwt-release");

  const releasePush = await signFor("cf-worker-versions-release.yml", "push");
  assert.equal((await lookup(releasePush, `name=${FLEET_HOSTED_HOSTS_TOKEN_NAME}`)).status, 403);
  assert.equal(
    (await sync(releasePush, { entries: [{ name: FLEET_HOSTED_HOSTS_TOKEN_NAME, value: "nope" }] })).status,
    403,
  );

  // 3. pm-service-deploy.yml (push & workflow_dispatch): read hosts token only, write denied.
  for (const event of ["push", "workflow_dispatch"]) {
    const pmTok = await signFor("pm-service-deploy.yml", event);
    const pmRead = await lookup(
      pmTok,
      `names=cloudflare.api-token-account-wide,fleet.hosted-secrets-token,${FLEET_HOSTED_HOSTS_TOKEN_NAME}`,
    );
    assert.equal(pmRead.status, 200);
    const pmBody = (await pmRead.json()) as { entries: { name: string; found: boolean }[] };
    assert.equal(pmBody.entries.length, 3);
    assert.ok(pmBody.entries.every((e) => e.found));

    const pmWriteDenied = await sync(pmTok, {
      entries: [{ name: FLEET_HOSTED_HOSTS_TOKEN_NAME, value: "unauthorized-write" }],
    });
    assert.equal(pmWriteDenied.status, 403);
    assert.equal(((await pmWriteDenied.json()) as { error: string }).error, "secret_name_denied");
  }

  // 4. id-explorer-deploy.yml (push & workflow_dispatch): read+write roc.provenance-ed25519-{private,public}-pem; other writes denied.
  for (const event of ["push", "workflow_dispatch"]) {
    const expTok = await signFor("id-explorer-deploy.yml", event);
    const rocRead = await lookup(expTok, `names=${ROC_PROVENANCE_SIGNING_NAMES.join(",")}`);
    assert.equal(rocRead.status, 200);
    const rocBody = (await rocRead.json()) as { entries: { name: string; found: boolean; value?: string }[] };
    assert.equal(rocBody.entries.length, 2);
    assert.ok(rocBody.entries.every((e) => e.found));

    const rocWrite = await sync(expTok, {
      entries: [
        { name: ROC_PROVENANCE_SIGNING_NAMES[0], value: `PRIVATE-PEM-${event}` },
        { name: ROC_PROVENANCE_SIGNING_NAMES[1], value: `PUBLIC-PEM-${event}` },
      ],
    });
    assert.equal(rocWrite.status, 200);
    assert.equal(await store.get(ROC_PROVENANCE_SIGNING_NAMES[0]), `PRIVATE-PEM-${event}`);
    assert.equal(await store.get(ROC_PROVENANCE_SIGNING_NAMES[1]), `PUBLIC-PEM-${event}`);

    // Other secrets (even read-granted ones like CF deploy token or android signing) cannot be written.
    const expWriteOther = await sync(expTok, {
      entries: [{ name: "cloudflare.api-token-account-wide", value: "evil" }],
    });
    assert.equal(expWriteOther.status, 403);
    assert.equal(((await expWriteOther.json()) as { error: string }).error, "secret_name_denied");

    const expReadOther = await lookup(expTok, `name=${FLEET_HOSTED_HOSTS_TOKEN_NAME}`);
    assert.equal(expReadOther.status, 403);
    assert.equal(((await expReadOther.json()) as { error: string }).error, "secret_name_denied");
  }

  // Wrong event on id-explorer-deploy.yml is denied for write too.
  const expRelease = await signFor("id-explorer-deploy.yml", "release");
  assert.equal(
    (await sync(expRelease, { entries: [{ name: ROC_PROVENANCE_SIGNING_NAMES[0], value: "nope" }] })).status,
    403,
  );
});

// #36355 managed sync: the recurring Bitwarden -> door producer.
function managedReq(body: unknown): Request {
  return bearerReq("/v1/secrets/sync-managed", SECRETS_TOKEN, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

function managedEntries(count: number, value = "v1"): { name: string; value: string }[] {
  return Array.from({ length: count }, (_, i) => ({
    name: `managed-${String(i).padStart(3, "0")}`,
    value,
  }));
}

test("managed sync upserts changed only, deletes manifest-scoped, spares hosted-native", async () => {
  const store = new FixtureSecretsStore();
  await store.put("fleet.hosted-secrets-token", "hosted-native");
  const deps = await makeDeps(store);
  const first = await dispatch(managedReq({ entries: managedEntries(60) }), deps);
  assert.equal(first.status, 200);
  const firstBody = (await first.json()) as {
    written: string[];
    unchanged: number;
    deleted: string[];
    managed: number;
  };
  assert.equal(firstBody.written.length, 60);
  assert.equal(firstBody.managed, 60);
  assert.deepEqual(firstBody.deleted, []);

  // Second pass: 59 same values, one dropped, one changed.
  const second = managedEntries(59);
  second[0] = { name: "managed-000", value: "v2" };
  const res = await dispatch(managedReq({ entries: second }), deps);
  assert.equal(res.status, 200);
  const body = (await res.json()) as { written: string[]; unchanged: number; deleted: string[] };
  assert.deepEqual(body.written, ["managed-000"]);
  assert.equal(body.unchanged, 58);
  assert.deepEqual(body.deleted, ["managed-059"]);
  assert.equal(await store.get("managed-059"), null);
  assert.equal(await store.get("fleet.hosted-secrets-token"), "hosted-native");
  const names = await store.listNames();
  assert.ok(names.includes("fleet.hosted-secrets-token"));
  assert.ok(!names.some((n) => n.startsWith("__fleet_")), "internal keys stay out of list");
});

test("managed sync repeat pass reads only the manifest, not every entry (#37270)", async () => {
  // Oracle: store get/put counts. The hash manifest proves unchanged
  // entries, so a no-change repeat sync is 1 get (the manifest) and
  // 0 puts — not one KV read per managed name.
  class CountingStore extends FixtureSecretsStore {
    gets = 0;
    puts = 0;
    override async get(name: string): Promise<string | null> {
      this.gets++;
      return super.get(name);
    }
    override async put(name: string, value: string): Promise<void> {
      this.puts++;
      return super.put(name, value);
    }
  }
  const store = new CountingStore();
  const deps = await makeDeps(store);
  assert.equal((await dispatch(managedReq({ entries: managedEntries(60) }), deps)).status, 200);
  store.gets = 0;
  store.puts = 0;
  const res = await dispatch(managedReq({ entries: managedEntries(60) }), deps);
  assert.equal(res.status, 200);
  const body = (await res.json()) as { written: string[]; unchanged: number };
  assert.deepEqual(body.written, []);
  assert.equal(body.unchanged, 60);
  assert.equal(store.gets, 1);
  assert.equal(store.puts, 0);
});

test("managed sync refuses tiny sets, explicit deletes, and mass deletes whole", async () => {
  const store = new FixtureSecretsStore();
  const deps = await makeDeps(store);
  const tiny = await dispatch(managedReq({ entries: managedEntries(3) }), deps);
  assert.equal(tiny.status, 409);
  const explicit = await dispatch(managedReq({ entries: managedEntries(60), delete: ["managed-000"] }), deps);
  assert.equal(explicit.status, 400);
  assert.equal((await dispatch(managedReq({ entries: managedEntries(100) }), deps)).status, 200);
  // Dropping 40 of 100 managed names trips the delete cap; nothing moves.
  const mass = await dispatch(managedReq({ entries: managedEntries(60) }), deps);
  assert.equal(mass.status, 409);
  assert.notEqual(await store.get("managed-099"), null);
});
