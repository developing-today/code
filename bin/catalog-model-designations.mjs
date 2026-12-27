#!/usr/bin/env node

// Cataloguing pass for model_designations (code#17199 scope 1, design
// code#10306 / doc/2026-11-30-1253_design_kind-modality-marking).
//
// Diffs models.dev's published per-model modality/context data against
// the `model_designations` registry in .opencode/opencode.jsonc and
// emits a gap list. It NEVER writes config: the output is the work list
// for the designation pass (catalog-asserted entries first, hand-marks
// last, per the design's provenance discipline).
//
// "Routable" follows the design (and the resolution
// bin/check-opencode-route-rules.mjs already performs): a bare model id
// that appears in a pool's targets or weights in model_routes, either
// directly (provider/model) or through a provider route
// (provider-route-id/model, expanded over the route's providers).
// Class-route references (opencode-route/<route>) name pools, not
// models, and are skipped — their own targets are counted directly.
//
// Gap classes:
//   undesignated            routable, no model_designations entry
//   capabilities-missing    designated, models.dev asserts input
//                           modalities the entry does not carry
//   catalog-missing         routable, absent from models.dev entirely
//                           (hand-mark candidate: Zen-only ids,
//                           stealth/free models)
//   ok                      designated and consistent with the catalog
//
// Usage:
//   node bin/catalog-model-designations.mjs [--config <path>]
//        [--catalog <path>] [--catalog-url <url>] [--json]
// Exit codes: 0 = gap list emitted (gaps are a report, not a failure —
// the checker owns enforcement); 2 = config or catalog unreadable.

import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { parseJsonc } from './provider-catalog-sync.mjs';

export const DEFAULT_CONFIG = '.opencode/opencode.jsonc';
export const DEFAULT_CATALOG_URL = 'https://models.dev/api.json';

// models.dev input modality -> designation capability (design §3:
// output modalities are out of scope except as purposes).
const MODALITY_TO_CAPABILITY = {
  image: 'visual',
  pdf: 'pdf',
  audio: 'audio-in',
};

