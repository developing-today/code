// WebGPU compute probe comparing GPU readback against CPU `Flock` on `FLOCK1`
// steering rows parsed by `../flock.mjs`; invokes no Wasm32 guest ABI exports
// (`../../roc-web-wasm/ABI.md`, `../../roc-world/ABI.md`) or stdio callbacks
// (`../../roc-stdio/platform.roc`) directly.
import { Flock, parseRow } from "../flock.mjs";
import { shader } from "./kernel.mjs";

const now = () => performance.now();

export function pack(flock) {
  const data = new Int32Array(flock.positions.length * 2);
  for (let i = 0, j = 0; i < flock.positions.length; i += 2) {
    data[j++] = flock.positions[i];
    data[j++] = flock.positions[i + 1];
    data[j++] = flock.velocities[i];
    data[j++] = flock.velocities[i + 1];
  }
  return data;
}

// Limits are checked before allocating. No partial population is accepted.
export function layout(flock, lanes, limits) {
  const count = flock.positions.length / 2;
  const birds = count * 16, grid = flock.width ** 2 * 20;
  const groups = Math.ceil(count / lanes);
  const readback = birds + 16; // two optional timestamps
  if (![64, 128].includes(lanes) || lanes > limits.maxComputeWorkgroupSizeX ||
      lanes > limits.maxComputeInvocationsPerWorkgroup ||
      groups > limits.maxComputeWorkgroupsPerDimension ||
      limits.maxStorageBuffersPerShaderStage < 2 ||
      Math.max(birds, grid) > limits.maxStorageBufferBindingSize ||
      Math.max(readback, grid, 32) > limits.maxBufferSize) {
    throw new RangeError("Device limits do not fit the full tick");
  }
  return { birds, grid, groups, readback };
}

