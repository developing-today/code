#!/usr/bin/env bun
// verify-actions-exec-apply.mjs — S5 machine-leg preflight for #14043.
//
// Command line (strict; parsed before any file reads):
//   --deployed-applier <path>  deployed actions-exec-apply.ts or bundle
//   --deployed-server <path>   deployed server.ts or bundle with applier wiring
//   --ledger-file <path>      applier ledger JSON ({version:1,records:[]})
//   --answer-id <id>           answer id whose live proof is being checked
//   --json                     emit the complete verdict as JSON
//
// Exit: 0 = deployed S4 applier is wired and answer row is applied;
//       2 = usage / unreadable or malformed artifact;
//       3 = proof gate unmet (verdict names each leg).
// This is read-only. It never contacts the broker, deploys, taps a push,
// or modifies the ledger. The phone tap remains the hands step in §7.

import { readFile } from 'node:fs/promises';
import {
  checkProofLedger,
  classifyDeployedApplier,
  proofVerdict,
} from '../src/actions-exec-apply-proof.ts';

const USAGE = 'usage: bun pm-stack/aggregator/scripts/verify-actions-exec-apply.mjs --deployed-applier <path> --deployed-server <path> --ledger-file <path> --answer-id <id> [--json]';
const VALUE_OPTIONS = new Set(['--deployed-applier', '--deployed-server', '--ledger-file', '--answer-id']);
const FLAG_OPTIONS = new Set(['--json']);

export class UsageError extends Error {}

export function parseArgs(argv) {
  const options = {};
  const flags = new Set();
  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i];
    if (FLAG_OPTIONS.has(token)) {
      if (flags.has(token)) throw new UsageError(`${token} was given more than once\n${USAGE}`);
      flags.add(token);
      continue;
    }
    if (VALUE_OPTIONS.has(token)) {
      if (Object.hasOwn(options, token)) throw new UsageError(`${token} was given more than once\n${USAGE}`);
      const value = argv[i + 1];
      if (value === undefined || value.startsWith('--')) {
        throw new UsageError(`${token} requires a value\n${USAGE}`);
      }
      options[token] = value;
      i += 1;
      continue;
    }
    throw new UsageError(`unrecognised argument: ${token}\n${USAGE}`);
  }
  for (const required of VALUE_OPTIONS) {
    if (!options[required]) throw new UsageError(`missing required argument: ${required}\n${USAGE}`);
  }
  return { options, flags };
}

async function readRequired(path, label) {
  try {
    return await readFile(path, 'utf8');
  } catch (error) {
    throw new Error(`cannot read ${label} at ${path}: ${error.message}`);
  }
}

// An absent ledger is "no rows yet" (the applier has never written one),
// not a usage error. A present but corrupt ledger is exit 2.
async function readLedger(path) {
  try {
    return { text: await readFile(path, 'utf8'), absent: false };
  } catch (error) {
    if (error.code === 'ENOENT') return { text: null, absent: true };
    throw new Error(`cannot read applier ledger at ${path}: ${error.message}`);
  }
}

export async function verify(options) {
  const [applierSource, serverSource, ledgerFile] = await Promise.all([
    readRequired(options['--deployed-applier'], 'deployed applier'),
    readRequired(options['--deployed-server'], 'deployed server'),
    readLedger(options['--ledger-file']),
  ]);
  let ledger;
  if (ledgerFile.text === null) {
    ledger = { version: 1, records: [] };
  } else {
    try {
      ledger = JSON.parse(ledgerFile.text);
    } catch (error) {
      throw new Error(`invalid applier ledger JSON: ${error.message}`);
    }
    if (!ledger || ledger.version !== 1 || !Array.isArray(ledger.records)) {
      throw new Error('invalid applier ledger: expected {version: 1, records: []}');
    }
  }
  const deployed = classifyDeployedApplier(`${applierSource}\n${serverSource}`);
  const ledgerCheck = checkProofLedger(ledger.records, options['--answer-id'], { absent: ledgerFile.absent });
  return proofVerdict({ deployed, ledger: ledgerCheck, answerId: options['--answer-id'] });
}

async function main(argv) {
  let parsed;
  try {
    parsed = parseArgs(argv);
  } catch (error) {
    console.error(error.message);
    return 2;
  }
  try {
    const verdict = await verify(parsed.options);
    if (parsed.flags.has('--json')) {
      console.log(JSON.stringify(verdict, null, 2));
    } else {
      console.log(`S5 machine-leg readiness: ${verdict.ready ? 'READY' : 'NOT READY'}`);
      console.log(`deployed applier: ${verdict.deployed.status}`);
      if (verdict.deployed.missingMarkers.length) {
        console.log(`  missing: ${verdict.deployed.missingMarkers.join(', ')}`);
      }
      console.log(`answer ${verdict.ledger.answerId}: ${verdict.ledger.row?.state ?? 'no row'}`);
      if (verdict.ledger.reason) console.log(`  ${verdict.ledger.reason}`);
      if (verdict.unmet.length) console.log(`unmet legs: ${verdict.unmet.join(', ')}`);
      else console.log('Both machine legs are ready; the live extension request and phone tap are still required.');
    }
    return verdict.exitCode;
  } catch (error) {
    console.error(error.message);
    return 2;
  }
}

if (import.meta.main) process.exitCode = await main(process.argv.slice(2));
