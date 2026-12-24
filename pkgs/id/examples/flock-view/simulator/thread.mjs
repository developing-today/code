// Each message transfers a working set. The main thread retains a complete
// last frame for drawing, saving and editing while the next one is underway.
// ABI boundary: pure JS Web Worker delegating to ./engine.mjs; invokes no Wasm
// guest exports from ../../roc-world/ABI.md (`plaza_*`, v1),
// ../../roc-web-wasm/ABI.md (`web_*`, v1), or ../../roc-stdio/platform.roc.
import {stepScene} from "./engine.mjs";
self.onmessage = ({data:{flocks, steps}}) => {
  for (let i = 0; i < steps; i++) stepScene(flocks);
  self.postMessage(flocks, flocks.map(f => f.data.buffer));
};
