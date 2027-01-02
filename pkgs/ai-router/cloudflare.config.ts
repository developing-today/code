import { bindings, defineConfig, triggers } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// ai-router deployment source of truth for the cf versions flow.
// Secret VALUES are never here. Each secret is declared as
// bindings.secret() so a version upload inherits the existing
// secret_text binding instead of dropping it; values are set out of
// band (fleet secrets by name / cf workers secrets).
export default defineConfig({
  worker: {
    name: "ai-router",
    compatibilityDate: "2025-09-15",
    entrypoint,
    env: {
      AI: bindings.ai(),
      METER: bindings.kv({ id: "4a2e799ffaa34a25a74192a2ae4286e0" }),
      SERVICE_BASE: bindings.text("https://atlas-search.security.cab"),
      DAILY_CAP_USD: bindings.text("1"),
      VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown"),
      GEMINI_ENABLED: bindings.text("0"),
      ACCESS_CLIENT_ID: bindings.secret(),
      ACCESS_CLIENT_SECRET: bindings.secret(),
      AI_ROUTER_TOKENS: bindings.secret(),
      AI_ROUTER_TOKENS_EXTRA: bindings.secret(),
      ANTHROPIC_API_KEY: bindings.secret(),
      CF_ACCOUNT_ID: bindings.secret(),
      CF_API_TOKEN: bindings.secret(),
      COHERE_API_KEY: bindings.secret(),
      GEMINI_API_KEY: bindings.secret(),
      GROQ_API_KEY: bindings.secret(),
      MISTRAL_API_KEY: bindings.secret(),
      OPENAI_API_KEY: bindings.secret(),
      OPENCODE_API_KEYS: bindings.secret(),
      SERVICE_TOKEN: bindings.secret(),
      TURSO_ATLAS_TOKEN: bindings.secret(),
      TURSO_CONTENT_TOKEN: bindings.secret(),
      PM_LIVE: bindings.worker({ worker: "pm-service", exportName: "LiveEventsEntrypoint" }),
    },
    triggers: [triggers.scheduled({ schedule: "*/5 * * * *" }), triggers.scheduled({ schedule: "7 * * * *" })],
  },
});
