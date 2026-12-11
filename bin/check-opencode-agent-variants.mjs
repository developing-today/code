#!/usr/bin/env node
// check-opencode-agent-variants — guard for #18542: OpenCode 2 ignores
// agent-level temperature/maxTokens (sampling lives on model variants,
// selected per agent with the agent "variant" field), so the four
// sampling agents must carry their exact V1 values on a variant of
// their opencode-route model. The V1 agent fields stay in place; this
// guard fails if the variant, its selection, or either value drifts.
//
// Command line (operator script argument contract, #3352): exactly one
// optional config path and nothing else; any extra argument is a usage
// error (exit 2) raised before any file is read.

import { realpathSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseJsoncTree } from './check-opencode-metered-providers.mjs';

const DEFAULT_CONFIG = '.opencode/opencode.jsonc';

// The sampling contract, from the agents' V1 definitions in
// .opencode/opencode.jsonc. maxTokens null means the V1 agent has no
// output cap, so the variant must not invent one.
export const EXPECTED_AGENT_VARIANTS = [
  { agent: 'classifier', route: 'scout', temperature: 0, maxTokens: 256 },
  { agent: 'classifier-complex', route: 'workhorse', temperature: 0, maxTokens: 512 },
  { agent: 'reasoner', route: 'specialist', temperature: 0, maxTokens: null },
  { agent: 'coder', route: 'workhorse', temperature: 0.2, maxTokens: null },
];

function property(node, name) {
  if (node?.type !== 'object') return undefined;
  // Match JSON.parse behavior for duplicate keys: the last value wins.
  for (let i = node.properties.length - 1; i >= 0; i -= 1) {
    if (node.properties[i].key === name) return node.properties[i].value;
  }
  return undefined;
}

function scalar(node) {
  return node?.value;
}

export function inspectAgentVariants(source) {
  const { root } = parseJsoncTree(source);
  const issues = [];
  // The canonical key is the v2 "agents"; accept the v1 "agent" spelling
  // so the guard still reads a not-yet-normalised copy of the config.
  const agents = property(root, 'agents') ?? property(root, 'agent');
  // Route models live in experimental.model_routes (the metered-provider
  // guard accepts a top-level model_routes spelling too; mirror that).
  const routeModels =
    property(property(root, 'experimental'), 'model_routes') ??
    property(root, 'model_routes');

  for (const expected of EXPECTED_AGENT_VARIANTS) {
    const label = `agent "${expected.agent}"`;
    const agentNode = property(agents, expected.agent);
    if (!agentNode) {
      issues.push(`${label} is missing from the config`);
      continue;
    }
    const model = scalar(property(agentNode, 'model'));
    if (model !== `opencode-route/${expected.route}`) {
      issues.push(
        `${label} model is ${JSON.stringify(model)}, expected "opencode-route/${expected.route}"`,
      );
    }
    if (scalar(property(agentNode, 'variant')) !== expected.agent) {
      issues.push(
        `${label} does not select its sampling variant: expected "variant": "${expected.agent}"`,
      );
    }
    // The V1 fields stay the source of the values; drift here means the
    // variant table below no longer mirrors V1 behavior.
    if (scalar(property(agentNode, 'temperature')) !== expected.temperature) {
      issues.push(
        `${label} V1 temperature is ${JSON.stringify(scalar(property(agentNode, 'temperature')))}, expected ${expected.temperature}`,
      );
    }
    const v1Max = property(agentNode, 'maxTokens');
    if (expected.maxTokens === null) {
      if (v1Max !== undefined) {
        issues.push(`${label} gained a V1 maxTokens cap; update the #18542 variant contract deliberately`);
      }
    } else if (scalar(v1Max) !== expected.maxTokens) {
      issues.push(
        `${label} V1 maxTokens is ${JSON.stringify(scalar(v1Max))}, expected ${expected.maxTokens}`,
      );
    }

    const routeNode = property(routeModels, expected.route);
    if (!routeNode) {
      issues.push(`route model "opencode-route/${expected.route}" is missing`);
      continue;
    }
    const variantNode = property(property(routeNode, 'variants'), expected.agent);
    if (!variantNode) {
      issues.push(
        `route model "opencode-route/${expected.route}" has no "${expected.agent}" variant for OpenCode 2 sampling`,
      );
      continue;
    }
    const options = property(variantNode, 'options');
    if (scalar(property(options, 'temperature')) !== expected.temperature) {
      issues.push(
        `variant "${expected.agent}" on "opencode-route/${expected.route}" temperature is ${JSON.stringify(scalar(property(options, 'temperature')))}, expected ${expected.temperature}`,
      );
    }
    const variantMax = property(options, 'maxTokens');
    if (expected.maxTokens === null) {
      if (variantMax !== undefined) {
        issues.push(
          `variant "${expected.agent}" on "opencode-route/${expected.route}" sets maxTokens but the V1 agent has no cap`,
        );
      }
    } else if (scalar(variantMax) !== expected.maxTokens) {
      issues.push(
        `variant "${expected.agent}" on "opencode-route/${expected.route}" maxTokens is ${JSON.stringify(scalar(variantMax))}, expected ${expected.maxTokens}`,
      );
    }
  }
  return { issues };
}

export function checkAgentVariants(source) {
  return inspectAgentVariants(source).issues;
}

async function main() {
  // Exactly one optional config path: anything beyond it is a usage
  // error, raised before any file is read (same rule as the sibling
  // check-opencode-*.mjs guards, #7751).
  const args = process.argv.slice(2);
  if (args.length > 1) {
    console.error(
      `Agent-variant config guard: unexpected extra argument '${args[1]}' — expected at most one config path`,
    );
    process.exitCode = 2;
    return;
  }
  const configPath = resolve(args[0] ?? DEFAULT_CONFIG);
  const source = await readFile(configPath, 'utf8');
  const issues = checkAgentVariants(source);
  if (issues.length) {
    console.error(`Agent-variant config guard failed for ${configPath}:`);
    for (const issue of issues) console.error(`- ${issue}`);
    process.exitCode = 1;
    return;
  }
  console.log(`Agent-variant config guard passed: ${configPath}`);
}

// Entry-point check: compare realpaths, not the raw strings (#4694;
// same pattern as the sibling guards).
const isMain = (() => {
  try {
    if (!process.argv[1]) return false;
    return realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
})();

if (isMain) {
  await main();
}
