import { bindings, defineConfig, exports, triggers } from "cf/config";
import * as entrypoint from "../src/mail/worker.mjs" with { type: "cf-worker" };

import { env } from "node:process";

// Only the protected mail workflow builds the active configuration.
// The two literal recipient rules are reconciled separately. This Worker
// owns no DNS, account-wide defaults, catch-all, or public fetch routes.
const mode = env.ID_MAIL_MODE ?? "off";
if (mode !== "off" && mode !== "read-only-v1") throw Error("Invalid mail mode");
const active = mode === "read-only-v1";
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
    triggers: active ? [triggers.scheduled({ schedule: "*/2 * * * *" })] : [],
    exports: {
      Mailbox: exports.durableObject({ storage: "sqlite" }),
    },
    env: {
      MAILBOXES: bindings.durableObject({ worker: name, exportName: "Mailbox" }),
      CATALOG: bindings.durableObject({ worker: "id-launchpad", exportName: "PublicLaunchpad" }),
      ORIGINALS: bindings.r2({ name: "id-mail-intake-originals" }),
      RECOVERY: bindings.r2({ name: "id-mail-intake-recovery" }),
      MAIL_ENABLED: bindings.text(mode),
      MAIL_POLICY: bindings.secret(),
      MAIL_TODAY: bindings.secret(),
      MAIL_COM: bindings.secret(),
      MAIL_RECEIPT_TOKEN: bindings.secret(),
      MAIL_REVIEW_ACTORS: bindings.secret(),
    },
  },
});
