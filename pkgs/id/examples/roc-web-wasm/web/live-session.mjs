// No DOM, transport or system clock. Both browser and Durable Object own
// exactly one WebWasmApp. A player's only authority is a control mask.
const uint = (n, max) => Number.isInteger(n) && n >= 0 && n <= max;
export function newer(previous, incoming) {
  if (!uint(incoming,65535)) return false;
  if (previous === null) return true;
  const gap = (incoming - previous) & 65535;
  return gap > 0 && gap < 32768;
}
export function validInput(p) {
  return p !== null && typeof p === "object" && !Array.isArray(p) &&
    p.t === "input" && p.v === 1 && uint(p.mask,31) && uint(p.n,65535) &&
    typeof p.again === "boolean" && Object.keys(p).length === 5;
}
export const finished = state => state.phase === "won" || state.phase === "lost";

// Tokenized time in thousandths of a tick, matching live.Frame. Discard
// entire past-due ticks on suspension, never the fraction of the next tick.
export class Stepper {
  constructor(hz = 25, budget = 5) {
    if (!uint(hz,1000) || !hz || !uint(budget,100) || !budget) throw new RangeError("Invalid cadence");
    this.hz = hz;
    this.budget = budget;
    this.dropped = 0;
    this.reset(null);
  }
  reset(now) { this.last = now === null ? null : Math.floor(now); this.carry = 0; }
  advance(now) {
    now = Math.floor(now);
    if (!Number.isSafeInteger(now) || now < 0 || now < this.last) return 0;
    if (this.last === null) { this.reset(now); return 0; }
    const elapsed = now - this.last;
    this.last = now;
    const units = (elapsed % 1000) * this.hz + this.carry;
    const due = Math.floor(elapsed / 1000) * this.hz + Math.floor(units / 1000);
    this.carry = units % 1000;
    this.dropped += Math.max(0, due - this.budget);
    return Math.min(this.budget, due);
  }
}

export class LiveSession {
  constructor(app, {waitFor = 1, hz = 25, timeout = 400} = {}) {
    if (![1,2].includes(waitFor) || !uint(timeout,10000) || !timeout) throw new RangeError("Invalid session options");
    this.app = app;
    this.clock = new Stepper(hz);
    this.timeout = timeout;
    this.waitFor = waitFor;
    this.players = new Map();
    this.n = 0;
    this.round = 1;
    this.elapsed = 0;
    this.state = app.records();
    this.started = false;
  }
  join(seat, now) {
    if ((seat !== 1 && seat !== 2) || this.players.has(seat)) return false;
    this.players.set(seat,{mask:0, tap:0, n:null, at:now, again:false});
    if (!this.started && this.players.size >= this.waitFor) {
      this.started = true;
      this.clock.reset(now);
    }
    return true;
  }
  leave(seat) { this.players.delete(seat); }
  input(seat, packet, now) {
    const player = this.players.get(seat);
    if (!player || !validInput(packet) || !newer(player.n,packet.n)) return false;
    player.tap |= (packet.mask & ~player.mask & 16);
    player.mask = packet.mask;
    player.n = packet.n;
    player.at = now;
    if (finished(this.state) && packet.again) player.again = true;
    return true;
  }
  advance(now) {
    if (!this.started || !this.players.size) return false;
    if (finished(this.state)) {
      if (![...this.players.values()].every(p => p.again)) return false;
      this.app.update(0,"restart");
      for (const p of this.players.values()) { p.mask = p.tap = 0; p.again = false; }
      this.clock.reset(now);
      this.elapsed = 0;
      this.round++;
    } else {
      const ticks = this.clock.advance(now);
      if (!ticks) return false;
      const samples = [1,2].map(seat => {
        const p = this.players.get(seat);
        if (!p) return [32,32];
        if (now - p.at >= this.timeout) p.mask = p.tap = 0;
        const down = p.mask | p.tap;
        p.tap = 0;
        return [down,p.mask];
      });
      // Consume a between-tick tap only on the first tick of a late batch.
      const step = (i,n) => this.app.update(0,"frame "+samples[0][i]+" "+samples[1][i]+" "+n);
      if (ticks > 1 && samples.some(([a,b]) => a !== b)) {
        step(0,1);
        step(1,ticks-1);
      } else step(0,ticks);
      this.elapsed += ticks;
    }
    this.state = this.app.records();
    if (!this.state) throw new Error("Invalid live records");
    return true;
  }
  frame() {
    const n = this.n;
    this.n = (n + 1) & 65535;
    const members = [...this.players.keys()].reduce((m,s) => m | s,0);
    const votes = [...this.players.entries()].reduce((m,[s,p]) => p.again ? m | s : m,0);
    return {v:1,t:"frame",n,round:this.round,at:Math.floor(this.elapsed*1000/this.clock.hz),
      members,votes,waiting:!this.started,state:this.state};
  }
}

// Retain only the last two samples. Never extrapolate a collision or blend
// across rounds. The view owns these clones, the simulator owns its records.
export class Timeline {
  push(frame, now) {
    if (!newer(this.latest?.n ?? null,frame.n)) return false;
    const old = this.latest;
    this.previous = (old && old.round === frame.round && frame.at > old.at &&
      frame.at-old.at <= 200 && old.state.phase === frame.state.phase) ? old : null;
    this.latest = frame;
    this.received = now;
    return true;
  }
  read(now) {
    if (!this.latest) return null;
    const {state,at} = this.latest;
    if (!this.previous) return state;
    const a = Math.max(0, (now - this.received) / (at - this.previous.at));
    if (a >= 1) return state;
    const before = this.previous.state;
    const blend = (p,q) => !p || p.active !== q.active ? q :
      {...q,x:p.x + (q.x-p.x)*a,y:p.y + (q.y-p.y)*a};
    const prior = new Map(before.items.map(item=>[item.id,item]));
    return {...state,pilots:state.pilots.map((p,i)=>blend(before.pilots[i],p)),
      items:state.items.map(item=>blend(prior.get(item.id),item))};
  }
}
