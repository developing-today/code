import { bindings, defineConfig, exports } from "cf/config";
import * as entrypoint from "../src/mail/worker.mjs" with { type: "cf-worker" };

// Private importer only. Neither the public Launchpad deployment nor this
// configuration installs a schedule. See README.md before provisioning.
const name = "id-mail-intake";
export default defineConfig({
  worker: {
    name,
    compatibilityDate: "2026-10-01",
    compatibilityFlags: ["nodejs_compat"],
    entrypoint,
    workersDev: false,
    previewUrls: false,
    domains: [],
    triggers: [],
    exports: {
      Mailbox: exports.durableObject({ storage: "sqlite" }),
    },
    env: {
      MAILBOXES: bindings.durableObject({ worker: name, exportName: "Mailbox" }),
      CATALOG: bindings.durableObject({ worker: "id-launchpad", exportName: "PublicLaunchpad" }),
      ORIGINALS: bindings.r2({ name: "id-mail-intake-originals" }),
      RECOVERY: bindings.r2({ name: "id-mail-intake-recovery" }),
      MAIL_ENABLED: bindings.text("off"),
      MAIL_POLICY: bindings.secret(),
      MAIL_TODAY: bindings.secret(),
      MAIL_COM: bindings.secret(),
      MAIL_RECEIPT_TOKEN: bindings.secret(),
      MAIL_REVIEW_ACTORS: bindings.secret(),
    },
  },
});
