import { expect, test } from "bun:test";
import { createHash } from "node:crypto";
import worker, { launchpadSearch } from "../src/worker.js";

const actor = "u-" + "a".repeat(64);
const sha = (text) => createHash("sha256").update(text).digest("hex");
function fixture() {
  const calls = [];
  const replies = { launchpad: { user: actor }, results: [{ text: "matching record" }] };
  const env = {
    CALLER_TOKEN_SHA256: {
      [sha("server")]: { routes: ["launchpad:search"], active: true },
      [sha("pm")]: { routes: ["pm:search"], active: true },
      [sha("mixed")]: { routes: ["pm:search", "launchpad:search"], active: true },
    },
    ATLAS_GATE_TOKEN: "synthetic",
    ATLAS_SEARCH_SVC: {
      async fetch(url, init) {
        calls.push(JSON.parse(init.body));
        return Response.json({ result: { status: "done", envelope: replies, effective_launchpad_user: actor } });
      },
    },
  };
  return { calls, replies, env };
}
const request = (token, body = { launchpad_user: actor }) =>
  new Request("https://pm-search-door.internal/search", {
    method: "POST",
    headers: { authorization: "Bearer " + token },
    body: JSON.stringify({ query: "term", ...body }),
  });

test("the public route cannot select Launchpad and the binding refuses PM or mixed grants", async () => {
  const { env, calls } = fixture();
  for (const grant of ["server", "mixed"]) {
    expect((await worker.fetch(request(grant), env, {})).status).toBe(401);
  }
  expect((await worker.fetch(request("pm"), env, {})).status).toBe(400);
  expect((await launchpadSearch(env, request("server", {}), {})).status).toBe(400);
  for (const grant of ["pm", "mixed", "absent"]) {
    expect((await launchpadSearch(env, request(grant), {})).status).toBe(401);
  }
  expect(calls).toEqual([]);
  const pm = await (await worker.fetch(request("pm", {}), env, {})).json();
  expect(pm.launchpadUser).toBeUndefined();
  expect(calls).toEqual([{ query: "term", k: 8 }]);
});

test("the private route requires the scoped result list and does not forward upstream diagnostics", async () => {
  const { env, calls, replies } = fixture();
  const group = async () => {
    const response = await launchpadSearch(env, request("server"), {});
    expect(response.headers.get("cache-control")).toBe("private, no-store");
    const result = await response.json();
    expect(result.launchpadUser).toBe(actor);
    expect(result.groups.filter((g) => g.source !== "atlas-live").every((g) => g.status === "not_in_scope")).toBe(true);
    return result.groups.find((g) => g.source === "atlas-live");
  };
  expect((await group()).results[0].snippet).toBe("matching record");
  expect(calls).toEqual([{ query: "term", k: 8, launchpad_user: actor }]);
  delete replies.results;
  expect((await group()).status).toBe("error");
  replies.results = [];
  expect((await group()).status).toBe("ok");
  replies.launchpad.user = "other";
  expect((await group()).status).toBe("error");
  env.ATLAS_SEARCH_SVC.fetch = async () => new Response("upstream private detail", { status: 503 });
  const refused = await group();
  expect(refused.note).toBe("Atlas search unavailable");
  expect(refused.results).toEqual([]);
});
