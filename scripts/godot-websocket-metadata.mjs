// Passive, bounded RFC6455 observer for disposable smoke-proxy diagnostics.
// Payloads exist only transiently; the output schema never includes host text,
// credentials, hashes, URLs or arbitrary frame types. This is not an oracle.
export function websocketMetadata() {
  let pending = Buffer.alloc(0);
  const started = Date.now();
  const report = { frames: [], overflow: false };
  return {
    report,
    observe(chunk) {
      if (report.overflow) return;
      if (pending.length + chunk.length > 1_000_000) {
        report.overflow = true;
        pending = Buffer.alloc(0);
        return;
      }
      pending = Buffer.concat([pending, chunk]);
      while (pending.length >= 2) {
        const opcode = pending[0] & 15;
        const fin = (pending[0] & 128) !== 0;
        const masked = (pending[1] & 128) !== 0;
        let size = pending[1] & 127;
        let offset = 2;
        if (size === 126) {
          if (pending.length < 4) return;
          size = pending.readUInt16BE(2); offset = 4;
        } else if (size === 127) {
          if (pending.length < 10) return;
          const wide = pending.readBigUInt64BE(2);
          if (wide > 999_986n) { report.overflow = true; pending = Buffer.alloc(0); return; }
          size = Number(wide); offset = 10;
        }
        const maskOffset = offset;
        if (masked) offset += 4;
        if (pending.length < offset + size) return;
        const payload = Buffer.from(pending.subarray(offset, offset + size));
        if (masked) for (let i = 0; i < payload.length; i++) payload[i] ^= pending[maskOffset + (i % 4)];
        const frame = { opcode, fin, masked, bytes: size, elapsed_ms: Date.now() - started };
        if (opcode === 1 && fin) {
          try {
            const parsed = JSON.parse(payload.toString());
            if (["join", "resize", "error", "snapshot", "view"].includes(parsed?.type)) frame.type = parsed.type;
            if (parsed?.type === "join") frame.missing_hash = !("expected_module_hash" in parsed);
          } catch { /* Malformed and fragmented messages remain metadata only. */ }
        }
        payload.fill(0);
        if (report.frames.length < 32) report.frames.push(frame);
        pending = Buffer.from(pending.subarray(offset + size));
      }
    },
  };
}
