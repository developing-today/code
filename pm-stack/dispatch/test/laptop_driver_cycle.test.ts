import { expect, test } from "bun:test";

// Oracle: the local fallback driver control must fail closed if the
// laptop-only hosted-driver token is absent; no lease request can run.
process.env.DISPATCH_API_TOKEN ??= "dispatch-wake-test-token";
process.env.QUEUE_BROKER_TOKEN_FILE ??= "/nonexistent-dispatch-test/broker-token";
const { handler } = await import("../src/server.ts");

test("POST /v1/driver/cycle fails closed when the laptop driver token is absent", async () => {
  const previous = process.env.PM_DISPATCH_HOSTED_DRIVER_TOKEN_FILE;
  process.env.PM_DISPATCH_HOSTED_DRIVER_TOKEN_FILE = "/nonexistent-dispatch-test/laptop-driver-token";
  try {
    const response = await handler(
      new Request("http://127.0.0.1/v1/driver/cycle", {
        method: "POST",
        headers: { authorization: "Bearer dispatch-wake-test-token" },
      }),
    );
    expect(response.status).toBe(503);
    expect(await response.json()).toMatchObject({ error: "laptop driver token is not installed" });
  } finally {
    if (previous === undefined) delete process.env.PM_DISPATCH_HOSTED_DRIVER_TOKEN_FILE;
    else process.env.PM_DISPATCH_HOSTED_DRIVER_TOKEN_FILE = previous;
  }
});
