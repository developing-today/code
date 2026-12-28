// One world program instance, driven through the plaza ABI
// (examples/roc-world/ABI.md) the way the id world host drives it.
// Shared by world-contract.mjs and web-world-parity.mjs.

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true });

/** One world program instance, driven the way the id world host drives it. */
export class WorldProgram {
  static async instantiate(module, seed) {
    const instance = await WebAssembly.instantiate(module, {});
    const program = new WorldProgram(instance.exports);
    program.model = program.ex.plaza_init(BigInt(seed));
    return program;
  }

  constructor(exports) {
    this.ex = exports;
    for (const name of [
      "memory",
      "plaza_alloc",
      "plaza_free",
      "plaza_init",
      "plaza_update",
      "plaza_view",
      "plaza_out_len",
    ]) {
      if (!(name in exports))
        throw new Error(`missing required export ${name}`);
    }
    this.model = 0;
  }

  abiVersion() {
    return this.ex.plaza_abi_version ? this.ex.plaza_abi_version() : 1;
  }

  hasSnapshot() {
    return Boolean(this.ex.plaza_snapshot && this.ex.plaza_restore);
  }

  out(ptr) {
    const len = this.ex.plaza_out_len() >>> 0;
    const start = ptr >>> 0;
    return decoder.decode(
      new Uint8Array(this.ex.memory.buffer).slice(start, start + len),
    );
  }

  withInput(text, call) {
    const bytes = encoder.encode(text);
    const allocLen = Math.max(bytes.length, 1);
    const ptr = this.ex.plaza_alloc(allocLen) >>> 0;
    new Uint8Array(this.ex.memory.buffer, ptr, bytes.length).set(bytes);
    try {
      return call(ptr, bytes.length);
    } finally {
      this.ex.plaza_free(ptr, allocLen);
    }
  }

  update(participant, event) {
    this.model = this.withInput(event, (ptr, len) =>
      this.ex.plaza_update(this.model, participant, ptr, len),
    );
  }

  view() {
    return this.out(this.ex.plaza_view(this.model));
  }

  layout(width, height) {
    return this.ex.plaza_layout
      ? this.out(
          this.ex.plaza_layout(this.model, BigInt(width), BigInt(height)),
        )
      : null;
  }

  wants() {
    return this.ex.plaza_wants
      ? this.out(this.ex.plaza_wants(this.model))
      : null;
  }

  records() {
    return this.ex.plaza_records
      ? this.out(this.ex.plaza_records(this.model))
      : null;
  }

  snapshot() {
    return this.out(this.ex.plaza_snapshot(this.model));
  }

  restore(text) {
    this.model = this.withInput(text, (ptr, len) =>
      this.ex.plaza_restore(ptr, len),
    );
  }
}
