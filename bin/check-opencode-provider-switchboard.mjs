#!/usr/bin/env node
// Check the live OpenCode provider list against the tracked disabled_providers
// switchboard. The watchdog runs this for a serving server; exit 1 is surfaced
// in opencode-watchdog.service's journal and failed-unit status.
//
// Command line: --config PATH (--url URL | --provider-json PATH)
// Every argument is validated before config/fixture reads or network access.

import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { parseJsonc } from './provider-catalog-sync.mjs';

export const DEFAULT_CONFIG = '.opencode/opencode.jsonc';
export const DEFAULT_PROVIDER_URL = 'http://127.0.0.1:13420/api/provider';
const REQUEST_TIMEOUT_MS = 5000;

class ProviderProbeError extends Error {
  constructor(message) {
    super(message);
    this.name = 'ProviderProbeError';
  }
}

const USAGE = `Usage: node bin/check-opencode-provider-switchboard.mjs [--config PATH] [--url URL | --provider-json PATH]\n\nChecks the effective provider IDs returned by GET /api/provider against the\ntracked config's disabled_providers list. The default URL targets the local\nOpenCode server. Set OPENCODE_SERVER_PASSWORD when the endpoint uses Basic auth.\nExit 1 = provider drift, 2 = config/argument error, 3 = live probe inconclusive.\n`;

function parseArgs(argv) {
  const options = { config: DEFAULT_CONFIG, url: DEFAULT_PROVIDER_URL, providerJson: null, help: false };
  const seen = new Set();
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') {
      options.help = true;
      continue;
    }
    if (!['--config', '--url', '--provider-json'].includes(arg)) {
      throw new Error(`unknown argument: ${arg}\n${USAGE}`);
    }
    if (seen.has(arg)) throw new Error(`duplicate argument: ${arg}\n${USAGE}`);
    seen.add(arg);
    const value = argv[i + 1];
    if (
      typeof value !== 'string' || value === '' || value.startsWith('--') ||
      value !== value.trim()
    ) {
      throw new Error(`${arg} requires a value\n${USAGE}`);
    }
    const optionName = arg === '--provider-json' ? 'providerJson' : arg.slice(2);
    options[optionName] = value;
    i += 1;
  }
  if (options.providerJson !== null && seen.has('--url')) {
    throw new Error('--url and --provider-json are mutually exclusive\n' + USAGE);
  }
  if (seen.has('--provider-json')) options.url = null;
  return options;
}

function isCleanId(value) {
  // A padded ID (" meta") never equals the disabled "meta", so drift
  // would be silently missed (#23872); control characters can forge
  // extra lines in the watchdog journal.
  return (
    typeof value === 'string' && value.length > 0 && value === value.trim() &&
    ![...value].some((ch) => ch.codePointAt(0) < 0x20 || ch.codePointAt(0) === 0x7f)
  );
}

function isRecord(value) {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function validateDisabledProviders(config) {
  if (!isRecord(config) || !Array.isArray(config.disabled_providers)) {
    throw new Error('tracked config must contain a disabled_providers array');
  }
  const disabledProviders = config.disabled_providers;
  if (disabledProviders.some((id) => !isCleanId(id))) {
    throw new Error('tracked disabled_providers must contain only non-empty strings');
  }
  if (new Set(disabledProviders).size !== disabledProviders.length) {
    throw new Error('tracked disabled_providers contains duplicate provider IDs');
  }
  return disabledProviders;
}

export function inspectProviderSwitchboard({ config, providerPayload }) {
  const disabledProviders = validateDisabledProviders(config);
  if (!isRecord(providerPayload) || !Array.isArray(providerPayload.data)) {
    throw new Error('provider response must contain a data array');
  }
  if (providerPayload.data.length === 0) {
    // An empty live list proves nothing about the disabled set; a
    // serving server always lists providers. Inconclusive, not OK.
    throw new Error('provider response data is empty; the live list proves nothing');
  }
  const effectiveProviderIds = [];
  for (const provider of providerPayload.data) {
    if (!isRecord(provider) || !isCleanId(provider.id)) {
      throw new Error('provider response data entries must have a non-empty string id');
    }
    effectiveProviderIds.push(provider.id);
  }
  if (new Set(effectiveProviderIds).size !== effectiveProviderIds.length) {
    throw new Error('provider response data contains duplicate provider IDs');
  }
  const effectiveSet = new Set(effectiveProviderIds);
  const drift = [...new Set(disabledProviders)].filter((id) => effectiveSet.has(id)).sort();
  return {
    disabledProviders: [...disabledProviders].sort(),
    effectiveProviderIds: [...effectiveSet].sort(),
    drift,
  };
}

async function readProviderPayload(options, env) {
  if (options.providerJson !== null) return JSON.parse(fs.readFileSync(options.providerJson, 'utf8'));
  let parsedUrl;
  try {
    parsedUrl = new URL(options.url);
  } catch {
    throw new ProviderProbeError(`GET ${options.url} could not be read: invalid URL`);
  }
  if (!['http:', 'https:'].includes(parsedUrl.protocol)) {
    throw new ProviderProbeError(`GET ${options.url} could not be read: not http(s)`);
  }
  const headers = { Accept: 'application/json' };
  const password = env.OPENCODE_SERVER_PASSWORD;
  if (password) {
    headers.Authorization = `Basic ${Buffer.from(`opencode:${password}`).toString('base64')}`;
  }
  try {
    const response = await fetch(options.url, {
      headers,
      signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    });
    if (!response.ok) throw new ProviderProbeError(`GET ${options.url} returned HTTP ${response.status}`);
    return await response.json();
  } catch (error) {
    if (error instanceof ProviderProbeError) throw error;
    throw new ProviderProbeError(`GET ${options.url} could not be read: ${error instanceof Error ? error.message : String(error)}`);
  }
}

export async function run(argv = process.argv.slice(2), env = process.env) {
  const options = parseArgs(argv);
  if (options.help) {
    process.stdout.write(USAGE);
    return 0;
  }

  const configText = fs.readFileSync(options.config, 'utf8');
  const config = parseJsonc(configText);
  validateDisabledProviders(config);
  const providerPayload = await readProviderPayload(options, env);
  let result;
  try {
    result = inspectProviderSwitchboard({ config, providerPayload });
  } catch (error) {
    if (options.providerJson === null && error instanceof Error && error.message.startsWith('provider response')) {
      throw new ProviderProbeError(error.message);
    }
    throw error;
  }
  if (result.drift.length > 0) {
    process.stderr.write(
      `opencode-provider-switchboard: ALERT: tracked-disabled provider(s) are present in the live provider list: ${result.drift.join(', ')}\n`,
    );
    return 1;
  }
  process.stdout.write(
    `opencode-provider-switchboard: OK: ${result.disabledProviders.length} disabled provider(s); none present in the live list (${result.effectiveProviderIds.length} provider(s) checked)\n`,
  );
  return 0;
}

// Entry-point check: compare realpaths, not raw strings (#23872, the
// #4694 sibling pattern). process.argv[1] keeps the path as invoked,
// so through any symlink the raw compare never matched and the guard
// exited 0 without checking anything.
const isMain = (() => {
  try {
    if (!process.argv[1]) return false;
    return fs.realpathSync(process.argv[1]) === fs.realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
})();
if (isMain) {
  run().then((code) => {
    process.exitCode = code;
  }).catch((error) => {
    process.stderr.write(`opencode-provider-switchboard: ERROR: ${error instanceof Error ? error.message : String(error)}\n`);
    process.exitCode = error instanceof ProviderProbeError ? 3 : 2;
  });
}
