import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtemp, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { checkAgentVariants, inspectAgentVariants } from './check-opencode-agent-variants.mjs';

const guardPath = fileURLToPath(new URL('./check-opencode-agent-variants.mjs', import.meta.url));

const cleanConfig = `{
  // Comment punctuation is not syntax: https://example.invalid/a//b
  "provider": {
    "opencode-route": {
      "models": {
        "scout": {
          "name": "Scout",
          "variants": {
            "classifier": { "options": { "temperature": 0, "maxTokens": 256 } }
          },
          "targets": ["opencode-route/beam-plan"]
        },
        "workhorse": {
          "name": "Workhorse",
          "variants": {
            "classifier-complex": { "options": { "temperature": 0, "maxTokens": 512 } },
            "coder": { "options": { "temperature": 0.2 } }
          },
          "targets": ["opencode-route/specialist"]
        },
        "specialist": {
          "name": "Specialist",
          "variants": {
            "reasoner": { "options": { "temperature": 0 } }
          },
          "targets": ["openai-plan/gpt-6"]
        }
      }
    }
  },
  "agents": {
    "classifier": {
      "model": "opencode-route/scout",
      "variant": "classifier",
      "temperature": 0,
      "maxTokens": 256
    },
    "classifier-complex": {
      "model": "opencode-route/workhorse",
      "variant": "classifier-complex",
      "temperature": 0,
      "maxTokens": 512
    },
    "reasoner": {
      "model": "opencode-route/specialist",
      "variant": "reasoner",
      "temperature": 0
    },
    "coder": {
      "model": "opencode-route/workhorse",
      "variant": "coder",
      "temperature": 0.2
    }
  }
}`;

test('accepts the mirrored V1/V2 sampling contract', () => {
  assert.deepEqual(checkAgentVariants(cleanConfig), []);
  assert.deepEqual(inspectAgentVariants(cleanConfig).issues, []);
});

test('fails when an agent does not select its variant', () => {
  const broken = cleanConfig.replace('"variant": "coder",\n', '');
  const issues = checkAgentVariants(broken);
  assert.ok(issues.some((issue) => issue.includes('"coder"') && issue.includes('variant')));
});

test('fails when a route model loses the variant', () => {
  const broken = cleanConfig.replace(
    '"reasoner": { "options": { "temperature": 0 } }',
    '"other": { "options": { "temperature": 0 } }',
  );
  const issues = checkAgentVariants(broken);
  assert.ok(issues.some((issue) => issue.includes('"reasoner"') && issue.includes('specialist')));
});

test('fails when the variant temperature drifts from the V1 value', () => {
  const broken = cleanConfig.replace(
    '"classifier": { "options": { "temperature": 0, "maxTokens": 256 } }',
    '"classifier": { "options": { "temperature": 0.7, "maxTokens": 256 } }',
  );
  const issues = checkAgentVariants(broken);
  assert.ok(issues.some((issue) => issue.includes('"classifier"') && issue.includes('temperature')));
});

test('fails when a variant invents a cap the V1 agent does not have', () => {
  const broken = cleanConfig.replace(
    '"coder": { "options": { "temperature": 0.2 } }',
    '"coder": { "options": { "temperature": 0.2, "maxTokens": 1024 } }',
  );
  const issues = checkAgentVariants(broken);
  assert.ok(issues.some((issue) => issue.includes('"coder"') && issue.includes('maxTokens')));
});

test('fails when the V1 agent values drift from the contract', () => {
  const broken = cleanConfig.replace(
    '"variant": "classifier",\n      "temperature": 0,',
    '"variant": "classifier",\n      "temperature": 0.5,',
  );
  const issues = checkAgentVariants(broken);
  assert.ok(issues.some((issue) => issue.includes('"classifier"') && issue.includes('V1 temperature')));
});

function runGuard(args) {
  return new Promise((resolveRun) => {
    execFile(process.execPath, [guardPath, ...args], (error, stdout, stderr) => {
      resolveRun({ code: error?.code ?? 0, stdout, stderr });
    });
  });
}

test('CLI rejects extra arguments with a usage error before reading files', async () => {
  const result = await runGuard(['one.jsonc', 'two.jsonc']);
  assert.equal(result.code, 2);
  assert.match(result.stderr, /unexpected extra argument 'two\.jsonc'/);
});

test('CLI passes on a clean config file', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'agent-variants-guard-'));
  const configPath = join(dir, 'opencode.jsonc');
  await writeFile(configPath, cleanConfig);
  const result = await runGuard([configPath]);
  assert.equal(result.code, 0);
  assert.match(result.stdout, /guard passed/);
});
