// Each message transfers a working set. The main thread retains a complete
// last frame for drawing, saving and editing while the next one is underway.
import {stepScene} from "./engine.mjs";
self.onmessage = ({data:{flocks, steps}}) => {
  for (let i = 0; i < steps; i++) stepScene(flocks);
  self.postMessage(flocks, flocks.map(f => f.data.buffer));
};
