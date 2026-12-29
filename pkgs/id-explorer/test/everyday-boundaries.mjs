// Independent boundary grids for the six Boardwalk tools. These use the
// actual compiled browser guests, with a fresh instance restoring each save.
// Usage: node test/everyday-boundaries.mjs after building all six web targets.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("usage: node test/everyday-boundaries.mjs");
const fixed = (n,digits=2) => {
  const s=String(n).padStart(digits+1,"0");
  return s.slice(0,-digits)+"."+s.slice(-digits);
};
const clock = minutes => new Date(minutes*60000).toISOString().slice(11,16);
const stamp = minutes => {
  const days=Math.floor(minutes/1440);
  return clock(minutes)+(days===0 ? "" : days===1 ? " (+1 day)" : " (+"+days+" days)");
};

async function grid(id,visit) {
  const bytes=await readFile(new URL("../../id/apps/"+id+"/web/"+id+"-web.wasm",import.meta.url));
  const app=await WebWasmApp.instantiate(bytes);
  const copy=await WebWasmApp.instantiate(bytes,97n);
  let count=0;
  visit((args,check)=>{
    const command=args.join(" ");
    app.update(1,command);
    const result=app.records();
    assert.equal(result.app_id,id,command);
    assert.equal(result.ok,true,command);
    check(result.lines,command);
    const save=app.snapshot();
    assert.ok(save,command);
    copy.reset(97n);
    copy.restore(save);
    assert.equal(copy.snapshot(),save,command);
    assert.deepEqual(copy.records(),result,command);
    count++;
  });
  console.log("Boundary examples and saved inputs",id,count);
}

await grid("floor-pack",run=>{
  for (const l of [1n,100n,99999n]) for (const w of [1n,300n,99999n])
  for (const coverage of [1n,100n,999999n]) for (const waste of [0n,7n,100n]) {
    run(["floor",fixed(l),fixed(w),fixed(coverage),"9999.99",waste],([buy,cost],cmd)=>{
      // Prove minimality without recomputing the guest's ceiling division.
      const boxes=BigInt(buy.split(" ")[1]);
      const need=l*w*(100n+waste), pack=coverage*10000n;
      assert.ok((boxes-1n)*pack<need && boxes*pack>=need,cmd);
      assert.equal(cost,"Total: $"+fixed(boxes*999999n),cmd);
    });
  }
});
await grid("power-cost",run=>{
  for (const watts of [1n,5000n,999999n]) for (const hours of [0n,1n,100n,2400n])
  for (const days of [1n,30n,366n]) for (const rate of [0n,1000n,999999n]) {
    run(["power",fixed(watts,1),fixed(hours),days,fixed(rate,3)],([line],cmd)=>{
      const amount=watts*hours*days*rate;
      const cents=BigInt(line.slice("Cost: $".length).replace(".",""));
      const error=cents*1000000000n-amount;
      assert.ok(error>-500000000n && error<=500000000n,cmd);
    });
  }
});
await grid("drive-time",run=>{
  for (const start of [0,718,1439]) for (const miles of [1,100,9999999])
  for (const mph of [100,6000,99999]) for (const stop of [0,15,1440]) {
    run(["drive",clock(start),fixed(miles),fixed(mph),stop],([line],cmd)=>{
      const arrival=start+Math.ceil(miles*60/mph)+stop;
      const days=Math.floor(arrival/1440);
      assert.equal(line,"Arrival: "+clock(arrival)+" "+(["same day","next day"][days]??days+" days later"),cmd);
    });
  }
});
await grid("focus-blocks",run=>{
  for (const start of [0,719,1439]) for (const work of [1,25,180])
  for (const rest of [0,5,120]) for (const n of [1,2,12]) {
    run(["focus",clock(start),work,rest,n],(lines,cmd)=>{
      let t=start;
      for (let i=1;i<=n;i++) {
        if (i>1) t+=rest;
        assert.equal(lines[i+1],"Block "+i+" from "+stamp(t)+" to "+stamp(t+work),cmd);
        t+=work;
      }
      assert.equal(lines[0],"Finish at "+stamp(t),cmd);
    });
  }
});
await grid("reading-pace",run=>{
  for (const pages of [1,50,999999]) for (const done of new Set([0,pages-1,pages]))
  for (const days of [1,7,365]) for (const rate of [1,30,1000]) {
    run(["read",pages,done,days,rate],(lines,cmd)=>{
      if (pages===done) return assert.deepEqual(lines,["Book finished","0 pages left"],cmd);
      const today=Math.ceil((pages-done)/days);
      assert.equal(lines[1],today===1 ? "Today, read page "+(done+1) :
        "Today, read pages "+(done+1)+" to "+(done+today),cmd);
    });
  }
});
await grid("print-fit",run=>{
  const ppi=x=>(x<1 ? "under 1" : Math.floor(x))+" ppi";
  for (const px of [1,2400,999999]) for (const py of [1,3000,999999])
  for (const w of [1,800,999999]) for (const h of [1,1000,999999]) {
    run(["print",px,py,fixed(w),fixed(h)],(lines,cmd)=>{
      const x=100*px/w, y=100*py/h;
      assert.equal(lines[1],"Fit resolution is "+ppi(Math.max(x,y)),cmd);
      assert.equal(lines[3],"Fill resolution is "+ppi(Math.min(x,y)),cmd);
      assert.equal(lines[4]==="No cropping needed",px*h===py*w,cmd);
    });
  }
});
