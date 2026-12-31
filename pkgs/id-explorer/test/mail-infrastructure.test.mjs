// No live Cloudflare access. The oracle for co-existence is the repository's
// own known-good agent-inbox inventory, preserved byte for byte.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { account, archiveState, buckets, checkArchive, checkMX, desired, planRules, reconcileRules, zone }
  from "../mail-private/infrastructure.mjs";
import { reconcileCopies } from "../mail-private/mxroute.mjs";
import { reviewedGrants } from "../src/mail/grants.mjs";
import { reserveWake } from "../src/mail/routes.mjs";
import { DatabaseSync } from "node:sqlite";

const baseline = JSON.parse(readFileSync(new URL(
  "../../../pm-stack/agent-inbox/evidence/after-rules.json", import.meta.url), "utf8")).result;
const rules = () => structuredClone(baseline);
function inventory({ partial=false, drift=false } = {}) {
  const state = rules(), writes = [];
  const api = async (path, method = "GET", body) => {
    const base = "/zones/" + zone + "/email/routing/rules";
    if (method === "POST") {
      assert.equal(path,base);
      const result = { id:"created-" + writes.length, ...structuredClone(body) };
      state.push(result);
      writes.push(body);
      if (drift) state[0].enabled = false;
      return {result};
    }
    assert.equal(method,"GET");
    const n = Number(new URL(path,"https://fixture.test").searchParams.get("page"));
    assert.equal(path,base + "?page=" + n + "&per_page=50");
    const result = structuredClone(state.slice((n-1)*5,n*5));
    return { result, result_info:{page:n, count:result.length, total_count:state.length + Number(partial)} };
  };
  return { state, writes, api };
}

test("plan is read-only, two additive literal Worker rules converge and leave every other recipient identical", async () => {
  const {api,state,writes} = inventory();
  assert.equal(await reconcileRules(api),2);
  assert.deepEqual(writes,[]);
  assert.equal(await reconcileRules(api,true),2);
  assert.equal(await reconcileRules(api,true),0);
  assert.deepEqual(state.slice(0,baseline.length),baseline);
  assert.deepEqual(writes.map(r => r.matchers),["dmca-today","dmca-com"].map(name =>
    [{type:"literal",field:"to",value:name+"@agents.security.cab"}]));
  for (const row of writes) assert.deepEqual(row.actions,[{type:"worker",value:["id-mail-intake"]}]);
});

test("conflicting routes or an incomplete snapshot prevent writes, concurrent drift halts the pass", async () => {
  const partial = inventory({partial:true});
  await assert.rejects(reconcileRules(partial.api,true));
  assert.deepEqual(partial.writes,[]);
  const drift = inventory({drift:true});
  await assert.rejects(reconcileRules(drift.api,true));
  assert.equal(drift.writes.length,1);
  for (const key of ["name","priority","enabled","matchers","actions"]) {
    const extra = { id:"new", ...structuredClone(desired[1]) };
    extra[key] = {name:"other", priority:32.5, enabled:false, matchers:[{type:"all"}],
      actions:[{type:"worker",value:["agent-inbox"]}]}[key];
    assert.throws(() => planRules([...rules(),extra]));
  }
  for (let i=0; i<baseline.length; i++) {
    const changed = rules();
    changed[i].enabled = !changed[i].enabled;
    assert.throws(() => planRules(changed));
  }
});

test("MX comparison rejects an extra fallback, changed priority or a missing domain", async () => {
  const answers = {
    "agents.security.cab":[56,14,5].map((priority,i)=>({priority,exchange:"route"+(i+1)+".mx.cloudflare.net."})),
  };
  for (const host of ["developing.today","developing-today.com"]) {
    answers[host] = [{priority:20,exchange:"monday-relay.mxrouting.net"},{priority:10,exchange:"monday.mxrouting.net"}];
  }
  await checkMX(name => answers[name]);
  for (const domain of Object.keys(answers)) {
    for (const mutation of [[],[...answers[domain],{priority:30,exchange:"extra.example"}],
      answers[domain].map(r => ({...r,priority:r.priority+1}))])
      await assert.rejects(checkMX(name => name === domain ? mutation : answers[name]));
  }
});

