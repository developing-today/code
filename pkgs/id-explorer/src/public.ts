import { PublisherAccounts } from "./identity.mjs";
import { starterResponse } from "./starter";
import { storeResponse } from "./store.mjs";
import { sweepPackages } from "./r2.mjs";

interface Env {
  STORE: DurableObjectNamespace;
  PACKAGES: R2Bucket;
  STARTER: Fetcher;
  VERSION?: string;
}

export class PublicLaunchpad {
  accounts: PublisherAccounts;
  constructor(private state: DurableObjectState, private env: Env) {
    this.accounts = new PublisherAccounts(state.storage);
  }
  async alarm() {
    await sweepPackages(this.state.storage,this.env.PACKAGES);
  }
  async fetch(request: Request) {
    if (new URL(request.url).pathname === "/try/store/auth") return this.accounts.handle(request);
    // Explorer can invoke this object over its private binding after verifying
    // the owner. The public ingress constructs its own header allowlist.
    const curator = request.headers.get("x-explorer-curator");
    const actor = curator ? {id:curator,admin:true} : await this.accounts.actor(request);
    const response = await storeResponse(request,this.state.storage,actor,this.env.STARTER,this.env.PACKAGES);
    if (!curator) response.headers.set("X-Launchpad-Accounts","passkeys");
    return response;
  }
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname === "/") return Response.redirect(new URL("/try/store/"+url.search,url),302);
    if (url.pathname === "/version") return Response.json({version:env.VERSION || "local"});
    if (["/try/store/api","/try/store/auth"].includes(url.pathname)) {
      const headers = new Headers();
      for (const key of ["content-type","content-length","cookie","origin"]) {
        const value = request.headers.get(key);
        if (value) headers.set(key,value);
      }
      return env.STORE.get(env.STORE.idFromName("catalog")).fetch(
        new Request(request,{headers}),
      );
    }
    if (url.pathname.startsWith("/try/") || url.pathname === "/try")
      return starterResponse(request,env.STARTER);
    return new Response("Not found",{status:404});
  },
};
