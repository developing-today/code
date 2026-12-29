// Copy the mark colorway images (src/assets/mark-<color>.png, produced by
// scripts/generate-mark-assets.py) into dist/ so rust-embed serves them at
// /assets/mark-<color>.png. The mark-source/ layer files are inputs to the
// generator only and are not shipped.
import { copyFileSync, existsSync, mkdirSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const webRoot = join(dirname(fileURLToPath(import.meta.url)), "..");
const srcDir = join(webRoot, "src", "assets");
const distDir = join(webRoot, "dist");

mkdirSync(distDir, { recursive: true });
let copied = 0;
for (const name of readdirSync(srcDir)) {
  if (/^mark-[a-z]+\.png$/.test(name)) {
    copyFileSync(join(srcDir, name), join(distDir, name));
    copied += 1;
  }
}
if (copied === 0 || !existsSync(join(distDir, "mark-green.png"))) {
  console.error("build-assets: no mark colorway images copied (run scripts/generate-mark-assets.py)");
  process.exit(1);
}
console.log(`build-assets: copied ${copied} mark colorway images`);
