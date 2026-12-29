// Public routes and scheduled work keep the default Worker. Only a
// service binding targeting this named entrypoint can assert an ID.
import { WorkerEntrypoint } from "cloudflare:workers";
import { launchpadSearch } from "./worker.js";
export { default } from "./worker.js";

export class LaunchpadSearch extends WorkerEntrypoint {
  fetch(request) {
    return launchpadSearch(this.env, request, this.ctx);
  }
}
