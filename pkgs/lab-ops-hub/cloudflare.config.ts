import { bindings, defineConfig, defineContainer, exports } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// Lab Ops Hub — deployment configuration for the repository-pinned
// cf CLI, mirroring wrangler.jsonc (kept for local dev and the
// package's db:init scripts). Triggers are not version content and
// are not restated here: the queue consumer and the daily cron are
// already deployed, and cf applies trigger changes separately
// (`cf workers triggers deploy`). Static assets are deliberately
// NOT restated either: cf's config validator rejects an assets
// `directory` key while its wrangler build bridge requires one, so
// the bridge keeps reading the assets declaration (./public,
// run_worker_first /api/*) from wrangler.jsonc — probe-verified
// 2026-12-28 (#35124): a candidate uploaded from this config serves
// `/` byte-identically to the serving version, with a binding set
// identical to serving.
const crawlerContainer = defineContainer({
  name: "CrawlerContainerV2",
  image: {
    reference:
      "registry.cloudflare.com/234b866b99ce2b142d7963d8d139cbfa/lab-ops-hub-crawlercontainer:v5",
  },
  instanceType: "lite",
  maxInstances: 2,
});

export default defineConfig({
  containers: [crawlerContainer],
  worker: {
    name: "lab-ops-hub",
    compatibilityDate: "2025-09-01",
    compatibilityFlags: ["nodejs_compat"],
    observability: { enabled: true },
    entrypoint,
    exports: {
      // Migrations: v1 created LiveRoom (+ the retired
      // CrawlerContainer), v2 added CrawlerContainerV2 — all
      // sqlite, retained as-is. CrawlerContainer has no binding
      // and no callers, but it stays declared: a candidate whose
      // Durable Object configuration drops a class cannot be
      // staged next to the serving version (API 100405, seen on
      // the first cf release attempt) — retiring the class is a
      // migration of its own, not part of this conversion.
      LiveRoom: exports.durableObject({ storage: "sqlite" }),
      CrawlerContainer: exports.durableObject({ storage: "sqlite" }),
      CrawlerContainerV2: exports.durableObject({
        storage: "sqlite",
        container: crawlerContainer,
      }),
    },
    env: {
      // The deployed commit the /version route names (#15793); cf
      // has no --var, so the config stamps it from the environment
      // at upload time (the fleet pattern).
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      DB: bindings.d1({
        id: "3115e67f-150e-4ee8-8b11-216127901ae8",
        name: "labops-db",
      }),
      FILES: bindings.r2({ name: "labops-files" }),
      CACHE: bindings.kv({ id: "ac69d54d9e3f455d99a940b3fced4b76" }),
      JOBS: bindings.queue({ name: "labops-jobs" }),
      LIVE: bindings.durableObject({
        worker: "lab-ops-hub",
        exportName: "LiveRoom",
      }),
      CRAWLER: bindings.durableObject({
        worker: "lab-ops-hub",
        exportName: "CrawlerContainerV2",
      }),
      AI: bindings.ai(),
    },
  },
});
