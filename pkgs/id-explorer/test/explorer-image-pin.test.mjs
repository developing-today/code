import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { pinExplorerImage } from "../deploy.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));
const workflow = readFileSync(join(root, "../../.github/workflows/id-explorer-deploy.yml"), "utf8");
const template = readFileSync(join(root, "wrangler.jsonc"), "utf8");
const config = JSON.parse(template.replace(/^[ \t]*\/\/.*$/gm, ""));
const account = config.containers[0].image.split("/")[1];
const digest = "sha256:" + "a".repeat(64);

test("image attestation and guarded Worker use the same single receipt from this push", t => {
  const image = workflow.split("\n  image:\n")[1].split("\n  browser-modules:\n")[0];
  const deploy = workflow.split("\n  deploy:\n")[1].split("\n  android:\n")[0];
  assert.ok(image.includes("image-digest: ${{ steps.push.outputs.digest }}"));
  assert.ok(image.includes("subject-digest: ${{ steps.push.outputs.digest }}"));
  assert.ok(deploy.includes("EXPLORER_IMAGE_DIGEST: ${{ needs.image.outputs.image-digest }}\n        run: node deploy.mjs --json"));
  assert.ok(deploy.includes("if: steps.current.outputs.publish == 'true'"));
  const push = image.split("        id: push\n")[1].split("\n      - name:")[0];
  assert.match(push, /set -euo pipefail/);
  const shell = push.slice(push.indexOf('          receipt="'));
  assert.match(shell, /docker push "\$image" \| tee "\$receipt"/);
  const temp = mkdtempSync(join(tmpdir(), "explorer-push-"));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  const output = join(temp, "out");
  const receipt = "v1: digest: " + digest + " size: 867";
  for (const [response, exit, accepted] of [
    ["unrelated layer\n" + receipt, 0, true], [receipt, 1, false], ["", 0, false],
    [receipt + "\n" + receipt, 0, false], [receipt.replace("v1:", "other:"), 0, false],
    [receipt.replace(digest, digest.slice(1)), 0, false], [receipt.replace(digest, "sha256:" + "0".repeat(64)), 0, false],
  ]) {
    writeFileSync(output, "");
    const result = spawnSync("bash", ["-c", [
      "set -euo pipefail",
      'docker() { [[ "$1" == push && "$2" == "$image" ]] || return 8; echo "$RECEIPT"; return "$EXIT"; }',
      shell,
    ].join("\n")], {
      encoding: "utf8",
      env: {
        PATH: process.env.PATH, RUNNER_TEMP: temp, GITHUB_OUTPUT: output,
        IMAGE_TAG: "v1", CLOUDFLARE_ACCOUNT_ID: account, image: config.containers[0].image,
        RECEIPT: response, EXIT: String(exit),
      },
    });
    assert.equal(result.status === 0, accepted, result.stderr);
    const outputs = readFileSync(output, "utf8");
    if (accepted) assert.equal(outputs, `name=registry.cloudflare.com/${account}/id-explorer\ndigest=${digest}\n`);
    else assert.equal(outputs, "");
  }
});

test("pin only the Explorer container and preserve every binding and relative path", () => {
  const expected = structuredClone(config);
  expected.containers[0].image = `registry.cloudflare.com/${account}/id-explorer@${digest}`;
  assert.deepEqual(JSON.parse(pinExplorerImage(template, account, digest)), expected);
  for (const value of [undefined, "", digest + "\n", digest + "c", digest.toUpperCase(), "sha256:" + "0".repeat(64)]) {
    assert.throws(() => pinExplorerImage(template, account, value));
  }
  for (const value of [undefined, "", "f".repeat(32), account + "/other"]) {
    assert.throws(() => pinExplorerImage(template, value, digest));
  }
  for (const change of [
    { name: "id-launchpad" }, { containers: [] }, { containers: [...config.containers, ...config.containers] },
    { containers: [{ ...config.containers[0], class_name: "Launchpad" }] },
    { containers: [{ ...config.containers[0], image: "registry.example.test/id-explorer:v1" }] },
  ]) {
    assert.throws(() => pinExplorerImage(JSON.stringify({ ...config, ...change }), account, digest));
  }
});

test("real CI release requires a digest and removes its sibling config even on Wrangler failure", t => {
  const dir = mkdtempSync(join(root, ".release-image-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const name of ["deploy.mjs", "wrangler.jsonc"]) copyFileSync(join(root, name), join(dir, name));
  writeFileSync(join(dir, "wrangler"), `#!/usr/bin/env node
import { copyFileSync } from "node:fs";
const index = process.argv.indexOf("--config");
if (index < 2 || process.argv.includes("--dry-run")) process.exit(6);
copyFileSync(process.argv[index + 1], process.env.CAPTURE);
process.exit(Number(process.env.EXIT));
`, { mode: 0o755 });
  for (const [pin, exit] of [[undefined, 0], ["", 0], [digest, 1], [digest, 0]]) {
    const capture = join(dir, "captured.json");
    rmSync(capture, { force: true });
    const result = spawnSync(process.execPath, [join(dir, "deploy.mjs"), "--json"], {
      cwd: dir, encoding: "utf8",
      env: {
        PATH: dir + delimiter + process.env.PATH, GITHUB_ACTIONS: "true", ACCESS_AUD_OVERRIDE: "test",
        CLOUDFLARE_ACCOUNT_ID: account, CAPTURE: capture, EXIT: String(exit),
        ...(pin !== undefined ? { EXPLORER_IMAGE_DIGEST: pin } : {}),
      },
    });
    assert.equal(result.status === 0, pin === digest && exit === 0, result.stderr);
    assert.equal(existsSync(capture), pin === digest);
    if (pin) assert.equal(readFileSync(capture, "utf8"), pinExplorerImage(template, account, digest));
    assert.equal(readFileSync(join(dir, "wrangler.jsonc"), "utf8"), template);
    assert.deepEqual(readdirSync(dir).filter(name => name.startsWith(".wrangler-release-")), []);
  }
});
