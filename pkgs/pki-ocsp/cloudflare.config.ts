import { bindings, defineConfig, triggers } from "cf/config";
import * as entrypoint from "./src/index.js" with { type: "cf-worker" };

// pki-ocsp deployment source of truth for the cf CLI. No secrets: the
// Worker holds no signing key and only reads pre-signed responses from
// R2. Routes are triggers, not version content: they are declared in
// wrangler.toml (applied by `cf workers triggers deploy`) and in
// infra/cloudflare/pki.tf (cloudflare_workers_route).
export default defineConfig({
  worker: {
    name: "pki-ocsp",
    compatibilityDate: "2025-09-15",
    workersDev: false,
    observability: { enabled: true },
    entrypoint,
    triggers: [
      triggers.fetch({ pattern: "pki.developing.today/ocsp" }),
      triggers.fetch({ pattern: "pki.developing.today/ocsp/*" }),
      triggers.fetch({ pattern: "pki.developing.today/ca/*" }),
      triggers.fetch({ pattern: "pki.developing.today/crl/*" }),
      triggers.fetch({ pattern: "pki.developing.today/roots/*" }),
      triggers.fetch({ pattern: "pki.developing.today/cross/*" }),
      triggers.fetch({ pattern: "pki.developing.today/bundles/*" }),
      triggers.fetch({ pattern: "pki.developing.today/cps" }),
      triggers.fetch({ pattern: "pki.developing.today/cps.txt" }),
      triggers.fetch({ pattern: "pki.developing.today/cps/*" }),
      triggers.fetch({ pattern: "pki.developing.today/manifest.json" }),
      triggers.fetch({ pattern: "pki.developing.today/manifest.json.sig" }),
      triggers.fetch({ pattern: "pki.developing.today/index.json" }),
    ],
    env: {
      PKI_ARTIFACTS: bindings.r2({ name: "pki-artifacts" }),
    },
  },
});
