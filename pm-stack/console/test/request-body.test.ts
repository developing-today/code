import { describe, expect, test } from "bun:test";
import { MAX_JSON_BODY_BYTES, readBodyBytes } from "../src/request-body.ts";

const request = (body: ReadableStream<Uint8Array>, headers?: HeadersInit) =>
  new Request("https://pm.security.cab/write", { method: "POST", body, headers, duplex: "half" } as RequestInit);
const streamOf = (chunks: Uint8Array[], onPull?: () => void, onCancel?: () => void) =>
  new ReadableStream<Uint8Array>({
    pull(controller) {
      onPull?.();
      const next = chunks.shift();
      if (next) controller.enqueue(next);
      else controller.close();
    },
    cancel() {
      onCancel?.();
    },
  });
const utf8 = (text: string) => new TextEncoder().encode(text);

describe("streaming request body cap", () => {
  test("accepts the exact byte boundary and returns the bytes unchanged", async () => {
    const payload = utf8("x".repeat(1024));
    const read = await readBodyBytes(request(streamOf([payload])), payload.byteLength);
    expect(read).toEqual({ ok: true, bytes: payload });
  });

  test("rejects a multibyte body by bytes, even when its code-unit count is under the cap", async () => {
    const text = "é".repeat(513); // 513 UTF-16 code units, 1026 UTF-8 bytes
    expect(text.length).toBe(513);
    const read = await readBodyBytes(request(streamOf([utf8(text)])), 1024);
    expect(read).toEqual({ ok: false, tooLarge: true });
  });

  test("rejects an announced oversize without pulling the body", async () => {
    let pulls = 0;
    let cancels = 0;
    const req = request(
      streamOf(
        [utf8("oversize")],
        () => pulls++,
        () => cancels++,
      ),
      { "content-length": "9" },
    );
    const read = await readBodyBytes(req, 8);
    expect(read).toEqual({ ok: false, tooLarge: true });
    expect(pulls).toBe(0);
    expect(cancels).toBe(1);
  });

  test("cancels an unannounced stream on the first over-cap chunk", async () => {
    let pulls = 0;
    let cancels = 0;
    const req = request(
      streamOf(
        [utf8("1234"), utf8("5678"), utf8("never read")],
        () => pulls++,
        () => cancels++,
      ),
    );
    const read = await readBodyBytes(req, 7);
    expect(read).toEqual({ ok: false, tooLarge: true });
    expect(pulls).toBe(2);
    expect(cancels).toBe(1);
  });

  test("the act cap accommodates the maximum issue comment even with JSON escaping", () => {
    // Oracle: Ops.comment accepts 20,000 UTF-16 code units; a JSON
    // control character costs six bytes, more than any UTF-8 scalar.
    const body = JSON.stringify({ kind: "issue.comment", args: { issue: 1, text: "\u0001".repeat(20_000) } });
    expect(new TextEncoder().encode(body).byteLength).toBeLessThan(MAX_JSON_BODY_BYTES);
    expect(MAX_JSON_BODY_BYTES).toBe(256 * 1024);
  });
});
