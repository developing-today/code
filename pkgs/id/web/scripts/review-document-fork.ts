// Pipe only an authorized local id graph document-fork report to this
// tool. It never signs, updates or imports a document or executes input.
import { previewDocumentFork } from "../src/collab-graph-native";

async function main() {
  // Three 4 MiB checkpoints and two 4 MiB frame arrays. Each JSON
  // byte-array element takes at most four characters including its comma.
  let remaining = 48 * 1024 * 1024;
  const chunks: Buffer[] = [];
  for await (const chunk of process.stdin) {
    remaining -= chunk.length;
    if (remaining < 0) throw Error("Projection exceeds review budget");
    chunks.push(chunk);
  }
  const input = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(Buffer.concat(chunks)));
  const report = previewDocumentFork(input, process.argv.slice(2));
  process.stdout.write(JSON.stringify(report) + "\n");
}

main().catch(() => {
  process.stderr.write(
    "Cannot review this document. Check the signed projection and the --left or --right conflict IDs.\n",
  );
  process.exitCode = 1;
});
