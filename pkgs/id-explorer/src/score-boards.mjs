// Private, server-side competitions. Profiles and input setups are chosen
// by the operator, never from an upload. Only stored evidence enters here.
import { canonicalRunJson, hashSettingsSync, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { MAX_ANSWER, validGraphRequest } from "../player/graph-read.mjs";

const registries = new WeakMap(), pending = new WeakMap();
const format = "id.score.board/v1";
const text = canonicalRunJson;
const copy = value => JSON.parse(text(value));
const hash = value => sha256HexSync(text(value));
const hex = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const token = value => typeof value === "string" && /^[a-z0-9._-]{1,64}\/v[1-9]\d{0,5}$/.test(value);
const content = ref => typeof ref === "string" && validGraphRequest({ ref });
const byRole = (a, b) => a.role < b.role ? -1 : a.role > b.role ? 1 : 0;
const project = graph => graph.map(({ role, ref }) => ({ role, ref })).sort(byRole);
const reject = status => ({ statusCode: 200,
  result: { ok: true, verified: false, replayed: false, score: null, status, trust: "self_reported" } });

function check(ok) {
  if (!ok) throw Error("Invalid score board policy or evidence");
}

function releaseKey({ appId, appVersion, buildSha256, revision, validatorSha256, abi }) {
  return text([appId, appVersion, buildSha256, revision, validatorSha256, abi]);
}

function profileFor(row) {
  const { release, rules, defaults, input, compatibility, graph, protection } = row;
  check(typeof release.appId === "string" && /^[a-z0-9_-]{1,64}$/.test(release.appId) &&
    typeof release.revision === "string" && /^[0-9a-f]{40}$/.test(release.revision) &&
    typeof row.mode === "string" && row.mode.length > 0 &&
    release.appVersion === String(defaults.appVersion) && release.abi === "id.roc-web-wasm/v1" &&
    hex(release.validatorSha256) && hex(release.buildSha256) && token(rules) && token(input) &&
    typeof row.publishedDefault === "boolean" && typeof row.primary === "boolean" &&
    (!row.primary || row.publishedDefault) &&
    (!compatibility || row.publishedDefault && compatibility.adapter === "equal-points/v1" &&
      token(compatibility.id)) && Array.isArray(graph) && graph.length <= 16);
  const roles = new Set(), queries = new Set();
  for (const { role, args, ref } of graph) {
    check(typeof role === "string" && /^[a-z0-9._-]{1,64}$/.test(role) && validGraphRequest(args) &&
      content(ref) && !roles.has(role) && !queries.has(text(args)));
    roles.add(role);
    queries.add(text(args));
  }
  graph.sort(byRole);
  const { designated, featured, publisherRequested, approved } = protection;
  check([designated, featured, publisherRequested, approved].every(x => typeof x === "boolean"));
  const { primary, ...policy } = row;
  return { ...row, policySha256: hash(policy) };
}

// Equal points is an explicit identity adapter. Only a published default
// can drop the exact release and its version setting from the board key.
// Input events, run ID, seed and binding IDs remain in signed evidence.
function identity(profile, settings, input, dependencies, gameMode, scoringPolicy) {
  const altered = !profile.publishedDefault || input !== profile.input ||
    text(settings) !== text(profile.defaults) || text(dependencies) !== text(project(profile.graph));
  const shared = !altered && profile.compatibility;
  const { appVersion, ...options } = settings;
  const key = {
    appId: profile.release.appId, rules: profile.rules, gameMode, scoringPolicy, input,
    ...(shared ? { compatibility: profile.compatibility } : { release: profile.release }),
    settingsId: hashSettingsSync(shared ? options : settings), dependencies, altered,
  };
  return { id: hash(key), key };
}

function primaryBoard(profile) {
  return identity(profile, profile.defaults, profile.input, project(profile.graph),
    profile.mode, profile.scoringPolicy ?? null).id;
}

function stronger(registry, profile, id) {
  return registry.designated.has(profile.release.appId) || registry.featured.has(id);
}

function allowed(registry, profile, facts) {
  return registry.current(copy({ release: profile.release, policySha256: profile.policySha256, ...facts })) === true;
}

function graphValue({ args, ref: expected }, held) {
  const { file, binding, version, via, encoding } = held;
  check(held.bytes instanceof Uint8Array && held.bytes.length <= MAX_ANSWER);
  const bytes = new Uint8Array(held.bytes);
  const ref = digest(bytes);
  const object = file ? descriptor(file) : ref;
  check(!file || file.kind === "file" && file.hash === ref && file.size === bytes.length);
  if (args.ref) check(args.ref === object && expected === ref);
  else check(content(binding) && (version === null || typeof version === "string" && validGraphRequest({ name: args.name, version })) &&
    (args.version === undefined || args.version === version) &&
    [args.version === undefined ? "newest" : "version", "kept"].includes(via));
  check(encoding === "utf8" || encoding === "base64");
  const data = encoding === "utf8" ? new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes) :
    btoa(String.fromCharCode(...bytes));
  return {
    answer: { ref, size: bytes.length, encoding, data, ...(args.name ? { name: args.name, version, via } : {}) },
    evidence: { object, ref, ...(args.name ? { binding, version, via } : {}) },
  };
}

