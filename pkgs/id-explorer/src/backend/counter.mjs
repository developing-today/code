// Initial opt-in platform service. Pure integer recurrence and a separate
// count of interval events make catch-up and effect boundaries observable.
// No network, wall-clock input, storage or guest code in the transition.
export function counterService() {
  const check = ok => { if (!ok) throw Error("backend-counter-refused"); };
  const valid = m => check(m.codec === "counter" && m.service === "counter" &&
    m.maxStateBytes >= 64 && m.maxSteps + 3 <= m.budget.fuel &&
    m.budget.memoryBytes >= 65536 && m.budget.bandwidthBytes >= 2048);
  return Object.freeze({
    initial(m) {
      valid(m);
      return JSON.stringify({ value: 1, intervals: 0, inputs: 0 });
    },
    compatible(m, checkpoint) {
      valid(m);
      const state = JSON.parse(checkpoint);
      return [state.value, state.intervals, state.inputs].every(n => Number.isSafeInteger(n) && n >= 0) &&
        state.value < 1000003;
    },
    run(m, { checkpoint, steps, event }) {
      valid(m);
      const start = performance.now();
      const state = JSON.parse(checkpoint);
      check(Number.isSafeInteger(steps) && steps >= 0 && steps <= m.maxSteps);
      for (let i = 0; i < steps; i++) state.value = (state.value * 17 + 7) % 1000003;
      if (event?.op === "input") {
        check(/^[0-9]{1,5}$/.test(event.payload));
        state.value = (state.value + Number(event.payload)) % 1000003;
        state.inputs++;
      } else if (event?.op === "interval") state.intervals++;
      else check(event === null);
      const output = JSON.stringify(state);
      return { checkpoint: output, receipt: { source: "backend", outcome: "complete", partial: false,
        elapsedMs: performance.now() - start, fuel: steps + (event ? 3 : 1),
        memoryBytes: 65536, bandwidthBytes: output.length + (event?.payload?.length ?? 0) } };
    },
  });
}