const archived = {
  lock:{rules:[{enabled:true, prefix:"", condition:{type:"Indefinite"}}]},
  managed:{enabled:false}, custom:{domains:[]}, lifecycle:{rules:[]},
};
test("only private archives with unconditional indefinite locks can receive evidence", async () => {
  checkArchive(archived);
  for (const diff of [{managed:{enabled:true}},{custom:{domains:[{}]}},
    {lifecycle:{rules:[{enabled:true,delete_objects_transition:{}}]}},
    ...[{prefix:"part/"},{enabled:false},{condition:{type:"Age"}}].map(change => ({
      lock:{rules:[{...archived.lock.rules[0], ...change}]}}))])
    assert.throws(() => checkArchive({...archived,...diff}));
  const created = new Set(), calls = [];
  const api = async (path,method="GET",body) => {
    const key = path.split("/").at(-1);
    if (method === "POST") {
      assert.equal(key,"buckets");
      assert.ok(buckets.includes(body.name));
      created.add(body.name);
      calls.push(method);
      return {result:body};
    }
    if (method === "PUT") {
      assert.equal(key,"lock");
      assert.equal(body.rules[0].condition.type,"Indefinite");
      calls.push(method);
      return {result:body};
    }
    if (buckets.includes(key)) return created.has(key) ? {result:{name:key}} : null;
    return {result:archived[key]};
  };
  assert.equal(await archiveState(api),2);
  assert.equal(calls.length,0);
  assert.equal(await archiveState(api,true),2);
  assert.equal(await archiveState(api,true),0);
  assert.deepEqual(calls,["POST","PUT","POST","PUT"]);
});

test("a mailbox wake stays bounded across repeated deliveries, timestamp changes and restarts", () => {
  const db = new DatabaseSync(":memory:");
  try {
    const exec = (query,...args) => {
      const rows = db.prepare(query).all(...args);
      return {toArray:()=>rows};
    };
    const a = {exec};
    assert.equal(reserveWake(a,100000),true);
    for(let now=90000;now<130000;now+=71) assert.equal(reserveWake({exec},now),false);
    assert.equal(reserveWake({exec},130000),true);
  } finally { db.close(); }
});

test("release rejects missing, unknown, or surplus arguments before any network call", () => {
  const script = fileURLToPath(new URL("../mail-private/release.mjs",import.meta.url));
  for (const args of [[],["deploy"],["plan","activate"],["activate","--dry-run"]]) {
    const result = spawnSync(process.execPath,[script,...args],{env:{}, encoding:"utf8"});
    assert.equal(result.status,2);
    assert.match(result.stderr,/usage:/);
  }
});

test("release and catalog reject the same invalid, ambiguous and non-person grant sets", () => {
  const row = {actor:"u-"+"a".repeat(64),issuer:"access",subject:"test",expiresAt:Date.now()+10000};
  const read = rows => reviewedGrants({MAIL_NOTIFICATION_GRANTS:JSON.stringify(rows)});
  assert.deepEqual(read([row]),[row]);
  for (const invalid of [[],[row,row],[row,{...row,actor:"u-"+"b".repeat(64)}],[row,{...row,subject:"other"}],
    [{...row, actor:"u-"+"0".repeat(64)}],[{...row, other:"forged"}],[{...row,subject:"a b"}],
    ...["mtls","LOOPBACK","tailscale-serve"].map(issuer => [{...row,issuer}])]) assert.throws(() => read(invalid));
});

function provider() {
  const keep = domain => ({alias:"other",email:"other@"+domain,destinations:["other@example.test"]});
  const domains = ["developing.today","developing-today.com"];
  const lists = Object.fromEntries(domains.map(d => [d,[keep(d)]]));
  const writes = [];
  const api = async (domain,resource,body) => {
    assert.ok(domains.includes(domain));
    if (resource === "email-accounts/dmca") {
      assert.equal(body,undefined);
      return {username:"dmca",email:"dmca@"+domain,suspended:false};
    }
    assert.equal(resource,"forwarders");
    if (!body) return structuredClone(lists[domain]);
    writes.push({domain,body});
    lists[domain].push({...body,email:body.alias+"@"+domain});
  };
  return {api,lists,writes,keep};
}

