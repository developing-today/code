import { spawnSync } from "node:child_process";
import { testFiles } from "./test-files.mjs";

// npm runs package scripts at the package root. Pass each path as its
// own argument so shell metacharacters and spaces stay literal.
const result = spawnSync(
  process.execPath,
  ["--experimental-transform-types", "--test", ...testFiles(process.cwd())],
  { stdio: "inherit" },
);
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
