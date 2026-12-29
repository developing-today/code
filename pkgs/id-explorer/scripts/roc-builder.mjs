// Internal Linux builder. This file is deliberately outside the public Worker.
// The caller supplies a trusted service configuration, never an uploaded plan.
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";
import { admitRocBuild, buildStatement, lookupRocBuild, prepareRocBuild } from "../src/roc-build.mjs";

const supervisor = fileURLToPath(new URL("./roc-supervisor.py", import.meta.url));
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const utf8 = new TextEncoder();

function launch(program, compiler, recipe, files) {
  const { outputBytes, timeMs } = recipe.isolation.budget;
  if (!isAbsolute(compiler) || timeMs > 120_000) throw Error("builder-configuration");
  return new Promise((resolve, reject) => {
    const process = execFile("/usr/bin/python3", ["-I", program, "--compiler", compiler], {
      cwd: "/", env: {}, timeout: timeMs + 10_000, killSignal: "SIGKILL",
      maxBuffer: 4096 + Math.ceil(outputBytes / 3) * 4,
    }, (error, stdout) => {
      // Suppress host paths and untrusted compiler diagnostics.
      try {
        const reply = JSON.parse(stdout);
        if (error || !reply.wasm) {
          const reason = /^[a-z0-9_-]{1,64}$/.test(reply.error ?? "") ? reply.error : "build-failed";
          reject(Error(reason));
        } else {
          resolve({ bytes: new Uint8Array(Buffer.from(reply.wasm, "base64")), used: reply.used });
        }
      } catch { reject(Error("builder-unavailable")); }
    });
    // A refusal before reading the request may close the pipe early.
    process.stdin.on("error", err => {
      if (err.code !== "EPIPE") reject(Error("builder-input"));
    });
    process.stdin.end(JSON.stringify({ recipe, files }));
  });
}

// Normal private builder entry point. Only a genuine, authorized miss can
// touch the isolated runner. An archive or policy failure is terminal.
// Publish only packet: a concurrent first writer may have an earlier signed
// record for the same artifact. The candidate stays on the builder.
export async function buildOrReuseAuthorized(source, service, runner) {
  const { packet, miss } = await lookupRocBuild(source, service);
  if (packet) return { cacheHit: true, packet };
  const candidate = await compileAuthorized(source, service, runner, miss);
  const admitted = await admitRocBuild(source, service, candidate);
  return { cacheHit: false, packet: admitted, candidate };
}

export async function compileAuthorized(source, service, runner, miss) {
  const plan = await prepareRocBuild(source, service);
  if (miss && (plan.key !== miss.key || Date.now() >= miss.expires)) throw Error("dependency-denied");
  const expires = Math.min(plan.expires, miss?.expires ?? plan.expires);
  if (!runner) throw Error("builder-configuration");
  const { compiler, signingKey } = runner;
  const script = await readFile(supervisor);
  if (sha(script) !== plan.recipe.isolation.isolate) throw Error("isolate-pin");
  const files = Object.create(null);
  for (const { id, path, sha256 } of plan.recipe.inputs) {
    const bytes = plan.blobs.get(plan.objects.get(id).hash);
    if (sha(bytes) !== sha256) throw Error("builder-input");
    files[path] = Buffer.from(bytes).toString("base64");
  }
  if (Date.now() >= expires) throw Error("dependency-denied");
  // Execute only the pinned bytes, even if an operator rotates the installed
  // supervisor between verification and invocation.
  const dir = await mkdtemp("/tmp/id-build-run-");
  let output;
  try {
    const program = join(dir, "supervisor.py");
    await writeFile(program, script, { mode: 0o400, flag: "wx" });
    output = await launch(program, compiler, plan.recipe, files);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
  const { bytes, used } = output;
  const latest = await prepareRocBuild(source, service);
  if (latest.key !== plan.key || Date.now() >= Math.min(latest.expires, expires))
    throw Error("dependency-denied");
  const record = await buildStatement(plan.recipe, bytes, Date.now(), used);
  // The signing key never enters the input tree, environment or child request.
  const signature = Buffer.from(await crypto.subtle.sign("Ed25519", signingKey, utf8.encode(record))).toString("hex");
  return { record, signature, bytes };
}
