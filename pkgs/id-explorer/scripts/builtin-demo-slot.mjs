// A catalog slot cannot grant execution. The private caller separately
// matches the slot to the Store application and captureDemo rechecks the
// signed admission against the bytes in an isolated worker.
export function checkDemoSlot(entry, release) {
  const { service, wasmSha256 } = entry;
  const { record } = release;
  if (service !== false || typeof record !== "string" || record.length > 65536)
    throw Error("builtin-form-release");
  const pin = JSON.parse(record);
  if (pin.route !== "first-party" || !pin.sourceId || pin.buildSha256 !== wasmSha256)
    throw Error("builtin-form-release");
}
