// Oracle: synthetic 16-kHz mono PCM16 frame corpus; exact retained samples,
// declared RIFF sizes, and passthrough for unsupported containers.
import test from 'node:test';
import assert from 'node:assert/strict';
import { trimTranscriptionWav } from './opencode-route-wav.mjs';

function wav(pcm, rate = 16000) {
  const h = Buffer.alloc(44);
  h.write('RIFF'); h.writeUInt32LE(36 + pcm.length, 4); h.write('WAVEfmt ', 8);
  h.writeUInt32LE(16, 16); h.writeUInt16LE(1, 20); h.writeUInt16LE(1, 22);
  h.writeUInt32LE(rate, 24); h.writeUInt32LE(rate * 2, 28);
  h.writeUInt16LE(2, 32); h.writeUInt16LE(16, 34); h.write('data', 36);
  h.writeUInt32LE(pcm.length, 40);
  return Buffer.concat([h, pcm]);
}
function frames(n, value = 0) {
  const b = Buffer.alloc(n * 640);
  for (let i = 0; i < b.length; i += 2) b.writeInt16LE(value, i);
  return b;
}
test('WAV VAD retains exact voice and padding, collapses long pauses', () => {
  for (const amplitude of [300, 1000, 8000, 30000]) {
    const voice = frames(7, amplitude);
    const original = wav(Buffer.concat([frames(20), voice, frames(40), voice, frames(20)]));
    const out = trimTranscriptionWav(original);
    const expected = Buffer.concat([frames(5), voice, frames(10), voice, frames(5)]);
    assert.deepEqual(out.audio, wav(expected));
    assert.equal(out.allSilence, false);
    assert.ok(out.audio.length < original.length);
  }
});
test('WAV VAD silence submits nothing; partial voiced frames never grow', () => {
  assert.equal(trimTranscriptionWav(wav(frames(3))).allSilence, true);
  const short = wav(Buffer.from([0xe8, 3]));
  assert.deepEqual(trimTranscriptionWav(short).audio, short);
});
test('WAV VAD generated edge-trim invariant preserves exact voice and never grows', () => {
  // Model: fixed loud frames bracketed by zero frames; retain at most five
  // edge frames. Vary lengths, amplitudes, and a partial final voiced frame.
  for (let seed = 1; seed <= 48; seed++) {
    const lead = seed % 19, tail = (seed * 7) % 23;
    const voice = frames(1 + seed % 8, 400 + seed * 500);
    const pcm = Buffer.concat([frames(lead), voice, frames(tail)]);
    const input = wav(pcm);
    const result = trimTranscriptionWav(input);
    assert.deepEqual(result.audio, wav(Buffer.concat([frames(Math.min(5, lead)), voice, frames(Math.min(5, tail))])));
    assert.ok(result.audio.length <= input.length);
    assert.deepEqual(input, wav(pcm));
  }
});
test('WAV VAD walks odd ancillary chunks and preserves their bytes', () => {
  const base = wav(Buffer.concat([frames(20), frames(2, 7000), frames(20)]));
  const ancillary = Buffer.from([0x4a, 0x55, 0x4e, 0x4b, 1, 0, 0, 0, 0xab, 0]);
  const input = Buffer.concat([base.subarray(0, 12), ancillary, base.subarray(12), ancillary]);
  input.writeUInt32LE(input.length - 8, 4);
  const out = trimTranscriptionWav(input).audio;
  assert.deepEqual(out.subarray(12, 22), ancillary);
  assert.deepEqual(out.subarray(-10), ancillary);
  assert.equal(out.readUInt32LE(4), out.length - 8);
  assert.equal(out.readUInt32LE(50), 12 * 640);
});
test('WAV VAD leaves unsupported or malformed data unchanged', () => {
  const valid = wav(frames(2, 1000));
  // Bytes outside ASCII must not alias a FourCC (ascii decoding masks the
  // high bit, latin1 does not): mutate RIFF and data ids with 0x80.
  const highRiff = Buffer.from(valid); highRiff[0] |= 0x80;
  const highData = Buffer.from(valid); highData[36] |= 0x80;
  const cases = [Buffer.from('not WAV'), wav(frames(2), 48000), valid.subarray(0, -1), highRiff, highData];
  const stereo = Buffer.from(valid); stereo.writeUInt16LE(2, 22); cases.push(stereo);
  for (const input of cases) assert.equal(trimTranscriptionWav(input), null);
});
