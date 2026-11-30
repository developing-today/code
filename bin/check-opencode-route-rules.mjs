#!/usr/bin/env node

// Static route audit for the fleet's four operating tiers. It deliberately
// checks the tracked config only: built-in and runtime-overlay catalogs are
// unknown here, not evidence that a route is broken. Runtime-disabled leaves
// remain legal dormant seats, but are excluded from effective membership and
// can never prove live tier coverage.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseJsonc } from './provider-catalog-sync.mjs';
import { isMeteredModel } from './check-opencode-metered-providers.mjs';

export const DEFAULT_CONFIG = '.opencode/opencode.jsonc';
export const REQUIRED_TIERS = ['scout', 'workhorse', 'specialist', 'summit'];

// Purpose designations (code#13675, 2026-11-23): closed vocabularies
// for the top-level model_designations registry and for pool-level
// "purpose" fields on model_routes entries (absent purpose = chat).
// "voice" (a realtime bidirectional-audio session endpoint) joined the
// purposes vocabulary with code#17199 scope 2 (design:
// doc/2026-11-30-1253_design_kind-modality-marking); a voice-designated
// model must also carry the audio-bidir capability (enforced below).
export const DESIGNATION_PURPOSES = [
  'chat', 'decision', 'embed', 'rerank', 'recommend', 'transcribe', 'speak', 'guard', 'voice',
];
export const DESIGNATION_CAPABILITIES = ['visual', 'pdf', 'audio-in', 'audio-bidir', 'tts', 'stt'];

// Class-level fallback layout (Drew's route-pool suggestions on #14432,
// applied 2026-11-26; full table in .opencode/route-fallbacks.md).
// A class route's regular chain runs first and completely; its fallback
// targets are a second pass, walked transitively under a per-call visited
// set and terminating at specialist. The graph is intentionally acyclic:
// workhorse no longer falls into scout, scout falls through background to
// workhorse, and speed ends at the cheap last-resort pair before specialist.
// Keep this table and config in lockstep - check (a) below fails on drift.
export const CLASS_FALLBACKS = {
  small: ['speed'],
  speed: ['workhorse-last-resort', 'specialist'],
  workhorse: ['specialist'],
  summit: ['specialist'],
  specialist: [],
  scout: ['background'],
  background: ['workhorse'],
};
const CLASS_FALLBACK_PAIRS = new Set(
  Object.entries(CLASS_FALLBACKS).flatMap(([from, targets]) => targets.map((to) => `${from}->${to}`)),
);

function routeTargetIds(route, modelRoutes) {
  if (!isObject(route) || !Array.isArray(route.targets)) return [];
  const ids = [];
  for (const target of route.targets) {
    const reference = typeof target === 'string' ? target : isObject(target) ? target.model : null;
    if (typeof reference !== 'string') continue;
    const parsed = splitModelReference(reference);
    if (parsed && parsed.provider === 'opencode-route' && isObject(modelRoutes?.[parsed.model])) {
      ids.push(parsed.model);
    }
  }
  return ids;
}

function cycleKey(cyclePath) {
  return [...new Set(cyclePath)].sort().join(',');
}

// Validates the class fallback layout (checks a-c) and the static
// composition graph (check d) for a parsed model_routes map.
// fallbacks defaults to CLASS_FALLBACKS; tests pass doctored tables to
// prove the reachability/walk checks fire. reportedCycleKeys holds
// canonical keys of cycles the tier resolver already reported, so a
// composition cycle is never double-reported.
export function inspectFallbackLayout(modelRoutes, fallbacks = CLASS_FALLBACKS, reportedCycleKeys = new Set()) {
  const issues = [];
  if (!isObject(modelRoutes)) return issues;
  const fallbackPairs = new Set(
    Object.entries(fallbacks).flatMap(([from, targets]) => targets.map((to) => `${from}->${to}`)),
  );

  // (a) Config drift: when every class route exists, each class route's
  // route-typed targets must END with its declared fallback chain, in
  // order. Partial configs (unit fixtures) skip the layout checks.
  const classes = Object.keys(fallbacks);
  if (classes.every((name) => isObject(modelRoutes[name]))) {
    for (const name of classes) {
      const declared = fallbacks[name];
      const ids = routeTargetIds(modelRoutes[name], modelRoutes);
      const tail = ids.slice(ids.length - declared.length);
      if (JSON.stringify(tail) !== JSON.stringify(declared)) {
        issues.push(
          `fallback: route "${name}" must end with its class fallback chain [${declared.join(', ')}] as its final route targets (found route targets [${ids.join(', ')}])`,
        );
      }
    }

    // (b) Reachability: every class can reach specialist, the sink,
    // through the fallback graph.
    for (const name of classes) {
      const seen = new Set([name]);
      const queue = [name];
      while (queue.length > 0) {
        const current = queue.shift();
        for (const next of fallbacks[current] ?? []) {
          if (!seen.has(next)) {
            seen.add(next);
            queue.push(next);
          }
        }
      }
      if (!seen.has('specialist')) {
        issues.push(`fallback: class "${name}" cannot reach specialist through the fallback graph`);
      }
    }

    // (c) Escalation walk: simulate the router's depth-first walk of
    // the fallback chains under the per-call visited set. Entering a
    // class runs its regular chain, then its fallback edges in order;
    // a class already visited in this call is never re-entered, and
    // when a fallback subtree yields nothing the walk resumes the
    // caller's remaining edges (exactly how the appended targets sit
    // in each class route's target list). The walk must reach
    // specialist from every class.
    const walkReachesSpecialist = (start) => {
      const visited = new Set();
      const dfs = (current) => {
        if (current === 'specialist') return true;
        visited.add(current);
        for (const next of fallbacks[current] ?? []) {
          if (visited.has(next)) continue;
          if (dfs(next)) return true;
        }
        return false;
      };
      return dfs(start);
    };
    for (const name of classes) {
      if (!walkReachesSpecialist(name)) {
        issues.push(
          `fallback: escalation walk from "${name}" never reaches specialist under the per-call visited set`,
        );
      }
    }
  }

  // (d) Composition cycles: walk every route->route edge EXCEPT the
  // declared class fallback pairs. A cycle here is a real defect class
  // (nested composition must be a DAG); fallback pairs are governed by
  // the per-call visited set instead.
  const state = new Map(); // route -> 'open' | 'done'
  const stack = [];
  const visit = (routeId) => {
    state.set(routeId, 'open');
    stack.push(routeId);
    for (const next of routeTargetIds(modelRoutes[routeId], modelRoutes)) {
      if (fallbackPairs.has(`${routeId}->${next}`)) continue;
      if (state.get(next) === 'open') {
        const cycle = [...stack.slice(stack.indexOf(next)), next];
        if (!reportedCycleKeys.has(cycleKey(cycle))) {
          issues.push(`route composition cycle: ${cycle.join(' -> ')}`);
          reportedCycleKeys.add(cycleKey(cycle));
        }
        continue;
      }
      if (!state.has(next)) visit(next);
    }
    stack.pop();
    state.set(routeId, 'done');
  };
  for (const routeId of Object.keys(modelRoutes).sort()) {
    if (!state.has(routeId)) visit(routeId);
  }

  return issues;
}
// Time-of-day window classes (#9378 stage 2): the closed vocabulary
// for a model-route window's optional `class` (absent means peak).
export const WINDOW_CLASSES = ['peak', 'off-peak', 'preburn'];

