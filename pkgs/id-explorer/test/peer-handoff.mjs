// Optional native handoff for the staged Chromium test. Only loopback
// sockets and throwaway identities are used. No public relay or discovery.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { once } from "node:events";
import { randomBytes } from "node:crypto";
import { join } from "node:path";
import { tmpdir } from "node:os";
import assert from "node:assert/strict";
import { createInterface } from "node:readline";

export async function relayFiles(files, pin, binary) {
  const dir = mkdtempSync(join(tmpdir(), "replay-interop-"));
  const args = name => ["--store", join(dir, name), "--pin", pin];
  const call = (name, ...rest) => execFileSync(binary, [...args(name), ...rest],
    { timeout: 15000, maxBuffer: 5 * 1024 * 1024 });
  async function copy(source, destination) {
    const key = join(dir, source + ".key");
    writeFileSync(key, randomBytes(32).toString("hex"), { mode: 0o600 });
    const child = spawn(binary, [...args(source), "serve", "--listen", "127.0.0.1:0", "--key-file", key],
      { stdio: ["ignore", "pipe", "inherit"] });
    const exited = once(child, "exit");
    const output = createInterface({ input: child.stdout });
    const deadline = setTimeout(() => child.kill("SIGKILL"), 25000);
    try {
      const [line] = await Promise.race([once(output, "line"), exited]);
      const match = /^peer=([a-f0-9]{64}) sockets=.*?(127\.0\.0\.1:\d+)/.exec(line);
      assert.ok(match, "Expected listening peer and ephemeral loopback socket");
      call(destination, "pull", "--peer", match[1], "--addr", match[2], "--mirror");
    } finally {
      child.kill("SIGINT");
      await exited;
      clearTimeout(deadline);
      output.close();
    }
  }
  try {
    const ids = files.map(({ buffer }, index) => {
      const path = join(dir, index + ".json");
      writeFileSync(path, buffer);
      return call("publisher", "import", "--file", path, "--public").toString().trim();
    });
    await copy("publisher", "mirror");
    // The publishing node is offline when the reader contacts the mirror.
    await copy("mirror", "reader");
    return files.map((file, i) => {
      const buffer = call("reader", "show", "--id", ids[i]);
      assert.deepEqual(buffer, file.buffer);
      return { ...file, buffer };
    });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