// The server resolves an immutable recorded association, never a current
// name. An upload cannot choose the role, source, binding or returned bytes.
async function dependencies(registry, profile, header, frames, owner, input) {
  const outstanding = new Map(), seen = new Set(), effects = [];
  const scope = { owner, input, runId: header.runId };
  check(allowed(registry, profile, scope));
  for (const frame of frames) {
    const mark = frame.payload.effect;
    if (!mark) continue;
    if (mark.op === "issue") {
      const { request } = mark;
      const slot = profile.graph.find(row => text(row.args) === text(request.args));
      check(slot && !seen.has(slot.role) && request.cap === "graph.get" &&
        Object.keys(request).length === 3);
      seen.add(slot.role);
      outstanding.set(mark.id, { slot, issue: frame.seq });
      continue;
    }
    const { slot, issue } = outstanding.get(mark.id);
    outstanding.delete(mark.id);
    check(mark.op === "resolve");
    const target = { ...scope, role: slot.role, args: slot.args, issue, completion: frame.seq };
    check(allowed(registry, profile, target));
    const held = await registry.read(copy({ release: profile.release, ...target }));
    const { answer, evidence } = graphValue(slot, held);
    check(text(frame.payload.event.value) === text(answer));
    const effect = { role: slot.role, issue, completion: frame.seq, ...evidence };
    check(allowed(registry, profile, { ...target, effect }));
    effects.push(effect);
  }
  check(!outstanding.size && seen.size === profile.graph.length);
  return effects;
}

function eligible(registry, profile, claims, env) {
  if (claims.validatorRelease && env.allowHistoricalScore?.(copy(claims.validatorRelease)) !== true) return false;
  const { input, effects } = claims.board;
  const scope = { input, owner: claims.playerId, runId: claims.runId, result: claims.evidenceSha256,
    boardId: claims.board.id, attestation: claims.board.attestation ?? null };
  return allowed(registry, profile, scope) && effects.every(effect => allowed(registry, profile, {
    ...scope, role: effect.role, args: profile.graph.find(slot => slot.role === effect.role).args, effect,
  }));
}

// At the catalog boundary a previously installed release can become
// historical. Require a unique, still-registered validator matching the
// signed identity before consulting the archive. A mode change never
// lets a score bypass its original historical authorization.
function selectedHistory(env, claims) {
  const { appId, buildSha256, board: { appVersion }, validatorRelease } = claims;
  if (!env.PRIVATE_SCORE_HOST) return validatorRelease;
  const installed = env.RUN_VALIDATORS?.[appId], index = env.RUN_VALIDATOR_HISTORY;
  check(installed?.module instanceof WebAssembly.Module &&
    (index === undefined || Array.isArray(index) && Object.isFrozen(index) && index.length <= 32));
  const matches = (index ?? []).filter(({ evidence: e }) =>
    e.appId === appId && e.buildSha256 === buildSha256 && e.appVersion === appVersion);
  const key = releaseKey({ ...claims, appVersion });
  if (installed.buildSha256 === buildSha256 &&
      (installed.appVersion === undefined || installed.appVersion === appVersion)) {
    check(!matches.length && !validatorRelease && releaseKey({ ...installed, appId, appVersion }) === key);
    return null;
  }
  check(matches.length === 1);
  const [entry] = matches, { evidence, module } = entry;
  check(Object.isFrozen(entry) && Object.isFrozen(evidence) && module instanceof WebAssembly.Module &&
    WebAssembly.Module.imports(module).length === 0 && evidence.schema === "id.score.history/v1" &&
    releaseKey(evidence) === key && (!validatorRelease || text(evidence) === text(validatorRelease)));
  return evidence;
}

// A signed historical result still needs the approved immutable descriptor.
// Deduplicate lookups within one read only, never across retractions.
async function historyAvailable(env, evidence, cache) {
  if (!evidence) return true;
  try {
    if (!hex(evidence.releaseSha256) || !/^[a-f0-9]{40}$/.test(evidence.revision) ||
        env.allowHistoricalScore?.(copy(evidence)) !== true) return false;
    if (!cache.has(evidence.revision)) {
      if (cache.size >= 32) return false;
      cache.set(evidence.revision, null);
      const item = await env.PACKAGES.get("validators-v1-release-" + evidence.revision + ".json");
      if (!Number.isSafeInteger(item?.size) || item.size <= 0 || item.size > 1 << 20) return false;
      const bytes = await item.arrayBuffer();
      if (bytes.byteLength !== item.size) return false;
      cache.set(evidence.revision, sha256HexSync(bytes));
    }
    return cache.get(evidence.revision) === evidence.releaseSha256;
  } catch { return false; }
}

