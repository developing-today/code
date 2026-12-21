// KV binding preflight tests (#19872). Oracle: the assessment fails
// (ready=false) whenever the required primary binding is absent or
// malformed, validates the group URL/token maps entry by entry, is
// deterministic, and never leaks a configured value into its output
// (the health document's posture, pkgs/fleet/hosted-worker/src/health.ts:
// booleans and counts, never a URL or a token).

import assert from "node:assert/strict";
import { test } from "node:test";
import { assessKvBindings } from "../src/kv-preflight.ts";

const PRIMARY_URL = "libsql://primary.example.invalid";
const PRIMARY_TOKEN = "PRIMARY-TOKEN-VALUE-0123456789";

test("absent primary fails with the door's own refusal code", () => {
  const a = assessKvBindings({});
  assert.equal(a.ready, false);
  assert.equal(a.primary.configured, false);
  assert.equal(a.primary.auth_token_present, false);
  assert.deepEqual(a.problems, ["kv_primary_not_configured"]);
  assert.equal(a.groups.configured, 0);
});

test("blank primary is unconfigured, not a URL", () => {
  const a = assessKvBindings({ KV_LIBSQL_URL: "   " });
  assert.equal(a.ready, false);
  assert.deepEqual(a.problems, ["kv_primary_not_configured"]);
});

test("primary alone is ready; the auth token is presence-only", () => {
  const a = assessKvBindings({ KV_LIBSQL_URL: PRIMARY_URL, KV_LIBSQL_AUTH_TOKEN: PRIMARY_TOKEN });
  assert.equal(a.ready, true);
  assert.deepEqual(a.problems, []);
  assert.equal(a.primary.configured, true);
  assert.equal(a.primary.auth_token_present, true);
});

test("an https primary without a token is ready and says so", () => {
  const a = assessKvBindings({ KV_LIBSQL_URL: "https://primary.example.invalid" });
  assert.equal(a.ready, true);
  assert.equal(a.primary.auth_token_present, false);
});

test("a non-libsql primary scheme is a named problem", () => {
  const a = assessKvBindings({ KV_LIBSQL_URL: "http://primary.example.invalid" });
  assert.equal(a.ready, false);
  assert.deepEqual(a.problems, ["kv_primary_url_scheme_invalid"]);
});

test("valid group maps: one row per database, tokens counted not shown", () => {
  const a = assessKvBindings({
    KV_LIBSQL_URL: PRIMARY_URL,
    KV_GROUP_LIBSQL_URLS: JSON.stringify({
      "zeta-db": "libsql://zeta.example.invalid",
      "alpha-db": "https://alpha.example.invalid",
    }),
    KV_GROUP_LIBSQL_AUTH_TOKENS: JSON.stringify({ "alpha-db": "ALPHA-TOKEN-VALUE" }),
  });
  assert.equal(a.ready, true);
  assert.equal(a.groups.configured, 2);
  assert.deepEqual(a.groups.names, ["alpha-db", "zeta-db"]);
  assert.equal(a.groups.with_auth_token, 1);
});

test("malformed group JSON is a problem, not a silent empty map", () => {
  const a = assessKvBindings({ KV_LIBSQL_URL: PRIMARY_URL, KV_GROUP_LIBSQL_URLS: "{not json" });
  assert.equal(a.ready, false);
  assert.ok(a.problems.includes("kv_group_urls_malformed"));
});

test("a token for an unwired database is a problem naming the database", () => {
  const a = assessKvBindings({
    KV_LIBSQL_URL: PRIMARY_URL,
    KV_GROUP_LIBSQL_URLS: JSON.stringify({ "alpha-db": "libsql://alpha.example.invalid" }),
    KV_GROUP_LIBSQL_AUTH_TOKENS: JSON.stringify({ "ghost-db": "GHOST-TOKEN-VALUE" }),
  });
  assert.equal(a.ready, false);
  assert.deepEqual(a.problems, ["kv_group_token_without_url:ghost-db"]);
});

test("invalid group names and URLs are refused per entry", () => {
  const a = assessKvBindings({
    KV_LIBSQL_URL: PRIMARY_URL,
    KV_GROUP_LIBSQL_URLS: JSON.stringify({
      "9bad": "libsql://x.example.invalid",
      "good-db": "ftp://x.example.invalid",
    }),
  });
  assert.equal(a.ready, false);
  assert.ok(a.problems.includes("kv_group_name_invalid:9bad"));
  assert.ok(a.problems.includes("kv_group_url_invalid:good-db"));
  assert.equal(a.groups.configured, 0);
});

test("the assessment never contains a configured value", () => {
  const a = assessKvBindings({
    KV_LIBSQL_URL: PRIMARY_URL,
    KV_LIBSQL_AUTH_TOKEN: PRIMARY_TOKEN,
    KV_GROUP_LIBSQL_URLS: JSON.stringify({ "alpha-db": "libsql://alpha.example.invalid" }),
    KV_GROUP_LIBSQL_AUTH_TOKENS: JSON.stringify({ "alpha-db": "ALPHA-TOKEN-VALUE" }),
  });
  const printed = JSON.stringify(a);
  assert.ok(!printed.includes(PRIMARY_TOKEN));
  assert.ok(!printed.includes("ALPHA-TOKEN-VALUE"));
  assert.ok(!printed.includes("primary.example.invalid"));
  assert.ok(!printed.includes("alpha.example.invalid"));
});
