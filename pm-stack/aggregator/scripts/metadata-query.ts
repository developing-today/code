#!/usr/bin/env bun
// #9074 Metadata query CLI (design note 2026-11-12T22-50-00Z sections
// 13/15): list/filter stored PM Metadata rows by Metadata fields,
// served from the metadata database. The DB is opened read-only; rows
// are rebuildable projections of GitHub body Metadata blocks (body
// wins on content — see src/metadata-store.ts, diffPmMetadata).
//
// Command contract: metadata-query --db PATH
//   [--parent owner/repo#123] [--session ID] [--lane NAME]
//   [--host NAME] [--queue ID] [--link-status STATUS]
//   [--link-relation RELATION] [--json]
// Filters combine with AND. With no filter, every stored row is listed.
// Default output is one line per row; --json prints the full rows.
import { Database } from "bun:sqlite";
import { queryPmMetadata, type PmMetadataFilter, type PmMetadataRow } from "../src/metadata-store.ts";

interface Args {
  dbPath?: string;
  filter: PmMetadataFilter;
  json: boolean;
}

function parseArgs(argv: string[]): Args {
  const args: Args = { filter: {}, json: false };
  const valueFlags = new Set([
    "--db",
    "--parent",
    "--session",
    "--lane",
    "--host",
    "--queue",
    "--link-status",
    "--link-relation",
  ]);
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]!;
    if (arg === "--json") {
      args.json = true;
      continue;
    }
    if (!valueFlags.has(arg)) throw new Error(`unknown argument: ${arg}`);
    const value = argv[++i];
    if (!value || value.startsWith("--")) throw new Error(`${arg} requires a value`);
    switch (arg) {
      case "--db":
        args.dbPath = value;
        break;
      case "--parent": {
        const hash = value.lastIndexOf("#");
        const repo = hash > 0 ? value.slice(0, hash) : "";
        const number = hash > 0 ? Number(value.slice(hash + 1)) : Number.NaN;
        if (!repo || !Number.isSafeInteger(number) || number <= 0) {
          throw new Error(`--parent must look like owner/repo#123, got: ${value}`);
        }
        args.filter.directParentRepo = repo;
        args.filter.directParentNumber = number;
        break;
      }
      case "--session":
        args.filter.sessionId = value;
        break;
      case "--lane":
        args.filter.lane = value;
        break;
      case "--host":
        args.filter.host = value;
        break;
      case "--queue":
        args.filter.queueId = value;
        break;
      case "--link-status":
        args.filter.linkStatus = value;
        break;
      case "--link-relation":
        args.filter.linkRelation = value;
        break;
    }
  }
  if (!args.dbPath) throw new Error("--db PATH is required");
  return args;
}

function formatRow(row: PmMetadataRow): string {
  const parts = [`${row.repo}#${row.itemNumber}`, row.itemKind, row.sourceUrl];
  const { indexes } = row;
  if (indexes.directParentRepo) parts.push(`parent=${indexes.directParentRepo}#${indexes.directParentNumber}`);
  if (indexes.sessionId) parts.push(`session=${indexes.sessionId}`);
  if (indexes.lane) parts.push(`lane=${indexes.lane}`);
  if (indexes.host) parts.push(`host=${indexes.host}`);
  if (indexes.queueId) parts.push(`queue=${indexes.queueId}`);
  if (indexes.links.length > 0) {
    parts.push(`links=${indexes.links.map((link) => `${link.relation ?? "?"}:${link.status ?? "?"}`).join(",")}`);
  }
  return parts.join(" ");
}

function main(): void {
  const args = parseArgs(process.argv.slice(2));
  let db: Database;
  try {
    db = new Database(args.dbPath!, { readonly: true });
  } catch {
    throw new Error(`cannot open metadata database read-only: ${args.dbPath}`);
  }
  try {
    const rows = queryPmMetadata(db, args.filter);
    if (args.json) {
      console.log(JSON.stringify(rows, null, 2));
    } else {
      for (const row of rows) console.log(formatRow(row));
    }
  } catch {
    throw new Error(`no PM Metadata store found in: ${args.dbPath}`);
  } finally {
    db.close();
  }
}

try {
  main();
} catch (error) {
  console.error(`metadata-query: ${error instanceof Error ? error.message : String(error)}`);
  process.exit(1);
}
