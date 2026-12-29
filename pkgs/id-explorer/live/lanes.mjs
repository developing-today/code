// A lane is an independent input stream with a fixed tick budget. A drawing
// tool can record quantized strokes, a sensor app can record readings and a
// racer can record controls. The reducer never opens a socket or reads time.
// Effects (including the choice and ordering of samples) belong to the host.
import {Stepper} from "./session.mjs";

const uint = (n,max) => Number.isSafeInteger(n) && n>=0 && n<=max;
const check = condition => { if (!condition) throw new Error("Invalid recording"); };

export function defineLane({id,hz,duration,limit,source,init,apply,read,done=()=>false}) {
  check(typeof id==="string" && /^[a-z][a-z0-9.-]{0,63}$/.test(id));
  check(uint(hz,1000) && hz && uint(duration,120000) && duration && uint(limit,0x7fffffff));
  // Never infer purity from the shape of an imported file. Only trusted app
  // code can define the reducer and the meaning of its integer samples.
  check(source==="controls" || source==="observations");
  const command = value => check(uint(value,limit));
  const open = seed => {
    check(uint(seed,0x7fffffff));
    const state=init(seed), runs=[];
    let tick=0;
    const finished=()=>tick>=duration || done(state);
    const step=(value,n)=>{
      command(value);
      check(uint(n,100) && n>0);
      if(finished()) return 0;
      // apply returns the number consumed if a terminal state intervenes.
      const use=Math.min(n,duration-tick);
      const taken=apply(state,value,use) ?? use;
      check(uint(taken,use) && taken>0 && (taken===use || done(state)));
      const last=runs.length-2;
      if(last>=0 && runs[last]===value) runs[last+1]+=taken;
      else runs.push(value,taken);
      tick+=taken;
      return taken;
    };
    return {state,step,finished,get tick(){return tick;},
      receipt:()=>({id,seed,tick,runs:runs.slice(),result:read(state)})};
  };
  function verify(file) {
    check(file && file.id===id && Object.keys(file).length===5 && uint(file.tick,duration) && file.tick>0);
    const {runs}=file;
    check(Array.isArray(runs) && !(runs.length%2) && runs.length<=2*file.tick);
    const lane=open(file.seed);
    for(let i=0;i<runs.length;i+=2) {
      const value=runs[i],n=runs[i+1];
      check(value!==runs[i-2] && uint(n,file.tick-lane.tick) && n>0);
      for(let left=n;left>0;left-=100) {
        const amount=Math.min(left,100);
        check(lane.step(value,amount)===amount);
      }
    }
    check(lane.tick===file.tick && JSON.stringify(read(lane.state))===JSON.stringify(file.result));
    return lane;
  }
  function start(seed,now,budget=48) {
    const lane=open(seed),clock=new Stepper(hz,budget);
    clock.reset(now);
    return {lane,clock,advance(time,value) {
      const n=clock.advance(time);
      return n ? lane.step(value,n) : 0;
    }};
  }
  return Object.freeze({id,hz,duration,source,open,start,verify});
}
