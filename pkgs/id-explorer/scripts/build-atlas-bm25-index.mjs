#!/usr/bin/env node
// Deterministic BM25 catalog index generator for Atlas/Launchpad (#28661).
// Strict CLI argument contract (#3352): every flag and value is validated
// strictly before touching the filesystem or writing any output.
//
// Usage:
//   build-atlas-bm25-index.mjs --dry-run [--limit N]
//   build-atlas-bm25-index.mjs --out PATH [--limit N] [--dry-run]
//   build-atlas-bm25-index.mjs --help

import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, posix, relative, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import {
  BM25_SCHEMA,
  DEFAULT_B,
  DEFAULT_K1,
  createBm25Index,
} from "../services/atlas-notes/bm25.mjs";

const GAMES_REL = "doc/roc-arcade-program/games";
const RESEARCH_REL = "doc/living/research-catalog";
const SKIP_BASENAMES = new Set(["INDEX.md", "README.md", "TEMPLATE.md"]);

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
export const DEFAULT_REPO_ROOT = resolve(SCRIPT_DIR, "../../..");

const VALUE_OPTIONS = new Set(["--out", "--limit"]);
const BOOL_FLAGS = new Set(["--dry-run", "--help", "-h"]);

function compareLex(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

export function usageText() {
  return [
    "Usage:",
    "  build-atlas-bm25-index.mjs --dry-run [--limit N]",
    "  build-atlas-bm25-index.mjs --out PATH [--limit N] [--dry-run]",
    "  build-atlas-bm25-index.mjs --help",
  ].join("\n");
}

function usageError(message) {
  const err = new Error(message);
  err.exitCode = 2;
  return err;
}

export function parseArgs(argv) {
  if (!Array.isArray(argv) || argv.length === 0) {
    throw usageError("Specify --dry-run or --out PATH.\n" + usageText());
  }

  const parsed = {
    help: false,
    dryRun: false,
    out: null,
    limit: null,
  };
  const seen = new Set();

  for (let i = 0; i < argv.length; i++) {
    const raw = argv[i];
    if (typeof raw !== "string") {
      throw usageError("Invalid argument type.");
    }
    if (!raw.startsWith("-") || raw === "-") {
      throw usageError(`Unexpected positional argument: ${raw}`);
    }

    const eqIdx = raw.indexOf("=");
    const flag = eqIdx === -1 ? raw : raw.slice(0, eqIdx);
    const hasInlineValue = eqIdx !== -1;
    const inlineValue = hasInlineValue ? raw.slice(eqIdx + 1) : null;

    if (BOOL_FLAGS.has(flag)) {
      if (hasInlineValue) {
        throw usageError(`Flag ${flag} does not accept a value.`);
      }
      if (seen.has(flag)) {
        throw usageError(`Duplicate flag: ${flag}`);
      }
      seen.add(flag);
      if (flag === "--help" || flag === "-h") {
        parsed.help = true;
      } else if (flag === "--dry-run") {
        parsed.dryRun = true;
      }
      continue;
    }

    if (VALUE_OPTIONS.has(flag)) {
      if (seen.has(flag)) {
        throw usageError(`Duplicate option: ${flag}`);
      }
      seen.add(flag);
      let value;
      if (hasInlineValue) {
        value = inlineValue;
      } else {
        if (i + 1 >= argv.length) {
          throw usageError(`Missing value for option: ${flag}`);
        }
        value = argv[++i];
      }
      if (!value || /[\u0000-\u001f\u007f]/.test(value)) {
        throw usageError(`Invalid value for ${flag}.`);
      }

      if (flag === "--out") {
        parsed.out = value;
      } else if (flag === "--limit") {
        if (!/^[1-9][0-9]*$/.test(value)) {
          throw usageError(`--limit must be a positive integer, got: ${value}`);
        }
        const n = Number(value);
        if (!Number.isSafeInteger(n)) {
          throw usageError(`--limit out of safe integer range: ${value}`);
        }
        parsed.limit = n;
      }
      continue;
    }

    throw usageError(`Unknown option: ${flag}\n${usageText()}`);
  }

  if (parsed.help) {
    if (argv.length !== 1) {
      throw usageError("--help cannot be combined with other options.");
    }
    return parsed;
  }

  if (!parsed.dryRun && !parsed.out) {
    throw usageError("Specify --dry-run or --out PATH.\n" + usageText());
  }

  return parsed;
}

function toPosix(relPath) {
  return relPath.split(sep).join(posix.sep);
}

function stripFrontmatter(content) {
  if (!content.startsWith("---\n") && !content.startsWith("---\r\n")) {
    return { frontmatter: "", body: content };
  }
  const match = /^---\r?\n([\s\S]*?)\r?\n---\r?\n?/.exec(content);
  if (!match) return { frontmatter: "", body: content };
  return { frontmatter: match[1], body: content.slice(match[0].length) };
}

function extractTitle(body, fallbackSlug) {
  const match = /^#\s+(.+)$/m.exec(body);
  if (!match) return fallbackSlug;
  return match[1].replace(/`/g, "").trim();
}

function extractTags(frontmatter, body, kind, category) {
  const tags = [];
  if (category) tags.push(category);
  if (kind) tags.push(kind);

  const fmTags = /^tags:\s*\[([^\]]*)\]/m.exec(frontmatter);
  if (fmTags) {
    for (const part of fmTags[1].split(",")) {
      const cleaned = part.trim().replace(/^["']|["']$/g, "");
      if (cleaned) tags.push(cleaned);
    }
  }

  const genreRow = /^\|\s*\*\*Genre\s*\/\s*Tags\s*\/\s*Era\*\*\s*\|\s*([^|]+)\|/m.exec(body);
  if (genreRow) {
    for (const part of genreRow[1].split(/[;,]/)) {
      const cleaned = part.trim();
      if (cleaned) tags.push(cleaned);
    }
  }

  const catBullet = /^-\s*\*\*Category:\*\*\s*(.+)$/m.exec(body);
  if (catBullet) {
    const cleaned = catBullet[1].replace(/`/g, "").trim();
    if (cleaned) tags.push(cleaned);
  }

  const statusBullet = /^-\s*\*\*Status:\*\*\s*(.+)$/m.exec(body);
  if (statusBullet) {
    const cleaned = statusBullet[1].replace(/`/g, "").trim();
    if (cleaned) tags.push(cleaned);
  }

  return [...new Set(tags)];
}

export function extractDoc(repoRoot, absPath, kind) {
  const rawRel = toPosix(relative(repoRoot, absPath));
  const rawText = readFileSync(absPath, "utf8");
  const { frontmatter, body } = stripFrontmatter(rawText);
  const slug = basename(absPath, ".md");

  let category = null;
  let id;
  let url;
  let storeUrl = null;
  if (kind === "game") {
    id = `game:${slug}`;
    url = `/try/player/?app=${encodeURIComponent(slug)}`;
    storeUrl = `/try/store/?id=${encodeURIComponent(slug)}`;
  } else {
    const subRel = toPosix(relative(resolve(repoRoot, RESEARCH_REL), absPath));
    const dir = posix.dirname(subRel);
    category = dir === "." ? "general" : dir;
    id = `research:${category}/${slug}`;
    url = `/try/store/?id=${encodeURIComponent(slug)}`;
  }

  const title = extractTitle(body, slug);
  const tags = extractTags(frontmatter, body, kind, category);

  const doc = {
    id,
    kind,
    slug,
    category,
    title,
    tags,
    path: rawRel,
    url,
    body,
  };
  if (storeUrl) doc.storeUrl = storeUrl;
  return doc;
}

function walkMarkdownFiles(dir, recursive) {
  let entries;
  try {
    entries = readdirSync(dir, { withFileTypes: true });
  } catch (err) {
    if (err && err.code === "ENOENT") return [];
    throw err;
  }
  entries.sort((a, b) => compareLex(a.name, b.name));
  const files = [];
  for (const entry of entries) {
    const full = resolve(dir, entry.name);
    if (entry.isDirectory() && recursive) {
      files.push(...walkMarkdownFiles(full, true));
    } else if (entry.isFile() && entry.name.endsWith(".md")) {
      if (SKIP_BASENAMES.has(entry.name)) continue;
      files.push(full);
    }
  }
  return files;
}

export function collectMarkdownFiles(repoRoot = DEFAULT_REPO_ROOT) {
  const gameFiles = walkMarkdownFiles(resolve(repoRoot, GAMES_REL), false).map(file => ({
    file,
    kind: "game",
  }));
  const researchFiles = walkMarkdownFiles(resolve(repoRoot, RESEARCH_REL), true).map(file => ({
    file,
    kind: "research",
  }));
  return [...gameFiles, ...researchFiles].sort((a, b) =>
    compareLex(toPosix(relative(repoRoot, a.file)), toPosix(relative(repoRoot, b.file))),
  );
}

export function buildCatalogIndex(repoRoot = DEFAULT_REPO_ROOT, options = {}) {
  const collected = collectMarkdownFiles(repoRoot);
  const selected =
    options.limit !== null && options.limit !== undefined
      ? collected.slice(0, options.limit)
      : collected;
  const docs = selected.map(({ file, kind }) => extractDoc(repoRoot, file, kind));
  const index = createBm25Index(docs, {
    k1: options.k1 ?? DEFAULT_K1,
    b: options.b ?? DEFAULT_B,
  });
  return index;
}

export function summarizeIndex(index, dryRun, outPath = null) {
  let gameCount = 0;
  let researchCount = 0;
  for (const doc of index.docs) {
    if (doc.kind === "game") gameCount++;
    else if (doc.kind === "research") researchCount++;
  }
  return {
    schema: BM25_SCHEMA,
    dryRun,
    out: dryRun ? null : outPath,
    docCount: index.docCount,
    gameCount,
    researchCount,
    termCount: Object.keys(index.df).length,
    k1: index.k1,
    b: index.b,
    avgdl: Number(index.avgdl.toFixed(6)),
    sampleIds: index.docs.slice(0, 5).map(d => d.id),
  };
}

export function main(argv = process.argv.slice(2)) {
  const args = parseArgs(argv);
  if (args.help) {
    process.stdout.write(usageText() + "\n");
    return 0;
  }

  const index = buildCatalogIndex(DEFAULT_REPO_ROOT, { limit: args.limit });
  if (!args.dryRun && args.out) {
    const absOut = resolve(process.cwd(), args.out);
    mkdirSync(dirname(absOut), { recursive: true });
    writeFileSync(absOut, JSON.stringify(index) + "\n", "utf8");
  }

  const summary = summarizeIndex(index, args.dryRun, args.out);
  process.stdout.write(JSON.stringify(summary) + "\n");
  return 0;
}

const isEntrypoint =
  typeof process.argv[1] === "string" &&
  import.meta.url === pathToFileURL(resolve(process.argv[1])).href;

if (isEntrypoint) {
  try {
    process.exitCode = main();
  } catch (err) {
    process.stderr.write((err?.message ?? String(err)) + "\n");
    process.exitCode = err?.exitCode ?? 1;
  }
}