// Keep aligned with bin/opencode-route-proxy.mjs BUILTIN_PROVIDERS. These
// concrete provider ids take precedence over a same-named provider route.
const BUILTIN_PROVIDER_IDS = new Set(['opencode-go', 'openai', 'deepseek', 'groq', 'openrouter', 'meta']);

function isObject(value) {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function activeMap(config, key) {
  const experimental = config.experimental;
  const preferred = experimental?.[key];
  if (isObject(preferred) || Array.isArray(preferred)) return preferred;
  return config[key];
}

function normalizeWindowGate(window) {
  if (typeof window === 'string' && window) return { name: window, invert: false };
  if (isObject(window) && typeof window.name === 'string' && window.name) {
    return { name: window.name, invert: window.invert === true };
  }
  return null;
}

function windowIsPermanentlyClosed(window) {
  if (!isObject(window)) return true;
  const parseTime = (value) => {
    const match = /^([0-9]{1,2}):([0-9]{2})$/.exec(typeof value === 'string' ? value.trim() : '');
    if (!match) return null;
    const hour = Number(match[1]);
    const minute = Number(match[2]);
    if (hour > 23 || minute > 59) return null;
    return hour * 60 + minute;
  };
  const start = parseTime(window.start);
  const end = parseTime(window.end);
  if (start === null || end === null || start === end) return true;

  try {
    new Intl.DateTimeFormat('en-US', { timeZone: window.timezone || 'UTC' }).format(new Date(0));
  } catch {
    return true;
  }

  if (Array.isArray(window.daysOfWeek) && window.daysOfWeek.length > 0) {
    const weekdays = new Set(['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat']);
    const days = window.daysOfWeek.map((day) => String(day).slice(0, 3).toLowerCase());
    if (!days.some((day) => weekdays.has(day))) return true;
  }
  return false;
}

function splitModelReference(reference) {
  if (typeof reference !== 'string') return null;
  const slash = reference.indexOf('/');
  if (slash < 1 || slash === reference.length - 1) return null;
  const provider = reference.slice(0, slash);
  const suffix = reference.slice(slash + 1);
  const hash = suffix.lastIndexOf('#');
  const model = hash < 0 ? suffix : suffix.slice(0, hash);
  const effort = hash < 0 ? null : suffix.slice(hash + 1);
  if (!model || (hash >= 0 && !effort)) return null;
  return { provider, model, effort };
}

function catalogInfo(config, provider, model) {
  const seen = new Set();
  let id = provider;
  while (typeof id === 'string' && id && !seen.has(id)) {
    seen.add(id);
    const block = config.provider?.[id];
    if (!isObject(block)) return { catalog: 'unknown', exists: null, model: null };
    // Match the route proxy's providerDef: an explicit model map wins; when
    // absent, follow instanceOf to the tracked base provider.
    if (isObject(block.models)) {
      if (!Object.hasOwn(block.models, model)) {
        return { catalog: 'tracked', exists: false, model: null };
      }
      return { catalog: 'tracked', exists: true, model: block.models[model] };
    }
    id = block.instanceOf;
  }
  return { catalog: 'unknown', exists: null, model: null };
}

function formatCandidate(candidate) {
  return `${candidate.provider}/${candidate.model}${candidate.effort ? `#${candidate.effort}` : ''}`;
}

// Wall scoping (code#13693, 2026-11-23): the closed vocabulary for a
// provider block's optional "wallScope" declaration -- the scope at
// which the provider's quota cap actually binds. Absent = inferred
// scope; a declared value is the override consumed when inference gets
// a provider wrong.
export const WALL_SCOPES = ['per-model', 'provider', 'account'];

// The credential / endpoint declarations a provider block can carry, by
// the labels the alias invariant compares. An alias must inherit these
// from its base silently: re-declaring one with a DIFFERENT value would
// quietly give the alias a different credential or endpoint than the
// account it is an alias of.
function providerConnectionDeclarations(block) {
  const declarations = {};
  if (!isObject(block)) return declarations;
  const record = (label, value) => {
    if (value !== undefined) declarations[label] = value;
  };
  record('apiKey', block.apiKey);
  record('credential', block.credential);
  record('baseURL', block.baseURL);
  record('api', block.api);
  if (isObject(block.options)) {
    record('options.apiKey', block.options.apiKey);
    record('options.credential', block.options.credential);
    record('options.baseURL', block.options.baseURL);
    record('options.api', block.options.api);
  }
  return declarations;
}

// Every concrete provider/model seat named anywhere in model_routes:
// string targets, object targets, and weights keys (a weights key is a
// seat the pool weighs, so it names the leaf exactly as a target does).
function routeSeatReferences(config) {
  const seats = [];
  const modelRoutes = activeMap(config, 'model_routes');
  if (!isObject(modelRoutes)) return seats;
  for (const [routeName, route] of Object.entries(modelRoutes)) {
    if (!isObject(route)) continue;
    if (Array.isArray(route.targets)) {
      route.targets.forEach((target, index) => {
        const reference = typeof target === 'string' ? target : isObject(target) ? target.model : null;
        const parsed = typeof reference === 'string' ? splitModelReference(reference) : null;
        if (parsed) seats.push({ ...parsed, route: routeName, where: `model route "${routeName}" targets[${index}]` });
      });
    }
    if (isObject(route.weights)) {
      for (const key of Object.keys(route.weights)) {
        const parsed = splitModelReference(key);
        if (parsed) seats.push({ ...parsed, route: routeName, where: `model route "${routeName}" weights` });
      }
    }
  }
  return seats;
}

// Explicit per-route seat weights, keyed "route|provider/model".
// Weights keys name the leaf exactly as targets do (see
// routeSeatReferences); the paid-tail exemption in rule (c) compares
// the free alias seat's weight against the base seat's weight within
// one route, so it needs the numbers, not just the references.
function routeSeatWeights(config) {
  const weights = new Map();
  const modelRoutes = activeMap(config, 'model_routes');
  if (!isObject(modelRoutes)) return weights;
  for (const [routeName, route] of Object.entries(modelRoutes)) {
    if (!isObject(route) || !isObject(route.weights)) continue;
    for (const [key, value] of Object.entries(route.weights)) {
      const parsed = splitModelReference(key);
      if (parsed && typeof value === 'number') {
        weights.set(`${routeName}|${parsed.provider}/${parsed.model}`, value);
      }
    }
  }
  return weights;
}

// Wall-scope declarations and the free/paid alias split invariants:
// (a) a wallScope value outside the closed vocabulary fails, naming
//     the provider;
// (b) an instanceOf alias whose id ends in -free must not declare an
//     apiKey/credential or baseURL that differs from its base
//     provider's -- inheriting silently is the correct shape;
// (c) a model in a -free alias's catalog must not also be seated under
//     the paid base id anywhere in the routes -- that seat would let a
//     wall on the base bench the free model the split exists to free.
//     Paid-tail exemption (code#13677, 2026-11-23): when free and paid
//     are billing states of the SAME model on the SAME account (the
//     OpenAI data-sharing shape -- complimentary tokens first, paid
//     after), the base seat is the designed late fallback, not a
//     split violation, provided the same route also seats the model
//     via the -free alias at a STRICTLY GREATER explicit weight. The
//     exemption is fail-closed: either seat missing a weight, or the
//     base seat weighing as much as or more than the free seat, keeps
//     the failure.
export function inspectProviderWallRules(config) {
  const issues = [];
  const providers = isObject(config?.provider) ? config.provider : {};
  const wallScopeSet = new Set(WALL_SCOPES);
  for (const [providerID, block] of Object.entries(providers)) {
    if (!isObject(block)) continue;
    if (block.wallScope !== undefined && !wallScopeSet.has(block.wallScope)) {
      issues.push(
        `wallScope: provider "${providerID}" declares unknown wallScope ${JSON.stringify(block.wallScope)} (closed vocabulary: ${WALL_SCOPES.join(', ')})`,
      );
    }
  }

  const seats = routeSeatReferences(config);
  for (const [providerID, block] of Object.entries(providers)) {
    if (!providerID.endsWith('-free') || !isObject(block) || typeof block.instanceOf !== 'string') continue;
    const baseID = block.instanceOf;
    const base = providers[baseID];

    const aliasDeclarations = providerConnectionDeclarations(block);
    const baseDeclarations = providerConnectionDeclarations(base);
    for (const [label, value] of Object.entries(aliasDeclarations)) {
      if (JSON.stringify(value) !== JSON.stringify(baseDeclarations[label])) {
        issues.push(
          `wallScope: free alias "${providerID}" declares ${label} ${JSON.stringify(value)} differing from its base provider "${baseID}" (${JSON.stringify(baseDeclarations[label]) ?? 'undeclared'}); a -free alias must inherit its base's credential and endpoint silently`,
        );
      }
    }

    if (isObject(block.models) && isObject(base)) {
      const weights = routeSeatWeights(config);
      for (const model of Object.keys(block.models)) {
        for (const seat of seats) {
          if (seat.provider !== baseID || seat.model !== model) continue;
          const freeWeight = weights.get(`${seat.route}|${providerID}/${model}`);
          const baseWeight = weights.get(`${seat.route}|${baseID}/${model}`);
          if (freeWeight !== undefined && baseWeight !== undefined && baseWeight < freeWeight) continue;
          issues.push(
            `wallScope: model "${model}" is in free alias "${providerID}"'s catalog but is also seated under its paid base "${baseID}" at ${seat.where}; seat it via the alias so a wall on the base cannot bench it -- or, for a same-model paid tail, seat it via the alias in the same route at a strictly greater weight (the free-first / paid-tail shape, code#13677)`,
          );
        }
      }
    }
  }
  return issues;
}

// The model ids in a provider's effective catalog: an explicit
// models map wins; when absent, follow instanceOf to the base
// provider (the same walk catalogInfo makes). Null when the chain
// cannot be resolved from the tracked config.
function effectiveCatalogModels(config, providerID) {
  const seen = new Set();
  let id = providerID;
  while (typeof id === 'string' && id && !seen.has(id)) {
    seen.add(id);
    const block = config.provider?.[id];
    if (!isObject(block)) return null;
    if (isObject(block.models)) return Object.keys(block.models);
    id = block.instanceOf;
  }
  return null;
}

// Complimentary-token metering declarations (code#13839): a
// provider block's optional "tokenMetering" — named groups of
// models, each with the daily token bucket the group draws on and
// a safety margin — is what the route proxy's metering wall
// consumes. The proxy tolerates a malformed declaration by never
// engaging (and naming it at load); this guard is the fail-closed
// half: a malformed declaration must not land in the tracked
// config at all. Rules:
// (a) the declaration is an object with a non-empty "groups"
//     object; each group is an object whose dailyTokens is a
//     positive integer and whose marginTokens (when present) is
//     an integer >= 0 and < dailyTokens;
// (b) each group's models is a non-empty array of model ids, and
//     no model is mapped to more than one group;
// (c) when the provider's effective catalog resolves from the
//     tracked config, every mapped model is in the catalog and
//     every catalog model is mapped — an unmapped catalog model
//     could never wall and would bill silently past the bucket.
export function inspectProviderMeteringRules(config) {
  const issues = [];
  const providers = isObject(config?.provider) ? config.provider : {};
  for (const [providerID, block] of Object.entries(providers)) {
    if (!isObject(block) || block.tokenMetering === undefined) continue;
    const prefix = `tokenMetering: provider "${providerID}"`;
    const metering = block.tokenMetering;
    if (!isObject(metering) || !isObject(metering.groups) || !Object.keys(metering.groups).length) {
      issues.push(`${prefix} declares tokenMetering without a non-empty "groups" object`);
      continue;
    }
    const mapped = new Map();
    for (const [groupName, group] of Object.entries(metering.groups)) {
      if (!isObject(group)) {
        issues.push(`${prefix} group "${groupName}" is not an object`);
        continue;
      }
      if (!Number.isInteger(group.dailyTokens) || group.dailyTokens <= 0) {
        issues.push(
          `${prefix} group "${groupName}" declares dailyTokens ${JSON.stringify(group.dailyTokens)} (expected a positive integer)`,
        );
      }
      const margin = group.marginTokens ?? 0;
      if (!Number.isInteger(margin) || margin < 0 || (Number.isInteger(group.dailyTokens) && margin >= group.dailyTokens)) {
        issues.push(
          `${prefix} group "${groupName}" declares marginTokens ${JSON.stringify(group.marginTokens)} (expected an integer >= 0 and < dailyTokens)`,
        );
      }
      if (!Array.isArray(group.models) || !group.models.length || !group.models.every((m) => typeof m === 'string' && m)) {
        issues.push(`${prefix} group "${groupName}" declares models ${JSON.stringify(group.models)} (expected a non-empty array of model ids)`);
        continue;
      }
      for (const model of group.models) {
        if (mapped.has(model)) {
          issues.push(
            `${prefix} maps model "${model}" to both group "${mapped.get(model)}" and group "${groupName}"; a model belongs to exactly one complimentary group`,
          );
        } else {
          mapped.set(model, groupName);
        }
      }
    }
    const catalog = effectiveCatalogModels(config, providerID);
    if (catalog) {
      const catalogSet = new Set(catalog);
      for (const [model, groupName] of mapped) {
        if (!catalogSet.has(model)) {
          issues.push(
            `${prefix} maps model "${model}" (group "${groupName}") which is not in the provider's catalog; the wall would watch a model the provider does not serve`,
          );
        }
      }
      for (const model of catalog) {
        if (!mapped.has(model)) {
          issues.push(
            `${prefix} leaves catalog model "${model}" unmapped; every model in a metered provider's catalog must belong to exactly one group, or it can never wall and bills silently past the bucket`,
          );
        }
      }
    }
  }
  return issues;
}

export function inspectRouteRules(config) {
  const issues = [];
  const issueSet = new Set();
  const addIssue = (issue) => {
    if (!issueSet.has(issue)) {
      issueSet.add(issue);
      issues.push(issue);
    }
  };
  // Warnings never fail the check. The designation coverage mode
  // (code#17199 scope 2) reports here while it is warning-first; it
  // becomes an error once the cataloguing pass reaches zero
  // undesignated routable models (design migration step 5).
  const warnings = [];
  const warningSet = new Set();
  const addWarning = (warning) => {
    if (!warningSet.has(warning)) {
      warningSet.add(warning);
      warnings.push(warning);
    }
  };
  const disabled = new Set(Array.isArray(config.disabled_providers) ? config.disabled_providers : []);
  const modelRoutes = activeMap(config, 'model_routes');
  const providerRoutes = activeMap(config, 'provider_routes');
  const modelRouteWindows = activeMap(config, 'model_route_windows');
  const tiers = {};

  const resolve = (reference, effort, tier, trace, stack, seen) => {
    const parsed = splitModelReference(reference);
    if (!parsed) {
      addIssue(`${tier}: invalid model target ${JSON.stringify(reference)} at ${trace}`);
      return [];
    }
    const selectedEffort = parsed.effort ?? effort;

    if (parsed.provider === 'opencode-route') {
      const route = modelRoutes?.[parsed.model];
      if (!isObject(route)) {
        addIssue(`${tier}: referenced model route "${parsed.model}" is missing at ${trace}`);
        return [];
      }
      if (stack.includes(parsed.model)) {
        // The runtime route expander prunes re-entry through a declared
        // class-fallback edge. The canonical fallback graph is acyclic;
        // this guard keeps future declared fallbacks from being reported
        // as ordinary composition cycles. The traversal remains bounded
        // by the seen set below either way.
        if (!CLASS_FALLBACK_PAIRS.has(`${stack.at(-1)}->${parsed.model}`)) {
          addIssue(`${tier}: model-route cycle ${[...stack, parsed.model].join(' -> ')}`);
        }
        return [];
      }
      // Match runtime resolveRoute: one shared seen set per tier
      // resolution, so a repeated nested-route reference is expanded
      // once. Ancestry (stack) still reports true cycles above.
      if (seen.has(parsed.model)) return [];
      seen.add(parsed.model);
      return resolveTargets(route, selectedEffort, tier, `${trace} -> ${parsed.model}`, [...stack, parsed.model], seen);
    }

    // Configured concrete providers take precedence over a same-named group,
    // matching providerRouteDef in the route proxy.
    const concreteProvider = isObject(config.provider?.[parsed.provider]) || BUILTIN_PROVIDER_IDS.has(parsed.provider);
    const providerRoute = concreteProvider ? null : providerRoutes?.[parsed.provider];
    if (isObject(providerRoute)) {
      // The runtime disables a provider-route group before expanding any
      // member. Keep a disabled placeholder for the audit report, but do not
      // let its enabled-looking members prove tier coverage.
      if (disabled.has(parsed.provider)) {
        return [{
          provider: parsed.provider,
          model: parsed.model,
          effort: selectedEffort,
          disabled: true,
          disabled_route: true,
          funds: isMeteredModel(`${parsed.provider}/${parsed.model}`),
          catalog: 'unknown',
          exists: null,
          trace,
        }];
      }
      if (!Array.isArray(providerRoute.providers) || providerRoute.providers.length === 0) {
        addIssue(`${tier}: provider route "${parsed.provider}" has no providers at ${trace}`);
        return [];
      }
      return providerRoute.providers.flatMap((provider) => {
        if (typeof provider !== 'string' || !provider) {
          addIssue(`${tier}: provider route "${parsed.provider}" has an invalid provider at ${trace}`);
          return [];
        }
        const concreteProvider = isObject(config.provider?.[provider]) || BUILTIN_PROVIDER_IDS.has(provider);
        if (provider === 'opencode-route' || !concreteProvider) {
          addIssue(`${tier}: provider route "${parsed.provider}" has non-concrete member "${provider}" at ${trace}`);
          return [];
        }
        if (disabled.has(provider)) {
          return appendLeaf(provider, parsed.model, selectedEffort, tier, `${trace} -> ${parsed.provider}`);
        }
        const catalog = catalogInfo(config, provider, parsed.model);
        // The runtime skips a group member whose known catalog lacks this
        // model; heterogeneous provider routes are valid.
        if (catalog.catalog === 'tracked' && !catalog.exists) return [];
        return appendLeaf(provider, parsed.model, selectedEffort, tier, `${trace} -> ${parsed.provider}`);
      });
    }

    return appendLeaf(parsed.provider, parsed.model, selectedEffort, tier, trace);
  };

  const appendLeaf = (provider, model, effort, tier, trace) => {
    const catalog = catalogInfo(config, provider, model);
    const candidate = {
      provider,
      model,
      effort,
      disabled: disabled.has(provider),
      funds: isMeteredModel(`${provider}/${model}`),
      catalog: catalog.catalog,
      exists: catalog.exists,
      trace,
    };
    if (!candidate.disabled && catalog.catalog === 'tracked' && !catalog.exists) {
      addIssue(`${tier}: ${provider}/${model} is missing from its tracked provider catalog (via ${trace})`);
    }
    return [candidate];
  };

  const resolveTargets = (route, incomingEffort, tier, trace, stack, seen) => {
    if (!Array.isArray(route.targets)) {
      addIssue(`${tier}: route "${trace.split(' -> ').at(-1)}" has no targets list`);
      return [];
    }
    // An empty target list is a deliberate chain stage that contributes
    // nothing (the runtime expands it to zero candidates). Tier coverage
    // is judged on the whole chain, so an emptied stage is not an issue.
    if (route.targets.length === 0) return [];
    return route.targets.flatMap((target, index) => {
      const targetTrace = `${trace}.targets[${index}]`;
      const windowGate = isObject(target) ? normalizeWindowGate(target.window) : null;
      if (windowGate && (!isObject(modelRouteWindows) || !Object.hasOwn(modelRouteWindows, windowGate.name))) {
        addIssue(`${tier}: target at ${targetTrace} names unknown model-route window "${windowGate.name}"`);
        // An unknown non-inverted gate is permanently closed in the router.
        if (!windowGate.invert) return [];
      } else if (windowGate && windowIsPermanentlyClosed(modelRouteWindows[windowGate.name])) {
        addIssue(`${tier}: target at ${targetTrace} uses permanently closed model-route window "${windowGate.name}"`);
        if (!windowGate.invert) return [];
      }
      let effort = incomingEffort;
      if (isObject(target) && isObject(target.variants) && effort !== null) {
        if (Object.hasOwn(target.variants, effort)) {
          const remapped = target.variants[effort];
          if (typeof remapped !== 'string' || !remapped) {
            addIssue(`${tier}: invalid effort remap for ${JSON.stringify(effort)} at ${targetTrace}`);
            return [];
          }
          effort = remapped;
        }
      }
      const reference = typeof target === 'string' ? target : isObject(target) ? target.model : null;
      if (typeof reference !== 'string') {
        addIssue(`${tier}: target at ${targetTrace} must be a model string or object with a model string`);
        return [];
      }
      return resolve(reference, effort, tier, targetTrace, stack, seen);
    });
  };

  for (const tier of REQUIRED_TIERS) {
    if (!isObject(modelRoutes) || !isObject(modelRoutes[tier])) {
      addIssue(`${tier}: required tier route is missing`);
      tiers[tier] = { members: [], disabled_excluded: [], funds_excluded: [], coverage: [] };
      continue;
    }
    const candidates = resolve(`opencode-route/${tier}`, null, tier, tier, [], new Set());
    const disabledExcluded = candidates.filter((candidate) => candidate.disabled);
    const fundsExcluded = candidates.filter((candidate) => !candidate.disabled && candidate.funds);
    const members = candidates.filter((candidate) => !candidate.disabled);
    const eligible = members.filter((candidate) => !candidate.funds);
    const coverage = eligible.filter((candidate) => candidate.catalog === 'tracked' && candidate.exists);

    if (coverage.length === 0) {
      addIssue(`${tier}: no enabled, tracked, existing, non-funds model provides live coverage`);
    }

    const pinned = eligible.filter((candidate) => typeof candidate.effort === 'string' && candidate.effort.length > 0);
    if (pinned.length === 0) {
      addIssue(`${tier}: no enabled non-funds model has an explicit effort variant`);
    }

    let effortVariantsChecked = 0;
    for (const candidate of eligible) {
      if (candidate.catalog !== 'tracked' || !candidate.exists) continue;
      const modelInfo = catalogInfo(config, candidate.provider, candidate.model).model;
      if (!isObject(modelInfo?.variants)) continue;
      effortVariantsChecked += 1;
      if (!candidate.effort) {
        addIssue(`${tier}: ${candidate.provider}/${candidate.model} has no effort selected although its tracked catalog defines variants`);
      } else if (!Object.hasOwn(modelInfo.variants, candidate.effort)) {
        addIssue(`${tier}: ${formatCandidate(candidate)} is not a declared variant in its tracked catalog`);
      }
    }

    tiers[tier] = {
      candidate_count: candidates.length,
      members,
      disabled_excluded: disabledExcluded,
      funds_excluded: fundsExcluded,
      coverage,
      effort_pinned: pinned.length,
      effort_variants_checked: effortVariantsChecked,
      unknown_catalogs: eligible.filter((candidate) => candidate.catalog === 'unknown').length,
    };
  }

  // Class fallback layout + whole-graph composition cycle pass.
  // Cycles the tier resolver already reported are not repeated.
  // Time-of-day window metadata (#9378 stage 2): a window's `class`
  // must be in the closed vocabulary, and a route's `windows`
  // binding must be a list of known window names (the proxy ignores
  // unknown binding names at record time).
  if (isObject(modelRouteWindows)) {
    for (const [name, window] of Object.entries(modelRouteWindows)) {
      if (!isObject(window)) {
        addIssue(`window: model-route window "${name}" must be an object with start/end`);
        continue;
      }
      if (window.class !== undefined && !WINDOW_CLASSES.includes(window.class)) {
        addIssue(
          `window: model-route window "${name}" has unknown class ${JSON.stringify(window.class)} (expected one of ${WINDOW_CLASSES.join(', ')})`,
        );
      }
    }
  }
  if (isObject(modelRoutes)) {
    for (const [routeName, route] of Object.entries(modelRoutes)) {
      if (!isObject(route) || route.windows === undefined) continue;
      if (!Array.isArray(route.windows) || !route.windows.every((w) => typeof w === 'string' && w)) {
        addIssue(`route "${routeName}": "windows" must be a list of model-route window names`);
        continue;
      }
      for (const w of route.windows) {
        if (!isObject(modelRouteWindows) || !Object.hasOwn(modelRouteWindows, w)) {
          addIssue(`route "${routeName}": "windows" names unknown model-route window "${w}"`);
        }
      }
    }
  }
  const reportedCycleKeys = new Set();
  for (const issue of issues) {
    const match = /model-route cycle (.+)$/.exec(issue);
    if (match) reportedCycleKeys.add(cycleKey(match[1].split(' -> ')));
  }
  for (const issue of inspectFallbackLayout(modelRoutes, CLASS_FALLBACKS, reportedCycleKeys)) {
    addIssue(issue);
  }

  // Purpose designations (code#13675, 2026-11-23): walk EVERY pool in
  // model_routes (not only the four tiers), resolving targets with the
  // same resolver as the tier pass (provider-route expansion and
  // instanceOf catalog following included), and enforce:
  // (a) a leaf whose model id has a designation must have the pool's
  //     purpose in its purposes list;
  // (b) purposes/capabilities values (designation entries and pool
  //     purpose fields) must be in the closed vocabularies above;
  // (c) a model designated without chat must never resolve into a
  //     chat-purpose pool -- rule (a) applied to chat pools, which
  //     mechanises the systemone decision-only convention.
  const designations = activeMap(config, 'model_designations');
  if (designations !== undefined && designations !== null) {
    if (!isObject(designations)) {
      addIssue('designation: "model_designations" must be an object keyed by bare model id');
    } else {
      const purposeSet = new Set(DESIGNATION_PURPOSES);
      const capabilitySet = new Set(DESIGNATION_CAPABILITIES);
      for (const [modelId, entry] of Object.entries(designations)) {
        if (!isObject(entry)) {
          addIssue(`designation: model "${modelId}" designation must be an object with purposes/capabilities lists`);
          continue;
        }
        if (!Array.isArray(entry.purposes) || entry.purposes.length === 0) {
          addIssue(`designation: model "${modelId}" must declare a non-empty purposes list`);
        } else {
          for (const purpose of entry.purposes) {
            if (!purposeSet.has(purpose)) {
              addIssue(
                `designation: model "${modelId}" has unknown purpose ${JSON.stringify(purpose)} (closed vocabulary: ${DESIGNATION_PURPOSES.join(', ')})`,
              );
            }
          }
        }
        if (entry.source !== undefined && (typeof entry.source !== 'string' || entry.source.trim().length === 0)) {
          addIssue(`designation: model "${modelId}" source must be a non-empty string naming its asserting source`);
        }
        if (entry.capabilities !== undefined) {
          if (!Array.isArray(entry.capabilities)) {
            addIssue(`designation: model "${modelId}" capabilities must be a list`);
          } else {
            for (const capability of entry.capabilities) {
              if (!capabilitySet.has(capability)) {
                addIssue(
                  `designation: model "${modelId}" has unknown capability ${JSON.stringify(capability)} (closed vocabulary: ${DESIGNATION_CAPABILITIES.join(', ')})`,
                );
              }
            }
          }
        }
        // Voice pairing (code#17199 scope 2): a voice designation is a
        // realtime bidirectional-audio session endpoint, so it must
        // also carry the audio-bidir capability.
        if (
          Array.isArray(entry.purposes)
          && entry.purposes.includes('voice')
          && !(Array.isArray(entry.capabilities) && entry.capabilities.includes('audio-bidir'))
        ) {
          addIssue(
            `designation: model "${modelId}" is designated "voice" but does not carry the "audio-bidir" capability (a voice designation requires audio-bidir)`,
          );
        }
      }

      if (isObject(modelRoutes)) {
        // Resolving non-tier pools can surface ordinary resolver
        // findings (missing tracked models, windows, cycles) that the
        // tier pass deliberately does not judge for pools it never
        // reaches. This pass judges designations only, so resolver
        // findings first raised here are pruned below; designation
        // findings keep the "designation:" prefix.
        const issuesBeforeWalk = new Set(issues);
        const routableModels = new Set();
        for (const [poolName, route] of Object.entries(modelRoutes)) {
          if (!isObject(route)) continue;
          const poolPurpose = route.purpose ?? 'chat';
          if (!purposeSet.has(poolPurpose)) {
            addIssue(
              `designation: pool "${poolName}" declares unknown purpose ${JSON.stringify(route.purpose)} (closed vocabulary: ${DESIGNATION_PURPOSES.join(', ')})`,
            );
            continue;
          }
          const candidates = resolve(`opencode-route/${poolName}`, null, poolName, poolName, [], new Set());
          for (const candidate of candidates) {
            routableModels.add(candidate.model);
            const entry = designations[candidate.model];
            if (!isObject(entry) || !Array.isArray(entry.purposes)) continue;
            if (!entry.purposes.includes(poolPurpose)) {
              addIssue(
                `designation: model "${candidate.model}" is designated for [${entry.purposes.join(', ')}] but resolves into pool "${poolName}" (purpose "${poolPurpose}") via ${candidate.trace}`,
              );
            }
          }
        }
        for (let index = issues.length - 1; index >= 0; index -= 1) {
          if (!issuesBeforeWalk.has(issues[index]) && !issues[index].startsWith('designation:')) {
            issueSet.delete(issues[index]);
            issues.splice(index, 1);
          }
        }

        // Coverage mode (code#17199 scope 2; design section 2, "the
        // positive check"): every routable model id -- one that
        // resolves in any pool's targets, the same resolution the walk
        // above performs -- must have a model_designations entry.
        // Warning-first: findings land in warnings, not issues, until
        // the cataloguing pass reaches zero undesignated routable
        // models, when this becomes an error (design migration step 5).
        for (const modelId of [...routableModels].sort()) {
          if (!isObject(designations[modelId])) {
            addWarning(
              `designation coverage: routable model "${modelId}" has no model_designations entry (warning-first per code#17199; becomes an error once the cataloguing pass reaches zero undesignated routable models)`,
            );
          }
        }

        // Provider-route "serves" cross-check (code#17199 scope 2;
        // design section 2): a provider route may declare the purposes
        // it serves, drawn from the same closed vocabulary (absent =
        // unrestricted). A designated model the route carries whose
        // purposes are disjoint from the declared serves is outside
        // the route's declared kind and is flagged. Undesignated
        // models are the coverage mode's concern, not this check's.
        if (isObject(providerRoutes)) {
          for (const [routeName, routeDef] of Object.entries(providerRoutes)) {
            if (!isObject(routeDef) || routeDef.serves === undefined) continue;
            if (!Array.isArray(routeDef.serves) || routeDef.serves.length === 0) {
              addIssue(`designation: provider route "${routeName}" serves must be a non-empty list of purposes`);
              continue;
            }
            const servesSet = new Set();
            for (const purpose of routeDef.serves) {
              if (!purposeSet.has(purpose)) {
                addIssue(
                  `designation: provider route "${routeName}" declares unknown serves purpose ${JSON.stringify(purpose)} (closed vocabulary: ${DESIGNATION_PURPOSES.join(', ')})`,
                );
              } else {
                servesSet.add(purpose);
              }
            }
            if (servesSet.size === 0 || !Array.isArray(routeDef.providers)) continue;
            for (const provider of routeDef.providers) {
              const catalog = effectiveCatalogModels(config, provider);
              if (!catalog) continue;
              for (const modelId of catalog) {
                const entry = designations[modelId];
                if (!isObject(entry) || !Array.isArray(entry.purposes)) continue;
                if (!entry.purposes.some((purpose) => servesSet.has(purpose))) {
                  addIssue(
                    `designation: provider route "${routeName}" declares serves [${routeDef.serves.join(', ')}] but carries model "${modelId}" designated for [${entry.purposes.join(', ')}] via provider "${provider}"`,
                  );
                }
              }
            }
          }
        }
      }
    }
  }

  // Wall-scope declarations + free/paid alias invariants (code#13693).
  for (const issue of inspectProviderWallRules(config)) addIssue(issue);

  // Complimentary-token metering declarations (code#13839).
  for (const issue of inspectProviderMeteringRules(config)) addIssue(issue);

  return { tiers, issues, warnings };
}

export function checkRouteRules(source) {
  return inspectRouteRules(typeof source === 'string' ? parseJsonc(source) : source).issues;
}

export function parseArgs(argv) {
  let configPath = null;
  let json = false;
  for (const token of argv) {
    if (token === '--json') {
      if (json) throw new Error('--json was given more than once');
      json = true;
    } else if (token.startsWith('--')) {
      throw new Error(`unrecognised argument: ${token}`);
    } else if (configPath) {
      throw new Error(`unexpected positional argument: ${token}`);
    } else {
      configPath = token;
    }
  }
  return { configPath: path.resolve(configPath ?? DEFAULT_CONFIG), json };
}

async function main(argv) {
  const { configPath, json } = parseArgs(argv);
  const result = inspectRouteRules(parseJsonc(fs.readFileSync(configPath, 'utf8')));
  if (json) {
    console.log(JSON.stringify({ config: configPath, ...result }, null, 2));
  } else {
    for (const tier of REQUIRED_TIERS) {
      const summary = result.tiers[tier];
      console.log(
        `${tier}: ${summary.coverage.length} tracked live coverage model(s); ${summary.members.length} active non-disabled candidate(s); ${summary.disabled_excluded.length} disabled seat(s) excluded; ${summary.effort_pinned} effort-pinned candidate(s), ${summary.effort_variants_checked} checked against tracked variants, ${summary.unknown_catalogs} catalog-unknown`,
      );
    }
    for (const warning of result.warnings) console.error(`warning: ${warning}`);
    for (const issue of result.issues) console.error(`- ${issue}`);
    if (result.issues.length === 0) console.log(`Route-rule guard passed: ${configPath}`);
  }
  if (result.issues.length > 0) process.exitCode = 1;
}

const isMain = (() => {
  try {
    return process.argv[1] && fs.realpathSync(process.argv[1]) === fs.realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
})();

if (isMain) {
  try {
    await main(process.argv.slice(2));
  } catch (error) {
    console.error(`[route-rules] ${error?.message ?? error}`);
    process.exitCode = 2;
  }
}
