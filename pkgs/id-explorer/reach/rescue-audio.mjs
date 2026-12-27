// One-shot sounds only. Call unlock() from a pointer or keyboard gesture.
// The rescue calls and the harbor bell share a D major pentatonic scale.
export function createAudio() {
  let context, mix, water;
  let enabled = true, closed = false, step = 0;
  const voices = new Set();

  function unlock() {
    if (closed || !enabled) return;
    try {
      if (!context) {
        const Audio = globalThis.AudioContext || globalThis.webkitAudioContext;
        if (!Audio) return;
        context = new Audio();
        mix = context.createGain();
        mix.gain.value = .26;
        mix.connect(context.destination);
        // Share one short noise buffer. Each splash uses a different slice.
        water = context.createBuffer(1, Math.ceil(context.sampleRate * .5), context.sampleRate);
        const samples = water.getChannelData(0);
        for (let i = 0; i < samples.length; i++) samples[i] = Math.random() * 2 - 1;
        // Start a silent frame in this gesture for older mobile WebKit.
        const primer = context.createBufferSource();
        primer.buffer = context.createBuffer(1, 1, context.sampleRate);
        primer.connect(mix);
        primer.start();
      }
      if (context.state === "suspended" || context.state === "interrupted") {
        context.resume().catch(() => {});
      }
    } catch { close(); }
  }

  function enable(value) {
    enabled = Boolean(value);
    if (!mix || closed) return;
    const now = context.currentTime;
    mix.gain.cancelScheduledValues(now);
    mix.gain.setTargetAtTime(enabled ? .26 : 0, now, .003);
    if (!enabled) {
      // Cancel even the future notes of a fanfare when the player mutes.
      for (const source of voices) source.stop(now + .015);
      voices.clear();
    }
  }

  function close() {
    closed = true;
    voices.clear();
    try { context?.close()?.catch(() => {}); } catch { /* Already closed. */ }
    context = mix = water = null;
  }

  function play(name) {
    if (!enabled || !context || context.state === "closed" || voices.size >= 20) return;
    const now = context.currentTime + .005;
    // A fast attack with a rounded tail keeps the short arcade sounds
    // distinct without hard clicks on small phone speakers.
    function voice(delay, duration, type, from, to, volume) {
      const start = now + delay, end = start + duration;
      const noise = type === "splash";
      const source = noise ? context.createBufferSource() : context.createOscillator();
      const node = noise ? context.createBiquadFilter() : source;
      if (noise) {
        source.buffer = water;
        node.type = "bandpass";
        node.Q.value = .85;
        source.connect(node);
      } else source.type = type;
      node.frequency.setValueAtTime(from, start);
      node.frequency.exponentialRampToValueAtTime(to, start + duration * .7);
      const amp = context.createGain();
      amp.gain.setValueAtTime(0, start);
      amp.gain.linearRampToValueAtTime(volume, start + .007);
      amp.gain.exponentialRampToValueAtTime(.0001, end);
      node.connect(amp);
      amp.connect(mix);
      voices.add(source);
      source.onended = () => voices.delete(source);
      if (noise) source.start(start, (step % 5) * .027);
      else source.start(start);
      source.stop(end + .005);
    }
    function melody(notes, beat, duration, type = "triangle", volume = .22) {
      notes.forEach((note, index) => {
        const hz = 440 * 2 ** ((note - 69) / 12);
        voice(index * beat, duration, type, hz, hz, volume);
      });
    }
    switch (name) {
      case "step": {
        const pitch = [1, .87, 1.13, .94, 1.04][step++ % 5];
        voice(0, .13, "splash", 1600 * pitch, 425, .135);
        voice(.018, .09, "sine", 245 * pitch, 490 * pitch, .065);
        break;
      }
      case "dash":
        voice(0, .32, "splash", 480, 4700, .4);
        voice(0, .22, "triangle", 147, 880, .17);
        voice(.095, .15, "sine", 440, 1320, .11);
        break;
      case "rock":
        voice(0, .1, "splash", 1050, 210, .32);
        voice(0, .15, "triangle", 190, 74, .29);
        voice(.055, .075, "square", 107, 87, .055);
        break;
      case "fox":
        voice(0, .14, "triangle", 440, 740, .21);
        melody([74, 81, 78], .087, .23);
        break;
      case "bear":
        voice(0, .27, "triangle", 117, 196, .24);
        melody([54, 57, 62], .135, .34, "triangle", .25);
        break;
      case "rabbit":
        melody([78, 83, 81, 86], .064, .15, "sine", .18);
        voice(.215, .17, "triangle", 1175, 1760, .1);
        break;
      case "fuel":
        for (let i = 0; i < 3; i++) voice(i * .065, .1, "sine", 170 + i * 120, 460 + i * 180, .19);
        break;
      case "star":
        melody([81, 86, 90], .085, .48, "sine", .19);
        melody([93, 98, 102], .085, .22, "sine", .045);
        break;
      case "hurt":
        voice(0, .29, "splash", 2900, 145, .45);
        voice(0, .26, "sawtooth", 280, 55, .12);
        voice(.07, .3, "triangle", 153, 45, .22);
        break;
      case "start": melody([62, 69, 74], .105, .3); break;
      case "win":
        melody([62, 66, 69, 74, 78], .095, .4);
        melody([50, 57, 62], .19, .47, "sine", .17);
        break;
      case "loss":
        melody([69, 65, 62, 57], .2, .53);
        voice(.59, .75, "sine", 147, 110, .19);
        break;
      case "upgrade":
        melody([66, 69, 73, 78], .065, .22, "square", .085);
        voice(.21, .36, "sine", 740, 1480, .12);
        break;
      case "complete":
        melody([62, 69, 74, 78, 76, 74, 81, 86], .14, .48);
        melody([50, 54, 59, 57, 62], .245, .56, "sine", .18);
        voice(.98, .9, "sine", 1760, 1760, .085);
        break;
      case "low": melody([69, 69], .145, .14, "square", .065); break;
    }
  }
  return {unlock, enable, play, close};
}
