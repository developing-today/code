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
  prototype`), C0/DEL/C1 control characters (`[\u0000-\u001F\u007F-\u009F]`),
missing `defaultVariant`, mismatched variant value types, invalid rollout
percentages (`< 0`, `> 100`, `NaN`, sum `> 100`or`<= 0`), oversized `"in"`
lists (`MAX_IN_VALUES = 1024`), and duplicate rules.
- **`src/evaluator.ts`** — Deterministic, fail-safe `evaluateFlag` and
  `evaluateBulk` returning OFREP-compliant results (`STATIC`, `DISABLED`,
  `TARGETING_MATCH`, `SPLIT`, `DEFAULT`, `ERROR`). Never throws on missing flags
  or bad evaluation contexts. `store.getFlag()` returns a defensive clone so
  callers cannot mutate internal flag definitions.
- **`src/ofrep.ts`** — Pure Web-standard `handleOfrepRequest(request, store, options)`
  implementing:
  - `POST /ofrep/v1/evaluate/flags/{key}` (200 / 400 / 404 / 405 / 413)
  - `POST /ofrep/v1/evaluate/flags` (bulk evaluation + RFC 9110 `ETag` / `If-None-Match` → `304`, case-sensitive `W/`, standalone `*`)
  - Safe URL decoding (rejects malformed `%` sequences, `%2F`, `%5C`, `%00`, `/`, `..`, control chars)
  - Streaming byte-limited request body reading (default 64 KiB) and iterative JSON depth cap (`MAX_JSON_DEPTH = 32`)
- **`src/otel.ts`** — OpenTelemetry semantic-convention `feature_flag.evaluation`
  event formatter emitting strictly allowlisted attributes
  (`feature_flag.key`, `feature_flag.provider.name`, `feature_flag.variant`,
  `feature_flag.result.reason`, `feature_flag.context.id`,
  `feature_flag.error.type`). Never dumps arbitrary context attributes or PII.
  By default, `hashContextId` is `true`, pseudonymizing `targetingKey` as
  `sha256:<full-64-hex-digest>` (unsalted SHA-256 — prevents accidental raw PII
  emission, though not resistant to offline dictionary lookup on low-entropy
  inputs like emails; pass `hashContextId: false` only when explicitly opting
  out). Control characters are stripped from emitted flag keys and variants even
  when `evaluateFlag` is called directly.

## Deterministic Rollout Bucketing

Percentage rollouts compute a bucket in `[0, 100)` from the top 32 bits of a
pure synchronous FIPS 180-4 SHA-256 digest of length-prefixed UTF-8 segments
(`"${byteLen(flagKey)}:${flagKey}${byteLen(salt)}:${salt}${byteLen(subject)}:${subject}"`):

```text
bucket = (uint32be(sha256(utf8(lengthPrefixed(flagKey, salt, subject)))[0..4]) / 2^32) * 100
```

Length prefixing prevents delimiter-collision ambiguity (e.g.
`("demo", "a", "b:c")` vs `("demo", "a:b", "c")`). This avoids `Math.random()`,
has zero runtime-specific API dependencies, and distributes sequential
identifiers (e.g. `user-0`, `user-1`, …) uniformly.

## Cloudflare Workers Usage

```ts
import { createFlagStore, handleOfrepRequest } from "./src/index.ts";
import flagsConfig from "./flags.json" with { type: "json" };

const store = createFlagStore(flagsConfig);

export default {
  fetch(request: Request): Promise<Response> {
    return handleOfrepRequest(request, store, {
      providerName: "developing-today-ofrep",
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

## Scheduled verification & fleet registry

- **Scheduled CI workflows:** For scheduled `pkgs/fleet` verification, see [`.github/workflows/fleet-rust-tests.yml`](../../../.github/workflows/fleet-rust-tests.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, `60 min` timeout) and [`.github/workflows/fleet-docs.yml`](../../../.github/workflows/fleet-docs.yml) (`push` to `main` + `17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, `30 min` timeout).
- **Fleet schedule registry:** Indexed under Surface 4 (GitHub Actions) and Surface 7 (Cloudflare Worker cron triggers) in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