export async function prepareCompetition(board, input, header, frames, release, owner, env) {
  try {
    const registry = registries.get(board);
    const profile = registry.profiles.get(releaseKey({ ...release, appId: header.appId, appVersion: header.appVersion }));
    check(profile && (release.appVersion === undefined || release.appVersion === header.appVersion) &&
      typeof owner === "string" && owner.length > 0 && owner.length <= 128 &&
      token(input) && header.consent.privateArchive === true &&
      header.consent.publicGraph === true && header.consent.replicate !== true);
    const evidence = text({ header, frames });
    check(new TextEncoder().encode(evidence).length <= 2 << 20);
    const effects = await dependencies(registry, profile, header, frames, owner, input);
    if (release.schema === "id.score.history/v1") {
      const { module, ...archived } = release;
      check(await historyAvailable(env, archived, new Map()) && env.allowHistoricalScore?.(archived) === true);
    }
    const scope = { input, owner, runId: header.runId };
    check(allowed(registry, profile, scope) && effects.every(effect => allowed(registry, profile, {
      ...scope, role: effect.role, args: profile.graph.find(slot => slot.role === effect.role).args, effect,
    })));
    check(text({ header, frames }) === evidence);
    const ticket = Object.freeze({});
    pending.set(ticket, { registry, profile, effects, input, owner, evidenceSha256: sha256HexSync(evidence) });
    return ticket;
  } catch {
    return null;
  }
}

// The operator pins the release and storage policy in the profile. A
// stored receipt cannot opt itself into or out of this requirement.
async function custody(registry, profile, claims, issue = false) {
  if (profile.custody === undefined) {
    check(claims.board.closure === undefined);
    return null;
  }
  const { closure, ...board } = claims.board;
  check(issue ? closure === undefined : content(closure));
  const proof = await registry.custody(copy({
    pin: profile.custody, release: profile.release, claims: { ...claims, board },
    ...(issue ? {} : { closure }),
  }));
  check(content(proof.id) && (issue || closure === proof.id) && proof.current() === true);
  return proof;
}

// Keep competition receipts disjoint from legacy scores. No replication
// or public row is written here, even on success.
export async function finishCompetition(plan, details, env) {
  try {
    const { registry, profile, effects, input, owner, evidenceSha256 } = pending.get(plan);
    pending.delete(plan);
    check(details.playerId === owner && details.evidenceSha256 === evidenceSha256 &&
      releaseKey({ ...details, appVersion: profile.release.appVersion }) === releaseKey(profile.release));
    check(profile.mode === details.gameMode && (profile.scoringPolicy ?? null) === (details.scoringPolicy ?? null));
    const { id, key } = identity(profile, details.settings, input, project(effects),
      details.gameMode, details.scoringPolicy ?? null);
    const board = { id, key, input, policySha256: profile.policySha256, effects, appVersion: profile.release.appVersion };
    const claims = { ...copy(details), format, board };
    check(eligible(registry, profile, claims, env));
    if (stronger(registry, profile, id)) {
      check(details.mode === "live" && hex(details.observation?.chain));
      board.attestation = await registry.strengthen(copy(claims));
      check(hex(board.attestation) && eligible(registry, profile, claims, env));
    }
    if (profile.custody !== undefined) {
      const proof = await custody(registry, profile, claims, true);
      check(eligible(registry, profile, claims, env));
      board.closure = proof.id;
    }
    const signed = { ...claims, resultId: hash(claims) };
    const signature = await env.signRunReceipt(text(signed));
    // A withdrawal or lost object during the signature must suppress the response.
    if (profile.custody !== undefined) await custody(registry, profile, claims);
    check(signature?.algorithm === "Ed25519" && hex(signature.keyId) &&
      /^[0-9a-f]{128}$/.test(signature.signature) && eligible(registry, profile, claims, env));
    return { statusCode: 200, result: { ok: true, verified: true, replayed: true, status: "verified",
      trust: details.mode === "live" ? "audited" : "verified", score: details.score, metric: "points",
      receipt: { ...signed, signature } } };
  } catch {
    return reject("ineligible_practice");
  }
}