test("each explicit MXroute operation adds one DMCA copy, preserves all other destinations and can be repeated",async () => {
  const {api,lists,writes,keep} = provider();
  assert.equal(await reconcileCopies(api),2);
  assert.deepEqual(writes,[]);
  for (const [domain,local,remaining] of [["developing.today","dmca-today",1],["developing-today.com","dmca-com",0]]) {
    for (let n=0;n<2;n++) assert.equal(await reconcileCopies(api,"dmca@"+domain),remaining);
    assert.deepEqual(writes.at(-1),{domain,body:{alias:"dmca",destinations:[local+"@agents.security.cab"]}});
    assert.deepEqual(lists[domain][0],keep(domain));
  }
  assert.equal(writes.length,2);
});

test("no MXroute write if either mailbox is suspended, has a conflicting route, or the requested address is unrelated",async () => {
  for (const problem of ["alias","catchall","suspended","hidden","other"]) {
    const {api,lists,writes} = provider();
    const domain = "developing-today.com";
    const alias = problem === "alias" ? "dmca" : "*";
    if (["alias","catchall"].includes(problem))
      lists[domain].push({alias,email:alias+"@"+domain,destinations:["shared@example.test"]});
    if (problem === "hidden") lists[domain][0].destinations = ["dmca@developing.today"];
    const proxy = async (...args) => {
      const row = await api(...args);
      if (problem === "suspended" && args[0] === domain && row?.username) row.suspended = true;
      return row;
    };
    await assert.rejects(reconcileCopies(proxy,problem === "other" ? "other@developing.today" : "dmca@developing.today"));
    assert.deepEqual(writes,[]);
  }
});

test("read-only mail inventory continues across denied resources and never prints provider details", () => {
  // Oracle: each independent service sees only GET, even after a denial.
  // Make DNS and every provider response local to this fresh CLI process.
  const fixture = `
    import dns from "node:dns/promises";
    import { syncBuiltinESMExports } from "node:module";
    dns.resolveMx = async () => { throw new Error("private-dns-detail"); };
    syncBuiltinESMExports();
    globalThis.fetch = async (url, options) => {
      console.log("fixture request", options.method);
      return new Response("private-provider-detail", {status:403});
    };
  `;
  const revision = "f".repeat(40);
  const release = fileURLToPath(new URL("../mail-private/release.mjs",import.meta.url));
  const result = spawnSync(process.execPath,[
    "--import", "data:text/javascript," + encodeURIComponent(fixture), release, "plan",
  ], {encoding:"utf8", timeout:10000, env:{
    GITHUB_ACTIONS:"true", GITHUB_EVENT_NAME:"workflow_dispatch",
    GITHUB_REPOSITORY:"developing-today/code", GITHUB_REF:"refs/heads/main",
    GITHUB_SHA:revision, REVISION:revision, ID_MAIL_MODE:"off",
    CLOUDFLARE_ACCOUNT_ID:account, CLOUDFLARE_API_TOKEN:"private-fixture-value",
  }});
  assert.equal(result.status,1);
  const lines = result.stdout.split("\n").filter(line => line.startsWith("fixture request"));
  assert.deepEqual(lines,Array(4).fill("fixture request GET"));
  assert.match(result.stderr,/Public MX records verification failed/);
  assert.equal(result.stderr.match(/HTTP 403/g)?.length,4);
  assert.match(result.stdout,/MXroute inventory not checked/);
  assert.doesNotMatch(result.stdout + result.stderr,/private-(dns-detail|provider-detail|fixture-value)/);
});

test("the census fallback is confined to the fixed plan command", () => {
  const workflow = readFileSync(new URL("../../../.github/workflows/id-mail-intake.yml",import.meta.url),"utf8");
  const [plan, remaining] = workflow.split("- name: Provision empty archives");
  const [install, apply] = remaining.split("- name: Apply the reviewed operation");
  assert.match(plan,/if: inputs.operation == 'plan'\s+env:[\s\S]*secrets.ID_MAIL_CLOUDFLARE_TOKEN \|\| secrets.CLOUDFLARE_API_TOKEN[\s\S]*run: node release.mjs plan/);
  assert.match(install,/if: inputs.operation == 'provision-empty'/);
  assert.match(install,/ID_MAIL_FIRST_INSTALL: "true"/);
  assert.match(install,/run: node release.mjs bootstrap\s*$/);
  assert.deepEqual([...install.matchAll(/secrets\.([A-Z_]+)/g)].map(m => m[1]),
    ["CLOUDFLARE_ACCOUNT_ID","CLOUDFLARE_API_TOKEN"]);
  assert.match(apply,/if: inputs.operation != 'plan' && inputs.operation != 'provision-empty'/);
  assert.match(apply,/CLOUDFLARE_API_TOKEN: \$\{\{ secrets.ID_MAIL_CLOUDFLARE_TOKEN \}\}/);
  assert.doesNotMatch(apply,/secrets\.CLOUDFLARE_API_TOKEN/);
});

