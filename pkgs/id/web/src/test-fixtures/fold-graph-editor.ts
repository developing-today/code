// Test-only stdin bridge for Rust GraphHost on Fleet. Use the editor's
// locked schema and transforms for both canonicalization and whole batches.
import { readFileSync } from "node:fs";
import { applyGraphFrame, graphNode, index, requireGraph } from "../collab-graph-frame";

try {
  const { mode, pm, version, frame } = JSON.parse(readFileSync(0, "utf8"));
  requireGraph(index(version), "version");
  requireGraph(
    frame === null ||
      (Array.isArray(frame) &&
        frame.length <= 1024 * 1024 &&
        frame.every((byte: unknown) => index(byte) && byte <= 255)),
    "frame",
  );
  const output =
    frame === null ? graphNode(mode, pm).toJSON() : applyGraphFrame(mode, pm, version, new Uint8Array(frame)).pm;
  process.stdout.write(JSON.stringify({ pm: output }) + "\n");
} catch {
  process.stderr.write("Editor refused graph input.\n");
  process.exitCode = 1;
}