function isObject(value) {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function splitModelReference(reference) {
  if (typeof reference !== 'string') return null;
  const slash = reference.indexOf('/');
  if (slash < 1 || slash === reference.length - 1) return null;
  const provider = reference.slice(0, slash);
  const suffix = reference.slice(slash + 1);
  const hash = suffix.lastIndexOf('#');
  const model = hash < 0 ? suffix : suffix.slice(0, hash);
  if (!model) return null;
  return { provider, model };
}

function activeMap(config, key) {
  if (isObject(config?.[key])) return config[key];
  if (isObject(config?.experimental?.[key])) return config.experimental[key];
  return null;
}

// Every concrete provider/model seat named anywhere in model_routes:
// string targets, object targets, and weights keys (mirrors the
// checker's routeSeatReferences).
export function routeSeatReferences(config) {
  const seats = [];
  const modelRoutes = activeMap(config, 'model_routes');
  if (!isObject(modelRoutes)) return seats;
  for (const [routeName, route] of Object.entries(modelRoutes)) {
    if (!isObject(route)) continue;
    if (Array.isArray(route.targets)) {
      for (const target of route.targets) {
        const reference = typeof target === 'string' ? target : isObject(target) ? target.model : null;
        const parsed = typeof reference === 'string' ? splitModelReference(reference) : null;
        if (parsed) seats.push({ ...parsed, route: routeName });
      }
    }
    if (isObject(route.weights)) {
      for (const key of Object.keys(route.weights)) {
        const parsed = splitModelReference(key);
        if (parsed) seats.push({ ...parsed, route: routeName });
      }
    }
  }
  return seats;
}

// Routable bare model ids with their carrier providers. A seat whose
// provider is a provider route expands over the route's providers; a
// seat via opencode-route/<route> names a pool, not a model.
export function routableModels(config) {
  const providerRoutes = activeMap(config, 'provider_routes') ?? {};
  const routable = new Map();
  for (const seat of routeSeatReferences(config)) {
    if (seat.provider === 'opencode-route') continue;
    const carriers = isObject(providerRoutes[seat.provider]) && Array.isArray(providerRoutes[seat.provider].providers)
      ? providerRoutes[seat.provider].providers
      : [seat.provider];
    if (!routable.has(seat.model)) routable.set(seat.model, { model: seat.model, carriers: new Set(), routes: new Set() });
    const entry = routable.get(seat.model);
    for (const carrier of carriers) entry.carriers.add(carrier);
    entry.routes.add(seat.route);
  }
  return routable;
}

// Index models.dev by bare model id. The catalog is keyed by its own
// provider ids, which do not match this config's local provider ids
// (_openai, openai.main, ...), so the bare id is the join key; when
// several catalog providers assert the same id, their asserted input
// modalities are unioned and every asserting provider is named.
export function indexCatalog(catalog) {
  const index = new Map();
  if (!isObject(catalog)) return index;
  for (const [providerId, provider] of Object.entries(catalog)) {
    if (!isObject(provider?.models)) continue;
    for (const [modelId, model] of Object.entries(provider.models)) {
      if (!index.has(modelId)) index.set(modelId, { providers: [], inputModalities: new Set(), context: null });
      const entry = index.get(modelId);
      entry.providers.push(providerId);
      for (const modality of model?.modalities?.input ?? []) entry.inputModalities.add(modality);
      const context = model?.limit?.context;
      if (typeof context === 'number') entry.context = entry.context === null ? context : Math.max(entry.context, context);
    }
  }
  return index;
}

export function catalogCapabilities(catalogEntry) {
  const capabilities = new Set();
  if (!catalogEntry) return capabilities;
  for (const modality of catalogEntry.inputModalities) {
    const capability = MODALITY_TO_CAPABILITY[modality];
    if (capability) capabilities.add(capability);
  }
  return capabilities;
}

export function diffDesignations(config, catalog) {
  const designations = isObject(config?.model_designations) ? config.model_designations : {};
  const catalogIndex = indexCatalog(catalog);
  const rows = [];
  for (const { model, carriers, routes } of routableModels(config).values()) {
    const designation = isObject(designations[model]) ? designations[model] : null;
    const catalogEntry = catalogIndex.get(model) ?? null;
    const asserted = catalogCapabilities(catalogEntry);
    const designated = new Set(Array.isArray(designation?.capabilities) ? designation.capabilities : []);
    const missingCapabilities = [...asserted].filter((capability) => !designated.has(capability));
    let gap = 'ok';
    if (!designation) gap = 'undesignated';
    else if (missingCapabilities.length > 0) gap = 'capabilities-missing';
    if (!catalogEntry && gap === 'ok') gap = 'catalog-missing';
    if (!catalogEntry && !designation) gap = 'undesignated+catalog-missing';
    rows.push({
      model,
      gap,
      carriers: [...carriers].sort(),
      routes: [...routes].sort(),
      designatedPurposes: Array.isArray(designation?.purposes) ? designation.purposes : null,
      designatedCapabilities: [...designated].sort(),
      designationSource: typeof designation?.source === 'string' ? designation.source : null,
      catalogProviders: catalogEntry ? [...catalogEntry.providers].sort() : [],
      catalogInputModalities: catalogEntry ? [...catalogEntry.inputModalities].sort() : [],
      catalogAssertedCapabilities: [...asserted].sort(),
      missingCapabilities: missingCapabilities.sort(),
      catalogContext: catalogEntry ? catalogEntry.context : null,
    });
  }
  rows.sort((a, b) => a.model.localeCompare(b.model));
  const summary = {};
  for (const row of rows) summary[row.gap] = (summary[row.gap] ?? 0) + 1;
  return { rows, summary, routableTotal: rows.length };
}

async function loadCatalog(catalogPath, catalogUrl) {
  if (catalogPath) return JSON.parse(fs.readFileSync(catalogPath, 'utf8'));
  const response = await fetch(catalogUrl);
  if (!response.ok) throw new Error(`catalog fetch failed: HTTP ${response.status} from ${catalogUrl}`);
  return response.json();
}

// Value of an option-taking flag, validated before any I/O. A missing
// value (flag last) or an option consumed as the value (--catalog --foo)
// is a usage error, so a bare `--catalog` can never silently fall through
// to the remote catalog fetch.
function optionValue(argv, i, flag) {
  if (i + 1 >= argv.length) throw new Error(`missing value for ${flag}`);
  const value = argv[++i];
  if (value.startsWith('--')) throw new Error(`missing value for ${flag}`);
  return value;
}

async function main(argv) {
  let configPath = DEFAULT_CONFIG;
  let catalogPath = null;
  let catalogUrl = DEFAULT_CATALOG_URL;
  let json = false;
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--config') configPath = optionValue(argv, i, '--config');
    else if (argv[i] === '--catalog') catalogPath = optionValue(argv, i, '--catalog');
    else if (argv[i] === '--catalog-url') catalogUrl = optionValue(argv, i, '--catalog-url');
    else if (argv[i] === '--json') json = true;
    else throw new Error(`unknown argument: ${argv[i]}`);
  }
  const config = parseJsonc(fs.readFileSync(configPath, 'utf8'));
  const catalog = await loadCatalog(catalogPath, catalogUrl);
  const { rows, summary, routableTotal } = diffDesignations(config, catalog);
  if (json) {
    process.stdout.write(`${JSON.stringify({ configPath, catalogSource: catalogPath ?? catalogUrl, routableTotal, summary, rows }, null, 2)}\n`);
    return;
  }
  process.stdout.write(`cataloguing pass: ${routableTotal} routable model(s) from ${configPath}\n`);
  for (const [gap, count] of Object.entries(summary).sort()) process.stdout.write(`  ${gap}: ${count}\n`);
  for (const row of rows) {
    if (row.gap === 'ok') continue;
    const asserted = row.catalogAssertedCapabilities.length > 0 ? row.catalogAssertedCapabilities.join(',') : 'none';
    const missing = row.missingCapabilities.length > 0 ? ` missing=${row.missingCapabilities.join(',')}` : '';
    process.stdout.write(`${row.gap}\t${row.model}\tcarriers=${row.carriers.join(',')}\tcatalog=${row.catalogProviders.join(',') || 'absent'}\tasserted=${asserted}${missing}\tcontext=${row.catalogContext ?? 'unknown'}\n`);
  }
}

// Realpath argv[1] (#23926): comparing the unresolved symlink path
// made symlink invocation vacuously exit 0.
const invokedDirectly = (() => {
  try {
    return Boolean(process.argv[1]) && fileURLToPath(import.meta.url) === fs.realpathSync(process.argv[1]);
  } catch { return false; }
})();
if (invokedDirectly) {
  main(process.argv.slice(2)).catch((error) => {
    process.stderr.write(`catalog-model-designations: ${error.message}\n`);
    process.exit(2);
  });
}
