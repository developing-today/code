import { getSharedAudio } from "../community/audio.mjs";

// Two-stage D-major procedural sea music delegating to the shared Launchpad
// audio engine so Surf Run uses a single AudioContext across SFX and BGM.
export function createMusic() {
  const shared = getSharedAudio();
  let active = false;

  function start(nextStage = 1) {
    active = true;
    return shared.startMusic("harbor", { stage: nextStage === 2 ? 2 : 1, intensity: 0, force: true });
  }

  function update(nextStage = 1, nextIntensity = 0) {
    if (!active) return;
    shared.updateMusic({ theme: "harbor", stage: nextStage === 2 ? 2 : 1, intensity: nextIntensity });
  }

  function stop() {
    active = false;
    shared.stopMusic();
  }

  function close() {
    stop();
  }

  return { start, update, stop, close };
}