test("first install refuses a live Worker, a different operation, or private credentials before writes", () => {
  const fixture = `
    globalThis.fetch = async (url, options) => {
      console.log(options.method, new URL(url).pathname.split("/").slice(-2).join("/"));
      return Response.json({success:true, result:{bindings:[]}});
    };
  `;
  const revision = "b".repeat(40);
  const release = fileURLToPath(new URL("../mail-private/release.mjs",import.meta.url));
  for (const [mode,extra,expected] of [
    ["bootstrap", {}, "GET id-mail-intake/settings"],
    ["bootstrap", {MAIL_TODAY:"unexpected"}, ""],
    ["bootstrap", {MXROUTE_API_KEY:"unexpected"}, ""],
    ["suspend-readers", {}, ""],
    ["activate", {ID_MAIL_MODE:"read-only-v1"}, ""],
  ]) {
    const result = spawnSync(process.execPath,[
      "--import", "data:text/javascript," + encodeURIComponent(fixture), release, mode,
    ], {encoding:"utf8", timeout:10000, env:{
      GITHUB_ACTIONS:"true", GITHUB_EVENT_NAME:"workflow_dispatch",
      GITHUB_REPOSITORY:"developing-today/code", GITHUB_REF:"refs/heads/main",
      GITHUB_SHA:revision, REVISION:revision, ID_MAIL_MODE:"off", ID_MAIL_FIRST_INSTALL:"true",
      CLOUDFLARE_ACCOUNT_ID:account, CLOUDFLARE_API_TOKEN:"fixture", ...extra,
    }});
    assert.equal(result.status,1);
    assert.equal(result.stdout.trim(),expected);
    assert.match(result.stderr,/Private mail release stopped/);
  }
});

test("only inactive provisioning can cross a complete, unrelated main advance", () => {
  const base = "a".repeat(40), tip = "b".repeat(40);
  const doc = {status:"modified",filename:"pkgs/id/book/operations/troubleshooting.md"};
  const comparison = {status:"ahead",base_commit:{sha:base},merge_base_commit:{sha:base},
    ahead_by:1,total_commits:1,commits:[{sha:tip}],files:[doc,
      {status:"added",filename:"doc/living/spec-gen/track/example.md"},
      {status:"modified",filename:"pkgs/id-explorer/src/vendored-cartridges.json"}]};
  const script = fileURLToPath(new URL("../mail-private/install-revision.mjs",import.meta.url));
  const permit = (change, operation = "provision-empty", revision = base) => {
    const result = spawnSync(process.execPath,[script,tip],{
      encoding:"utf8",timeout:10000,input:JSON.stringify({...comparison,...change}),
      env:{OPERATION:operation,GITHUB_SHA:base,REVISION:revision},
    });
    assert.ok([0,1].includes(result.status));
    return result.status === 0;
  };
  assert.equal(permit({},"provision-empty",tip),false);
  assert.equal(permit({}),true);
  for (const op of ["activate","forward-com","forward-today","suspend-readers","pause","bootstrap","plan"])
    assert.equal(permit({},op),false);
  for (const change of [{status:"diverged"},{merge_base_commit:{sha:tip}},{base_commit:{sha:tip}},
    {total_commits:2},{ahead_by:2},{commits:[{sha:base}]},{files:[]},{files:Array(300).fill(doc)},
    {files:[{...doc,status:"renamed"}]},{files:[{...doc,previous_filename:"pkgs/id-explorer/package.json"}]}])
    assert.equal(permit(change),false);
  for (const filename of [".github/workflows/id-mail-intake.yml","pkgs/id-explorer/package.json",
    "pkgs/id-explorer/mail-private/release.mjs","pm-stack/console/edge/index.ts","doc/private.md",
    "pkgs/id/apps/../private.md","pkgs/id/book/run.sh","pkgs/id-explorer/src/mail/worker.mjs"])
    assert.equal(permit({files:[doc,{...doc,filename}]}),false);
});
