// Wake Rush. Each bar has a bass note, a pair of chord tones and a melody
// indexed by sixteenths. The harbor calls in rescue-audio share this key.
const bars = [
  [38,54,64, {2:69,5:74,6:76,10:78,14:76}], // Dadd9
  [33,59,61, {1:73,4:71,7:69,14:64}],       // Aadd9
  [35,54,62, {2:66,5:71,6:74,10:76,14:74}], // Bm
  [31,59,66, {1:71,4:69,7:67,12:62,14:64}], // Gmaj7
  [38,54,59, {2:69,5:74,6:76,10:78,13:81}], // D6
  [42,57,64, {0:80,2:78,6:76,9:73,12:69}],  // F#m7
  [31,59,62, {2:71,4:74,7:76,10:74,12:71}], // G
  [33,55,61, {1:69,4:64,7:67,10:69,15:73}], // A7
];

// Bake short instruments once per context. Playback only transposes samples.
function instruments(ctx) {
  const rate = 24000;
  const pulse = (hz,t) => Math.sin(2*Math.PI*hz*t);
  const noise = () => Math.random()*2-1;
  function sample(seconds,attack,fn) {
    const buffer = ctx.createBuffer(1, Math.ceil(rate*seconds), rate);
    const samples = buffer.getChannelData(0);
    for (let i=0;i<samples.length;i++) {
      const t = i/rate;
      samples[i] = Math.min(1,t/attack)*Math.exp(-6.4*t/seconds)*fn(t);
    }
    return buffer;
  }
  let previous = 0;
  return {
    // D2, A3 and A4. The extra bass harmonics carry on phone speakers.
    bass:sample(.68,.008,t => .56*pulse(73.416,t)+.29*pulse(146.832,t)+.13*pulse(220.248,t)),
    keys:sample(.94,.02,t => .56*pulse(220,t)+.31*pulse(221.1,t)+.1*pulse(660,t)),
    bell:sample(1.06,.005,t => .68*pulse(440,t)+.19*pulse(881,t)+.12*Math.exp(-28*t)*pulse(1770,t)),
    kick:sample(.32,.002,t => pulse(1,54*t+1.92*(1-Math.exp(-60*t)))),
    rim:sample(.15,.002,t => .56*noise()+.29*pulse(397,t)+.12*pulse(606,t)),
    sand:sample(.095,.004,() => {
      const next = noise(), filtered = .5*(next-previous);
      previous = next;
      return filtered;
    }),
  };
}

export function createMusic() {
  let ctx, master, bank, timer;
  let stage=1, urgency=0, step=0, next=0, playing=false, closed=false;
  const sources = new Set();
  function note(at, instrument, level, semitones=0) {
    const source=ctx.createBufferSource(), volume=ctx.createGain();
    source.buffer=bank[instrument];
    source.playbackRate.value=2**(semitones/12);
    volume.gain.value=level;
    source.connect(volume);
    volume.connect(master);
    sources.add(source);
    source.onended=()=>{
      sources.delete(source);
      source.disconnect();
      volume.disconnect();
    };
    source.start(at);
  }

  function beat(at, tick) {
    const bar=(step>>4)%bars.length, i=step%16;
    const [root,low,high,melody]=bars[bar];
    const energy=(stage-1)*.19+urgency*.72;
    const turnaround=step>=128 && bar>=6;
    if (i===0 || i===8 || (i===11 && energy>.4)) note(at,"kick",.44);
    if (i===4 || i===12) note(at,"rim",.24,i===4?0:2);
    if (i%4===2) note(at,"sand",.19);
    else if (i%2===0 || energy>.57) note(at,"sand",i%2?.065:.09,i%2?3:-1);
    if (i===0 || i===7 || i===10) note(at,"bass",.55,root-38+(i===7?7:0));
    if (i===3 || i===13) note(at,"bass",.34,root+12-38);
    if (i===2 || i===9 || i===14) {
      note(at,"keys",.18,low-57);
      note(at+.012,"keys",.15,high-57);
    }
    // A quieter response on the second lap, then a drum fill into the loop.
    if (melody[i] && !turnaround) {
      const pitch=melody[i]-69-(step>=128 && bar<4?12:0);
      note(at,"bell",.23,pitch);
      note(at+3*tick,"bell",.048,pitch);
    } else if (turnaround && bar===7 && i>=12) {
      note(at,"rim",.12+(i-12)*.032,i-13);
    }
    if (energy>.28 && i%4===1) note(at,"keys",.12*energy,(i%8===1?low:high)-45);
  }

  function schedule() {
    if (!playing || ctx.state!=="running") return;
    try {
      // Schedule against the audio clock. Skip elapsed time after a stall
      // instead of playing every missed drum hit on the next animation frame.
      const now=ctx.currentTime;
      if (next<now) next=now+.02;
      const tick=15/(108+(stage-1)*8+urgency*12);
      while (next<now+.14) {
        beat(next+(step%2?tick*.09:0),tick);
        next+=tick;
        step=(step+1)%256;
      }
    } catch { close(); }
  }
  function update(level, danger) {
    const current=level===2 || level===3 ? level : 1;
    if (stage!==current) step=0;
    stage=current;
    urgency=Number.isFinite(danger)?Math.min(1,Math.max(0,danger)):0;
  }
  function start(level=1) {
    if (closed) return;
    try {
      if (!ctx) {
        const Audio=globalThis.AudioContext || globalThis.webkitAudioContext;
        if (!Audio) return;
        ctx=new Audio();
        master=ctx.createGain();
        master.gain.value=0;
        master.connect(ctx.destination);
        bank=instruments(ctx);
      }
      if (ctx.state!=="running") ctx.resume().catch(()=>{});
      if (playing) return;
      update(level,0);
      next=ctx.currentTime+.025;
      master.gain.cancelScheduledValues(ctx.currentTime);
      master.gain.setTargetAtTime(.11,ctx.currentTime,.013);
      playing=true;
      timer=setInterval(schedule,45);
      schedule();
    } catch { close(); }
  }
  function stop() {
    if (!playing) return;
    playing=false;
    clearInterval(timer);
    const now=ctx.currentTime;
    master.gain.cancelScheduledValues(now);
    master.gain.setTargetAtTime(0,now,.003);
    for (const source of sources) source.stop(now+.018);
    sources.clear();
  }
  function close() {
    closed=true;
    try { stop(); } catch { /* Context already shut down. */ }
    try { ctx?.close()?.catch(()=>{}); } catch { /* Audio unavailable. */ }
    ctx=bank=master=null;
  }
  return {start,update,stop,close};
}
