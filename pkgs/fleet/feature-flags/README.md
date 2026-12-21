# `@developing-today/feature-flags`

Standalone, zero-dependency, pure Web-standard TypeScript OFREP v1 feature-flag
evaluator, Git-backed flag schema validator, and OpenTelemetry evaluation event
formatter (`Ref #25909`).

Runs identically in Cloudflare Workers (`fetch(request, env)`) and Node.js
`>= 22.13` (`node --experimental-strip-types`) with **zero** `node:*` runtime
imports in `src/`.

## Modules

- **`src/schema.ts`** — Strict schema validation for `boolean`, `string`,
  `number`, and `object` flags (`ENABLED`/`DISABLED`, `variants`,
  `defaultVariant`, optional `disabledVariant`, targeting rules with `eq`,
  `neq`, `in`, `startsWith`, `endsWith`, and percentage rollouts). Rejects
  malformed flag keys, prototype-pollution keys (`__proto__`, `constructor`,
  `prototype`), control characters, missing `defaultVariant`, mismatched variant
  value types, invalid rollout percentages (`< 0`, `> 100`, `NaN`, sum `> 100`
  or `<= 0`), and duplicate rules.
- **`src/evaluator.ts`** — Deterministic, fail-safe `evaluateFlag` and
  `evaluateBulk` returning OFREP-compliant results (`STATIC`, `DISABLED`,
  `TARGETING_MATCH`, `SPLIT`, `DEFAULT`, `ERROR`). Never throws on missing flags
  or bad evaluation contexts.
- **`src/ofrep.ts`** — Pure Web-standard `handleOfrepRequest(request, store, options)`
  implementing:
  - `POST /ofrep/v1/evaluate/flags/{key}` (200 / 400 / 404 / 405 / 413)
  - `POST /ofrep/v1/evaluate/flags` (bulk evaluation + `ETag` / `If-None-Match` → `304`)
  - Safe URL decoding (rejects malformed `%` sequences, `%2F`, `%5C`, `%00`, `/`, `..`, control chars)
  - Streaming byte-limited request body reading (default 64 KiB)
- **`src/otel.ts`** — OpenTelemetry semantic-convention `feature_flag.evaluation`
  event formatter emitting strictly allowlisted attributes
  (`feature_flag.key`, `feature_flag.provider.name`, `feature_flag.variant`,
  `feature_flag.result.reason`, `feature_flag.context.id`,
  `feature_flag.error.type`). Never dumps arbitrary context attributes or PII.

## Deterministic Rollout Bucketing

Percentage rollouts compute a bucket in `[0, 100)` from the top 32 bits of a
pure synchronous FIPS 180-4 SHA-256 digest of `"${flagKey}:${salt}:${subject}"`:

```text
bucket = (uint32be(sha256(utf8("${flagKey}:${salt}:${subject}"))[0..4]) / 2^32) * 100
```

This avoids `Math.random()`, has zero runtime-specific API dependencies, and
distributes sequential identifiers (e.g. `user-0`, `user-1`, …) uniformly.

## Cloudflare Workers Usage

```ts
import { createFlagStore, handleOfrepRequest } from './src/index.ts';
import flagsConfig from './flags.json' with { type: 'json' };

const store = createFlagStore(flagsConfig);

export default {
  fetch(request: Request): Promise<Response> {
    return handleOfrepRequest(request, store, {
      providerName: 'developing-today-ofrep',
      hashContextId: true,
      onEvaluate: (event) => {
        console.log(JSON.stringify(event));
      },
    });
  },
};
```

## Running Tests

```sh
node --experimental-strip-types --test test/ofrep.test.ts
```
