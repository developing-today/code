// Only for provision-empty. An unrelated docs or vendor merge during the
// build cannot change the reviewed inputs to the inactive installation.
import { readFileSync } from "node:fs";

function unrelated(file) {
  if (!["added","modified","removed"].includes(file?.status) || "previous_filename" in file) return false;
  const path = file.filename;
  if (typeof path !== "string" || /(^|\/)\.\.?(\/|$)|[\x00-\x1f\\]/.test(path)) return false;
  return /^(doc\/living\/(spec-gen|id-research-triage)|pkgs\/id\/(apps|book|packages|scripts\/roc-fixtures)|pm-stack\/book)\/.+\.md$/.test(path) ||
    path === "pkgs/id/scripts/vendor_lock.json" ||
    path === "pkgs/id-explorer/src/vendored-cartridges.json";
}

function safeInstallAdvance(operation, revision, tip, comparison) {
  const sha = value => typeof value === "string" && /^[a-f0-9]{40}$/.test(value);
  // A GitHub comparison returns at most 300 changed files. Never rely on
  // a possibly truncated list or a partial page of commits.
  const {status, base_commit, merge_base_commit, ahead_by, total_commits, commits, files} = comparison;
  return operation === "provision-empty" && sha(revision) && sha(tip) && revision !== tip &&
    status === "ahead" && base_commit?.sha === revision && merge_base_commit?.sha === revision &&
    Array.isArray(commits) && commits.length === total_commits && total_commits === ahead_by &&
    commits.at(-1)?.sha === tip && Array.isArray(files) &&
    files.length > 0 && files.length < 300 && files.every(unrelated);
}

const {OPERATION, REVISION, GITHUB_SHA} = process.env;
if (GITHUB_SHA !== REVISION || !safeInstallAdvance(OPERATION, REVISION, process.argv[2],
  JSON.parse(readFileSync(0, "utf8")))) {
  console.error("Main changed outside the allowed documentation or cartridge updates. Review a fresh revision.");
  process.exit(1);
}
console.log("Verified only unrelated documentation or cartridge updates through", process.argv[2]);
