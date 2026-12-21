import { getSharedAudio } from "../community/audio.mjs";

// Procedural marine Web Audio SFX wrapper sharing the single Launchpad AudioContext
// (all 15 D-major pentatonic harbor cues + mobile WebKit gesture unlock).
export function createAudio() {
  const shared = getSharedAudio();
  let enabled = true;

  const unlock = () => shared.unlock();

  function enable(on) {
    enabled = Boolean(on);
  }

  function play(name, opts) {
    if (!enabled) return false;
    return shared.play(name, { ...opts, force: true });
  }

  function close() {
    enabled = false;
  }

  return { unlock, enable, play, close };
}
