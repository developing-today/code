// Keep the deploy and nightly gates in sync with test/ (#32027).
import { readdirSync } from "node:fs";
import { join } from "node:path";

export function testFiles(root) {
  const files = readdirSync(join(root, "test"), { withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name.endsWith(".test.ts"))
    .map((entry) => "test/" + entry.name)
    .sort();
  if (files.length === 0) throw new Error("No test/*.test.ts files found");
  return files;
}
