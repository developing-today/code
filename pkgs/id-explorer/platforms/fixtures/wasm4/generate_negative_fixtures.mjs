#!/usr/bin/env node
// Generates deterministic negative WASM binaries for WASM-4 validator tests:
// - oversized-mem.wasm: imports env.memory with min=2, max=4 (> 64 KiB cap)
// - start-section.wasm: declares a WASM Start section (id 8)
// - guest-mem.wasm: declares a guest Memory section (id 5)

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));

function encodeStr(s) {
  const b = Buffer.from(s, "utf8");
  return Buffer.concat([Buffer.from([b.length]), b]);
}

function section(id, payload) {
  return Buffer.concat([Buffer.from([id, payload.length]), payload]);
}

const header = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

// 1. oversized-mem.wasm: Import env.memory (limits: flags=1, min=2, max=4)
const memImportEntry = Buffer.concat([
  encodeStr("env"),
  encodeStr("memory"),
  Buffer.from([0x02, 0x01, 0x02, 0x04]),
]);
const oversizedMem = Buffer.concat([
  header,
  section(2, Buffer.concat([Buffer.from([1]), memImportEntry])),
]);
fs.writeFileSync(path.join(here, "oversized-mem.wasm"), oversizedMem);

// 2. start-section.wasm: empty func ()->() declared as Start section (id 8)
const startSection = Buffer.concat([
  header,
  section(1, Buffer.from([1, 0x60, 0, 0])), // type 0: ()->()
  section(3, Buffer.from([1, 0])),          // func 0: type 0
  section(8, Buffer.from([0])),             // start func 0
  section(10, Buffer.from([1, 2, 0, 0x0b])), // body: empty
]);
fs.writeFileSync(path.join(here, "start-section.wasm"), startSection);

// 3. guest-mem.wasm: guest-defined Memory section (id 5)
const guestMem = Buffer.concat([
  header,
  section(5, Buffer.from([1, 0x01, 0x01, 0x01])), // 1 memory, min=1, max=1
]);
fs.writeFileSync(path.join(here, "guest-mem.wasm"), guestMem);

console.log("Generated negative fixtures: oversized-mem.wasm, start-section.wasm, guest-mem.wasm");