async function candidate(registry, env, receipt, appId, id) {
  try {
    const { signature, ...signed } = copy(receipt);
    const { resultId, ...claims } = signed;
    const { board, settings, settingsHash, score } = claims;
    check(claims.format === format && claims.issuer === env.RUN_ISSUER && claims.appId === appId &&
      token(board.input) && ["live", "replay"].includes(claims.mode) &&
      typeof claims.recordedOffline === "boolean" && (!claims.recordedOffline || claims.mode === "replay") &&
      signature.algorithm === "Ed25519" && hex(signature.keyId) && /^[0-9a-f]{128}$/.test(signature.signature) &&
      claims.metric === "points" && Number.isSafeInteger(score) && score >= 0 && board.id === id &&
      hashSettingsSync(settings) === settingsHash && resultId === hash(claims) &&
      await env.verifyRunReceipt(text(signed), signature) === true);
    const profile = registry.profiles.get(releaseKey({ ...claims, appVersion: board.appVersion }));
    check(profile && profile.policySha256 === board.policySha256 &&
      (!stronger(registry, profile, id) || claims.mode === "live" && hex(board.attestation)) &&
      claims.gameMode === profile.mode && (claims.scoringPolicy ?? null) === (profile.scoringPolicy ?? null) &&
      board.effects.length === profile.graph.length && text({ id, key: board.key }) === text(identity(
        profile, settings, board.input, project(board.effects), claims.gameMode, claims.scoringPolicy ?? null)));
    return { claims, profile, resultId };
  } catch {
    return null;
  }
}

export function scoreBoards({ profiles, current, read, strengthen, custody: verifyCustody }) {
  check(Array.isArray(profiles) && profiles.length > 0 && profiles.length <= 64 && typeof current === "function");
  const registry = { profiles: new Map(), current, read, strengthen, custody: verifyCustody, designated: new Set(), featured: new Set() };
  const defaults = new Map();
  for (const row of profiles) {
    const profile = profileFor(copy(row)), key = releaseKey(profile.release);
    if (profile.custody !== undefined) {
      const pin = profile.custody;
      check(typeof verifyCustody === "function" && pin && typeof pin.app === "string" && pin.app.length > 0 &&
        [pin.manifest, pin.binding, pin.scope, pin.policy].every(content));
    }
    check(!registry.profiles.has(key));
    registry.profiles.set(key, profile);
    const { designated, featured, publisherRequested, approved } = profile.protection;
    if (designated || publisherRequested && approved) registry.designated.add(profile.release.appId);
    if (featured) registry.featured.add(primaryBoard(profile));
    if (profile.primary) {
      check(!defaults.has(profile.release.appId));
      defaults.set(profile.release.appId, primaryBoard(profile));
    }
  }
  const board = Object.freeze({
    acceptsArchive(release, input, owner, runId) {
      const profile = registry.profiles.get(releaseKey(release));
      return Boolean(profile?.graph.length && release.schema === "id.score.history/v1" && token(input) &&
        allowed(registry, profile, { input, owner, runId }));
    },
    async standings(env, receipts, appId, id = defaults.get(appId), target) {
      check(hex(id) && Array.isArray(receipts) && receipts.length <= 512);
      const accepted = [], history = new Map();
      for (const receipt of receipts) {
        const row = await candidate(registry, env, receipt, appId, id);
        if (!row) continue;
        try {
          const archived = selectedHistory(env, row.claims);
          if (eligible(registry, row.profile, row.claims, env) && await historyAvailable(env, archived, history)) {
            const proof = await custody(registry, row.profile, row.claims);
            accepted.push({ ...row, archived, proof });
          }
        } catch { /* Missing authority or validator. */ }
      }
      // Recheck eligibility after the last asynchronous signature check.
      // A withdrawn score must not survive in a cached rank or as a loser
      // that suppresses a lower, still eligible score from the same player.
      const best = new Map();
      let included = false;
      for (const { claims, profile, resultId, archived, proof } of accepted) {
        try {
          if ((proof && proof.current() !== true) || selectedHistory(env, claims) !== archived ||
              archived && env.allowHistoricalScore?.(copy(archived)) !== true ||
              !eligible(registry, profile, claims, env)) continue;
        } catch { continue; }
        if (resultId === target) included = true;
        const { playerId, score } = claims;
        const prior = best.get(playerId);
        if (!prior || score > prior.score || score === prior.score && resultId < prior.resultId)
          best.set(playerId, { playerId, score, resultId });
      }
      const rows = [...best.values()].sort((a, b) => b.score - a.score ||
        (a.resultId < b.resultId ? -1 : 1));
      rows.forEach((row, i) => { row.rank = i && rows[i - 1].score === row.score ? rows[i - 1].rank : i + 1; });
      return { id, rows, ...(target ? { eligible: included } : {}) };
    },
  });
  registries.set(board, { ...registry, defaults });
  return board;
}

// Return a snapshot, never the registry or a mutable policy reference.
export function primaryBoards(board) {
  const registry = registries.get(board);
  check(registry && [...registry.profiles.values()].every(row => registry.defaults.has(row.release.appId)));
  return new Map(registry.defaults);
}
