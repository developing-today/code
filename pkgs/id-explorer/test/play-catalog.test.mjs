import assert from "node:assert/strict";
import { test } from "node:test";
import { functionWeight, namedCommands, playModule } from "./play-catalog.mjs";

const header = [0, 0x61, 0x73, 0x6d, 1, 0, 0, 0];
const section = (id, ...body) => [id, body.length, ...body];
const body = (...code) => [code.length, ...code];

test("the heaviest function is the one with the most locals times blocks", () => {
  // Three i32 locals in two blocks, then five i64 locals in one loop and one if.
  const small = body(1, 3, 0x7f, 0x02, 0x40, 0x0b, 0x02, 0x40, 0x0b, 0x0b);
  const large = body(1, 5, 0x7e, 0x03, 0x40, 0x41, 0, 0x04, 0x40, 0x0b, 0x0b, 0x0b);
  const bytes = new Uint8Array([...header, ...section(10, 2, ...small, ...large)]);
  assert.deepEqual(functionWeight(bytes), { weight: 10, size: large[0] });
});

test("immediates are skipped, so their bytes are never counted as blocks", () => {
  // i32.const 2 (0x41 0x02), br_table with targets 2 and 3, and a memory access with offset 4.
  const code = body(1, 1, 0x7f, 0x02, 0x40, 0x41, 2, 0x0e, 1, 0, 0, 0x0b, 0x41, 3, 0x28, 2, 4, 0x1a, 0x0b);
  assert.equal(functionWeight(new Uint8Array([...header, ...section(10, 1, ...code)])).weight, 1);
});

test("real blocks after vector immediates and typed select are counted exactly", () => {
  // One valid void function with three declared locals and one real block.
  // The last literal byte imitates i32.const, which could eat the block.
  const vector = [0xfd,12, ...Array(5).fill([2,3,4]).flat(),0x41];
  const cases = [
    [...vector,0x1a],
    [...vector,...vector,0xfd,13, ...Array(16).fill(3),0x1a],
    [...vector,0xfd,21,2,0x1a],
    [0x41,0,0xfd,0,4,0x82,2,0x1a],
    [0x41,0,...vector,0xfd,84,0,0x82,2,4,0x1a],
    [0x41,0,...vector,0xfd,88,0,3,4],
    [0x41,0,0xfd,92,2,4,0x1a],
    [...vector,0xfd,0x83,1,0x1a],
    [0x41,0,0x41,1,0x41,1,0x1c,1,0x7f,0x1a],
  ];
  for (const ops of cases) {
    const code = body(1,3,0x7f, ...ops,0x02,0x40,0x0b,0x0b);
    const bytes = new Uint8Array([...header, ...section(1,1,0x60,0,0),
      ...section(3,1,0), ...section(5,1,0,1), ...section(10,1,...code)]);
    assert.ok(WebAssembly.validate(bytes), JSON.stringify(ops));
    assert.deepEqual(functionWeight(bytes), { weight: 3, size: code[0] });
  }
});

test("a module with no code weighs nothing", () => {
  assert.equal(functionWeight(new Uint8Array([...header, ...section(1, 0)])).weight, 0);
});

test("commands are read from quoted text, lists and semantic actions", () => {
  const plain = namedCommands("Type 'roll' to start\nroll | hold | bet <n>", list => list[0]);
  for (const command of ["roll", "hold", "bet 1"]) assert.ok(plain.includes(command), command);
  const semantic = namedCommands(JSON.stringify({ kind: "semantic", actions: [{ id: "a1", action: "example" }], root: {} }), list => list[0]);
  assert.ok(semantic.includes("example"));
});

test("a module that is not WebAssembly is refused", async () => {
  await assert.rejects(playModule("nothing", new Uint8Array([1, 2, 3])), WebAssembly.CompileError);
});
