// Each message transfers a working set. The main thread retains a complete
// last frame for drawing, saving and editing while the next one is underway.
import {stepFlock} from "./engine.mjs";
self.onmessage = ({data:{flocks, steps}}) => {
  for (const f of flocks) for (let i = 0; i < steps; i++) stepFlock(f);
  self.postMessage(flocks, flocks.map(f => f.data.buffer));
};
