// Shared data boundary for the graph Worker, browser and build-time tools.
export const maxBytes = 8 * 1024 * 1024;
export const hex = /^[0-9a-f]{64}$/;
export const rgba = /^#[\da-f]{6}(?:[\da-f]{2})?$/i;
export const range = (n, a, b) => Number.isInteger(n) && a <= n && n <= b;
const RESERVED_NAMES = new Set(['__proto__', 'constructor', 'prototype']);
export const isPlainObject = v => v !== null && typeof v === 'object' && !Array.isArray(v) &&
  (Object.getPrototypeOf(v) === Object.prototype || Object.getPrototypeOf(v) === null);
export function check(ok, message) {
  if (!ok) throw new Error(message);
}
export function validName(s) {
  return typeof s === 'string' && s.length <= 240 && s.split('/').every(
    part => /^[\w.-]+$/.test(part) && part !== '.' && part !== '..' && !RESERVED_NAMES.has(part)
  );
}
export function validate(sprite) {
  check(isPlainObject(sprite), 'Invalid sprite object');
  const {name,slot,width,height,frames} = sprite;
  check(validName(name) && validName(slot), 'Invalid asset name or slot');
  check(range(width,1,512) && range(height,1,512), 'Dimensions must be 1–512');
  check(Array.isArray(frames) && range(frames.length,1,120) &&
    width * height * frames.length <= 600000, 'Too many pixels or frames');
  for (const frame of frames) {
    check(isPlainObject(frame), 'Invalid sprite frame');
    const {ms,pixels} = frame;
    check(range(ms,20,10000), 'Frame duration must be 20–10000 ms');
    check(Array.isArray(pixels) && pixels.length === width * height, 'Invalid pixel data');
    for (let i = 0; i < pixels.length; i++) {
      check(Object.hasOwn(pixels, i), 'Invalid pixel data');
      const p = pixels[i];
      check(p === '' || (typeof p === 'string' && rgba.test(p)), 'Invalid pixel data');
    }
  }
  return sprite;
}
export function encode(sprite) {
  const {name,slot,width,height,frames} = validate(sprite);
  return new TextEncoder().encode(JSON.stringify({
    name,slot,width,height,frames:frames.map(({ms,pixels}) => ({ms,pixels})),
  }));
}
export function checkSlotCompatible(slotSpec, sprite) {
  try {
    validate(sprite);
  } catch (error) {
    return { ok: false, reason: error.message };
  }
  if (!slotSpec || typeof slotSpec !== 'object') return { ok: false, reason: 'Invalid slot spec' };
  if (sprite.slot !== slotSpec.slot) return { ok: false, reason: 'Slot mismatch' };
  if (sprite.width !== slotSpec.width || sprite.height !== slotSpec.height) {
    return { ok: false, reason: 'Dimension mismatch' };
  }
  if (sprite.frames.length !== slotSpec.frames) {
    return { ok: false, reason: 'Frame count mismatch' };
  }
  return { ok: true, reason: null };
}
