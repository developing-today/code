// In the ephemeral deploy checkout only. Keep ordinary deploys independent
// of both a public Worker and any Cloudflare R2 provisioning.
import { readFileSync, writeFileSync } from "node:fs";

const file = "wrangler.jsonc";
const explorer = JSON.parse(readFileSync(file, "utf8").replace(/^\s*\/\/.*$/gm, ""));
const community = JSON.parse(readFileSync("wrangler.launchpad.jsonc", "utf8"));
explorer.r2_buckets = community.r2_buckets;
explorer.durable_objects.bindings.push({
  name: "COMMUNITY",
  script_name: community.name,
  class_name: community.durable_objects.bindings.find(x => x.name === "STORE").class_name,
});
writeFileSync(file, JSON.stringify(explorer, null, 2) + "\n");
