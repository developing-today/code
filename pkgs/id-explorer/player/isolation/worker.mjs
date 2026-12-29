import { execute } from "./execute.mjs";

self.onmessage = async ({ data }) => {
  self.onmessage = null;
  self.postMessage(await execute(data, counters => self.postMessage({ progress: true, counters })));
};
