#!/usr/bin/env bun
// Seat client for the drive-door Worker: the fleet's hosted READ
// door to the Google Drive patch-exchange folders.
//
// Argument contract (operator-script contract, #3352): the whole
// command line is declared here and parsed strictly before any
// network or file step; anything unaccounted for is a usage error
// (exit 2).
//
//   drive-door-cli.ts roots
//   drive-door-cli.ts list <folder-id>
//   drive-door-cli.ts get <file-id>
//   drive-door-cli.ts download <file-id> <output-path>
//   drive-door-cli.ts download <file-id> -        (write to stdout)
//
// Base URL: DRIVE_DOOR_URL, else the deployed default
// https://drive-door.developing-today.workers.dev.
// Caller token: DRIVE_DOOR_TOKEN, else resolved BY NAME from the
// secrets broker — `fleet secrets get drive-door.caller-token` —
// used only as the Authorization header, never printed.
//
// Output: roots / list / get print the door's JSON answer on
// stdout. download writes the file's bytes to the output path (or
// stdout for "-") and prints a one-line JSON receipt on stderr.
// Door refusals print the door's error JSON on stderr and exit 1.
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";

const DEFAULT_URL = "https://drive-door.developing-today.workers.dev";
const TOKEN_NAME = "drive-door.caller-token";

function usage(): never {
  console.error(
    "usage: drive-door-cli.ts roots | list <folder-id> | get <file-id> | download <file-id> <output-path|->",
  );
  process.exit(2);
}

function token(): string {
  const env = process.env.DRIVE_DOOR_TOKEN;
  if (env && env.trim() !== "") return env.trim();
  try {
    const value = execFileSync("fleet", ["secrets", "get", TOKEN_NAME], { encoding: "utf8" }).trim();
    if (value !== "") return value;
  } catch {
    // fall through to the named failure below
  }
  console.error(
    `could not resolve the caller token by name (${TOKEN_NAME}); set DRIVE_DOOR_TOKEN or fix the broker route`,
  );
  process.exit(1);
}

async function door(path: string): Promise<Response> {
  const base = (process.env.DRIVE_DOOR_URL ?? DEFAULT_URL).replace(/\/+$/, "");
  return fetch(`${base}${path}`, { headers: { Authorization: `Bearer ${token()}` } });
}

async function printJson(path: string): Promise<void> {
  const res = await door(path);
  const text = await res.text();
  if (!res.ok) {
    console.error(text);
    process.exit(1);
  }
  console.log(text);
}

async function download(fileId: string, out: string): Promise<void> {
  const res = await door(`/v1/files/${encodeURIComponent(fileId)}/content`);
  if (!res.ok || !res.body) {
    console.error(await res.text());
    process.exit(1);
  }
  const bytes = new Uint8Array(await res.arrayBuffer());
  if (out === "-") {
    process.stdout.write(bytes);
  } else {
    writeFileSync(out, bytes);
  }
  console.error(JSON.stringify({ downloaded: fileId, bytes: bytes.length, to: out }));
}

const args = process.argv.slice(2);
const [verb, ...rest] = args;

switch (verb) {
  case "roots":
    if (rest.length !== 0) usage();
    await printJson("/v1/roots");
    break;
  case "list":
    if (rest.length !== 1) usage();
    await printJson(`/v1/folders/${encodeURIComponent(rest[0])}/children`);
    break;
  case "get":
    if (rest.length !== 1) usage();
    await printJson(`/v1/files/${encodeURIComponent(rest[0])}`);
    break;
  case "download":
    if (rest.length !== 2) usage();
    await download(rest[0], rest[1]);
    break;
  default:
    usage();
}
