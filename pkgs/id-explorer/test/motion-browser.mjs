import assert from "node:assert/strict";

// Oracle: motion is a temporary, non-interactive painting above an already
// committed turn. The same tap under reduced motion commits the same result.
export async function checkMotion(page,base) {
  async function sample(id,preference) {
    await page.emulateMedia({reducedMotion:preference});
    await page.goto(base+"?app="+id+"&seed=0");
    await page.waitForSelector('body[data-state="ready"] #surface canvas.midway-scene');
    const before=await page.textContent("#records");
    // Observe insertion rather than racing a 145 ms window over the driver.
    await page.evaluate(()=>{
      const surface=document.querySelector("#surface");
      const probe=window.motionProbe={layers:0,painted:false};
      const watch=new MutationObserver(changes=>{
        for (const change of changes) for (const layer of change.addedNodes) {
          if (!layer.matches?.("canvas.midway-fx")) continue;
          const scene=surface.querySelector("canvas.midway-scene");
          const style=getComputedStyle(layer);
          probe.layers++;
          probe.passive=style.pointerEvents==="none" && layer.getAttribute("aria-hidden")==="true";
          probe.aligned=layer.width===scene.width && layer.height===scene.height &&
            Math.abs(layer.offsetLeft-scene.offsetLeft)<=1 && Math.abs(layer.offsetTop-scene.offsetTop)<=1;
          const pixels=layer.getContext("2d").getImageData(0,0,layer.width,layer.height);
          probe.painted ||= new Uint32Array(pixels.data.buffer).some(pixel=>pixel!==0);
          probe.board=scene.toDataURL();
          probe.record=document.getElementById("records").textContent;
        }
      });
      watch.observe(surface,{childList:true,subtree:true});
    });
    await page.tap('#keys [data-key="x"]');
    await page.waitForFunction(prev=>document.getElementById("records").textContent!==prev,before);
    await page.waitForSelector("#surface canvas.midway-fx",{state:"detached"});
    const result=await page.evaluate(()=>{
      const {layers,painted,passive,aligned,board,record}=window.motionProbe;
      const current=document.getElementById("records").textContent;
      return {layers,painted,passive,aligned,current,stable:record===current &&
        board===document.querySelector("#surface canvas.midway-scene").toDataURL()};
    });
    if (preference==="reduce") assert.equal(result.layers,0,id+" respects reduced motion");
    else {
      assert.ok(result.layers>0 && result.painted,id+" has visible feedback");
      assert.ok(result.passive && result.aligned,id+" feedback keeps touch coordinates");
      assert.ok(result.stable,id+" effects leave the board and records alone");
    }
    return JSON.parse(result.current);
  }
  try {
    for (const id of ["lantern-boxes","pig-picnic"]) {
      const turn=await sample(id,"no-preference");
      assert.deepEqual(await sample(id,"reduce"),turn,id+" identical turn without animation");
    }
  } finally {
    await page.emulateMedia({reducedMotion:"no-preference"});
  }
  console.log("Board and dice motion, input geometry and reduced motion OK");
}
