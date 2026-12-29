import { bindings, defineConfig } from "cf/config";

// d1-gateway Worker — deployment source of truth for the cf versions
// flow (see deploy.sh). Generated with `cf migrate` from wrangler.jsonc
// under the wrangler ban (#35124) and finished by hand; wrangler.jsonc
// remains in the tree as the migration record — keep the two in step
// if bindings ever change. TOKEN_SHA256 is a JSON var (the Worker's
// http.js accepts either the object or its JSON string form).
export default defineConfig({
  worker: {
    name: "d1-gateway",
    compatibilityDate: "2026-10-25",
    entrypoint: "src/index.js",
    workersDev: true,
    // Run near the databases (all in ENAM), not near each caller.
    placement: { mode: "smart" },
    limits: { cpuMs: 300000 },
    observability: { enabled: true },
    env: {
      // The deployed commit the /version route names (#15793): this
      // config runs at build time in the cf versions flow; hand it
      // GITHUB_SHA and each uploaded version names the commit it was
      // built from; a build without it answers "unknown", honestly.
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      TOKEN_SHA256: bindings.json({
        "fleet-queue": ["10ba834aa8e606a67b86ba8185ae780d23b67dc1864cdf8e6bc8892008529082"],
        "fleet-platform": ["61caea8c989f063dd664893acb366be790b398fc01ab027e6f62c5ea591a0df0"],
        "fleet-dispatch-jobs": ["b4c44dcda0d8a1334c30659ed430f795accecdd95ad3d6262bd9763c5acf1040"],
        "fleet-mirror": [
          "2ed358bd75577c6313db740b9fa0bf9ff58b133fb0967ce909a6a7c0aa03dfa6",
          "6320fec2c879a8328a50ac851494bbee3f606cf73d7b20259dc7915263278623",
        ],
        "voice-line-ledger": ["c6984e3fc450b00230d8d0f97bcc8ee6b9b6646924dff924ebbf753fe9244a03"],
        "bedside-and-away": [],
      }),
      DB_FLEET_QUEUE: bindings.d1({ name: "fleet-queue", id: "c17186b0-e27f-4b0b-9429-54c1ecf2f4fb" }),
      DB_FLEET_PLATFORM: bindings.d1({ name: "fleet-platform", id: "57d15925-b0b8-4466-a92c-c200a6af4c45" }),
      DB_FLEET_DISPATCH_JOBS: bindings.d1({
        name: "fleet-dispatch-jobs",
        id: "0beba01a-cb88-45eb-b0f6-7d69e961d04f",
      }),
      DB_FLEET_MIRROR: bindings.d1({ name: "fleet-mirror", id: "e663388d-b856-4cf5-b8a8-bae8bf097174" }),
      DB_VOICE_LINE_LEDGER: bindings.d1({
        name: "voice-line-ledger",
        id: "1a405524-b01e-4984-92f3-f5f45348f550",
      }),
      DB_BEDSIDE_AND_AWAY: bindings.d1({
        name: "bedside-and-away",
        id: "21294d74-7449-44e7-9945-9bdbab1a5c84",
      }),
      CF_VERSION_METADATA: bindings.versionMetadata(),
    },
  },
});
