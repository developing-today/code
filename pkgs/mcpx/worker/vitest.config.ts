import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

// The Worker handler uses only the standard Fetch API plus env bindings,
// so the proxy contract is tested in a plain Node environment with the
// bridge fetch stubbed; no Workers pool is needed for these tests.
export default defineConfig({
  resolve: {
    alias: {
      "cloudflare:workers": resolve(dirname(fileURLToPath(import.meta.url)), "test/cloudflare-workers-mock.ts"),
    },
  },
  test: {
    environment: "node",
    include: ["test/**/*.test.ts"],
  },
});
