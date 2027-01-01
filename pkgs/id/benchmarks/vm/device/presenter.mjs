// Serialized into a single offline page by measure.mjs. Never reads user input.
export async function present({ guest, inputs, seed, revision, expected }) {
  const now = () => performance.now();
  const next = () => new Promise(resolve => requestAnimationFrame(() => resolve(now())));
  const hash = async bytes => "sha256:" + Array.from(
    new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
    b => b.toString(16).padStart(2, "0"),
  ).join("");
  const canvas = document.querySelector("canvas");
  const ctx = canvas.getContext("2d", { alpha: false });
  const image = ctx.createImageData(160, 160);
  const wasm = new Uint8Array(guest);
  const runs = [];
  const startTimeUtc = new Date().toISOString().replace(/\.\d{3}Z$/, "Z");
  let interrupted = false;
  document.addEventListener("visibilitychange", () => { interrupted = true; });
  await next();
  for (let r = 0; r < 5; r++) {
    if (document.hidden || interrupted) throw Error("keep the benchmark in the foreground");
    const begin = now();
    if (!WebAssembly.validate(wasm)) throw Error("invalid pinned guest");
    const validated = now();
    const compiled = await WebAssembly.compile(wasm);
    const compiledAt = now();
    const { memory, init, step, get_mem_ptr, get_checksum } =
      (await WebAssembly.instantiate(compiled, {})).exports;
    init(seed | 0);
    const fb = new Uint8Array(memory.buffer, get_mem_ptr() >>> 0, 6400);
    const state = new Uint8Array(memory.buffer, 0, 0x19a0);
    const coldLaunchMs = now() - begin;
    const frames = [];
    let firstPlayableMs;
    await next();
    for (const button of inputs) {
      const start = now();
      step(button);
      const stepped = now();
      get_checksum();
      const read = now();
      for (let p = 0; p < 25600; p++) {
        const color = ((fb[p >> 2] >> ((p & 3) * 2)) & 3) * 85;
        const i = p * 4;
        image.data[i] = image.data[i + 1] = image.data[i + 2] = color;
        image.data[i + 3] = 255;
      }
      ctx.putImageData(image, 0, 0);
      const drawn = now();
      const shown = await next();
      if (document.hidden || interrupted) throw Error("interrupted");
      firstPlayableMs ??= shown - begin;
      // Next rendering opportunity is a proxy, never an optical measurement.
      frames.push([stepped - start, read - stepped, drawn - read, shown - start]);
    }
    const before = now();
    const copy = state.slice();
    const snapshotMs = now() - before;
    state.fill(0);
    const restore = now();
    state.set(copy);
    const restoreMs = now() - restore;
    const finalDigest = await hash(state);
    if (finalDigest !== expected || await hash(copy) !== expected) throw Error("restore mismatch");
    runs.push({ frames, validateMs: validated - begin, compileMs: compiledAt - validated,
      coldLaunchMs, firstPlayableMs, snapshotMs, restoreMs, finalDigest,
      memoryBytes: memory.buffer.byteLength });
  }
  return { revision, startTimeUtc, guestHash: await hash(wasm),
    inputHash: await hash(new Uint8Array(inputs)), runs };
}