export async function openGPU(flock, lanes, { software = false, cap = Infinity } = {}) {
  const adapter = await navigator.gpu?.requestAdapter({ forceFallbackAdapter: software });
  if (!adapter) throw new Error("WebGPU adapter unavailable");
  const timestamp = adapter.features.has("timestamp-query");
  const device = await adapter.requestDevice({ requiredFeatures: timestamp ? ["timestamp-query"] : [] });
  const info = adapter.info;
  const description = [info?.vendor, info?.architecture, info?.description].filter(Boolean).join(" ");
  const fallback = software || Boolean(info?.isFallbackAdapter) || /swiftshader|llvmpipe/i.test(description);
  try {
    const limits = device.limits;
    const size = layout(flock, lanes, {
      maxBufferSize: Math.min(limits.maxBufferSize, cap),
      maxStorageBufferBindingSize: limits.maxStorageBufferBindingSize,
      maxStorageBuffersPerShaderStage: limits.maxStorageBuffersPerShaderStage,
      maxComputeWorkgroupSizeX: limits.maxComputeWorkgroupSizeX,
      maxComputeInvocationsPerWorkgroup: limits.maxComputeInvocationsPerWorkgroup,
      maxComputeWorkgroupsPerDimension: limits.maxComputeWorkgroupsPerDimension,
    });
    device.pushErrorScope("validation");
    const module = device.createShaderModule({ code: shader });
    const U = GPUBufferUsage;
    const make = (size, usage) => device.createBuffer({ size, usage });
    const birds = make(size.birds, U.STORAGE | U.COPY_DST | U.COPY_SRC);
    const grid = make(size.grid, U.STORAGE | U.COPY_DST);
    const params = make(32, U.UNIFORM | U.COPY_DST);
    const stage = make(size.readback, U.MAP_READ | U.COPY_DST);
    const times = timestamp && device.createQuerySet({ type: "timestamp", count: 2 });
    const result = timestamp && make(16, U.QUERY_RESOLVE | U.COPY_SRC);
    const [accumulate, advance] = await Promise.all(["accumulate", "advance"].map(entryPoint =>
      device.createComputePipelineAsync({
        layout: "auto", compute: { module, entryPoint, constants: { lanes } },
      })));
    const passes = [accumulate, advance].map(pipeline => ({
      pipeline,
      group: device.createBindGroup({
        layout: pipeline.getBindGroupLayout(0),
        entries: [birds, grid, params].map((buffer, binding) => ({ binding, resource: { buffer } })),
      }),
    }));
    const invalid = await device.popErrorScope();
    if (invalid) throw new Error(invalid.message);

    let lost = false;
    device.lost.then(() => { lost = true; });
    async function predict(flock, rule) {
      if (lost) throw new Error("WebGPU device lost");
      const start = now();
      const input = pack(flock);
      const values = new Int32Array([flock.width, rule.cohesion, rule.alignment, rule.separation,
        rule.windX, rule.windY, 0, 0]);
      const prepared = now();
      device.pushErrorScope("validation");
      device.queue.writeBuffer(birds, 0, input);
      device.queue.writeBuffer(params, 0, values);
      await device.queue.onSubmittedWorkDone();
      if (lost) throw new Error("WebGPU device lost during upload");
      const uploaded = now();
      const encoder = device.createCommandEncoder();
      encoder.clearBuffer(grid);
      passes.forEach(({ pipeline, group }, index) => {
        const pass = encoder.beginComputePass(timestamp ? {
          timestampWrites: { querySet: times,
            ...(index ? { endOfPassWriteIndex: 1 } : { beginningOfPassWriteIndex: 0 }) },
        } : {});
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, group);
        pass.dispatchWorkgroups(size.groups);
        pass.end();
      });
      if (timestamp) encoder.resolveQuerySet(times, 0, 2, result, 0);
      device.queue.submit([encoder.finish()]);
      const submitted = now();
      await device.queue.onSubmittedWorkDone();
      const completed = now();
      const copy = device.createCommandEncoder();
      copy.copyBufferToBuffer(birds, 0, stage, 0, size.birds);
      if (timestamp) copy.copyBufferToBuffer(result, 0, stage, size.birds, 16);
      device.queue.submit([copy.finish()]);
      const error = await device.popErrorScope();
      if (error) throw new Error(error.message);
      await stage.mapAsync(GPUMapMode.READ);
      const mapped = stage.getMappedRange();
      const state = new Int32Array(mapped, 0, input.length).slice();
      const clock = new BigUint64Array(mapped, size.birds, 2);
      const gpu = timestamp ? Number(clock[1] - clock[0]) / 1e6 : null;
      stage.unmap();
      return { state, ms: { prepare: prepared - start, uploadWait: uploaded - prepared,
        submit: submitted - uploaded, queueWait: completed - submitted, gpu, readback: now() - completed } };
    }

    return { predict, close: () => device.destroy(), lost: device.lost,
      adapter: { description, fallback, timestamp }, size };
  } catch (error) {
    device.destroy();
    throw error;
  }
}

// Serial command admission. Only CPU state is durable, so a failed candidate
// cannot consume or repeat a Roc row. An explicit resume reuploads that state.
export class Probe {
  constructor(count, lanes = 64, seed = 7n) {
    this.flock = new Flock(count, seed);
    this.lanes = lanes;
    this.tick = 0;
    this.reason = "CPU only";
  }

  disconnect() {
    this.backend?.close();
    this.backend = null;
  }

  async resume(options) {
    if (this.busy) throw new Error("Probe busy");
    this.busy = true;
    try {
      this.disconnect();
      this.backend = await openGPU(this.flock, this.lanes, options);
      this.reason = "";
    } catch (error) {
      this.reason = error.message;
    } finally {
      this.busy = false;
    }
  }

  async step(line) {
    if (this.busy) throw new Error("Probe busy");
    const rule = parseRow(line, this.tick);
    this.busy = true;
    try {
      const start = now();
      let candidate;
      if (this.backend) {
        try {
          candidate = await this.backend.predict(this.flock, rule);
        } catch (error) {
          this.reason = error.message;
          this.disconnect();
        }
      }
      const beginCPU = now();
      this.flock.step(rule);
      const cpu = now() - beginCPU;
      if (candidate) {
        const expected = pack(this.flock);
        const i = expected.findIndex((value, i) => value !== candidate.state[i]);
        if (i !== -1 || expected.length !== candidate.state.length) {
          this.reason = "Mismatch at tick " + this.tick + ", component " + i;
          this.disconnect();
          candidate = null;
        }
      }
      return { tick: this.tick++, matched: !!candidate, reason: this.reason, cpu,
        ...candidate?.ms, total: now() - start };
    } finally {
      this.busy = false;
    }
  }
}
