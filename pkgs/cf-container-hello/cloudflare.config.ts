import { bindings, defineConfig, defineContainer, exports } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// cf-container-hello — deployment configuration for the
// repository-pinned cf CLI, mirroring wrangler.jsonc (kept for
// local dev). The container applications link to their Durable
// Object classes through the exports' container option; the images
// are the already-published registry references.
const helloContainer = defineContainer({
  name: "HelloContainer",
  image: {
    reference:
      "registry.cloudflare.com/234b866b99ce2b142d7963d8d139cbfa/hello-world:v1",
  },
  maxInstances: 2,
});
const crawlerProbe = defineContainer({
  name: "CrawlerProbe",
  image: {
    reference:
      "registry.cloudflare.com/234b866b99ce2b142d7963d8d139cbfa/lab-ops-hub-crawlercontainer:v5",
  },
  maxInstances: 1,
});
const helloLite = defineContainer({
  name: "HelloLite",
  image: {
    reference:
      "registry.cloudflare.com/234b866b99ce2b142d7963d8d139cbfa/hello-world:v1",
  },
  instanceType: "lite",
  maxInstances: 1,
});

export default defineConfig({
  containers: [helloContainer, crawlerProbe, helloLite],
  worker: {
    name: "cf-container-hello",
    compatibilityDate: "2026-10-01",
    observability: { enabled: true },
    entrypoint,
    exports: {
      // Existing migrations: v1 created HelloContainer, v2 added
      // CrawlerProbe + HelloLite — all sqlite, retained as-is.
      HelloContainer: exports.durableObject({
        storage: "sqlite",
        container: helloContainer,
      }),
      CrawlerProbe: exports.durableObject({
        storage: "sqlite",
        container: crawlerProbe,
      }),
      HelloLite: exports.durableObject({
        storage: "sqlite",
        container: helloLite,
      }),
    },
    env: {
      // The deployed commit the /version route names (#15793); cf
      // has no --var, so the config stamps it from the environment
      // at upload time (the fleet pattern).
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      HELLO_CONTAINER: bindings.durableObject({
        worker: "cf-container-hello",
        exportName: "HelloContainer",
      }),
      CRAWLER_PROBE: bindings.durableObject({
        worker: "cf-container-hello",
        exportName: "CrawlerProbe",
      }),
      HELLO_LITE: bindings.durableObject({
        worker: "cf-container-hello",
        exportName: "HelloLite",
      }),
    },
  },
});
