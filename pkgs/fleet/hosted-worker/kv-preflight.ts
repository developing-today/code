// Repeatable KV binding preflight (#19872): reads the four fleet-kv
// settings from this process's environment — export them from the
// target environment's configuration first (a non-production
// wrangler env, a CI job, or a shell holding the deployment's vars
// and secrets) — prints the assessment as JSON, and exits 1 when
// the bindings are not ready. The output never contains a
// configured value (see src/kv-preflight.ts), so it is safe to
// paste into an issue or a deploy log.
//
//   npm run kv-preflight
//   # or: node --experimental-transform-types kv-preflight.ts

import { assessKvBindings } from "./src/kv-preflight.ts";

const assessment = assessKvBindings(process.env);
console.log(JSON.stringify(assessment, null, 2));
if (!assessment.ready) process.exit(1);
