// Routed transcription VAD (#9801). No CLI or I/O: pure Buffer -> result.
// Conservative subset: RIFF/WAVE, PCM16LE mono, 16 kHz. Other encodings,
// malformed/ambiguous containers and compressed audio return null (passthrough).
// Threshold/padding/pause defaults match voice-line-worker/src/vad.ts:
// 20 ms frames, max(peak RMS * .08, 300), 100 ms edge padding, pauses
// >600 ms collapsed to 200 ms. Preserve trailing padding and partial frames;
// never reinterpret an unaligned Buffer as a host-endian Int16Array.
// FourCCs decode as latin1: one char per byte, no high-bit masking, so a
// malformed chunk id cannot alias 'RIFF'/'WAVE'/'fmt '/'data'.
export function trimTranscriptionWav(wav) {
  if (wav.length < 12 || wav.toString('latin1', 0, 4) !== 'RIFF' ||
      wav.toString('latin1', 8, 12) !== 'WAVE' || wav.readUInt32LE(4) !== wav.length - 8) return null;
  let fmt, data;
  for (let at = 12; at < wav.length;) {
    if (at + 8 > wav.length) return null;
    const size = wav.readUInt32LE(at + 4);
    const end = at + 8 + size;
    const next = end + (size % 2);
    if (next > wav.length) return null;
    const id = wav.toString('latin1', at, at + 4);
    if (id === 'fmt ') {
      if (fmt || size !== 16) return null;
      fmt = at + 8;
    } else if (id === 'data') {
      if (data) return null;
      data = { header: at, start: at + 8, end, next };
    }
    at = next;
  }
  if (fmt === undefined || !data || wav.readUInt16LE(fmt) !== 1 ||
      wav.readUInt16LE(fmt + 2) !== 1 || wav.readUInt32LE(fmt + 4) !== 16000 ||
      wav.readUInt32LE(fmt + 8) !== 32000 || wav.readUInt16LE(fmt + 12) !== 2 ||
      wav.readUInt16LE(fmt + 14) !== 16 || (data.end - data.start) % 2) return null;
  const pcm = wav.subarray(data.start, data.end);
  const frameBytes = 640;
  const rms = [];
  let peak = 0;
  for (let at = 0; at < pcm.length; at += frameBytes) {
    const end = Math.min(at + frameBytes, pcm.length);
    let sum = 0;
    for (let i = at; i < end; i += 2) { const s = pcm.readInt16LE(i); sum += s * s; }
    const value = Math.sqrt(sum / ((end - at) / 2));
    rms.push(value); peak = Math.max(peak, value);
  }
  const threshold = Math.max(300, peak * 0.08);
  const voiced = rms.map(value => value >= threshold);
  const first = voiced.indexOf(true), last = voiced.lastIndexOf(true);
  if (first < 0) return { allSilence: true, audio: null };
  const chunks = [];
  const appendFrame = f => chunks.push(pcm.subarray(f * frameBytes, Math.min((f + 1) * frameBytes, pcm.length)));
  const start = Math.max(0, first - 5), end = Math.min(voiced.length, last + 6);
  for (let f = start; f < end;) {
    if (voiced[f]) { appendFrame(f++); continue; }
    let next = f + 1;
    while (next < end && !voiced[next]) next++;
    if (f > first && next <= last && next - f > 30) chunks.push(Buffer.alloc(10 * frameBytes));
    else for (let i = f; i < next; i++) appendFrame(i);
    f = next;
  }
  const trimmed = Buffer.concat(chunks);
  const audio = Buffer.concat([wav.subarray(0, data.start), trimmed, wav.subarray(data.next)]);
  audio.writeUInt32LE(audio.length - 8, 4);
  audio.writeUInt32LE(trimmed.length, data.header + 4);
  return { allSilence: false, audio };
}
