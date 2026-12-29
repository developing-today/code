// Private host lifecycle for the existing checkpoint and transfer protocol.
// No wake event carries work, account credentials or an authority decision.
import { digest } from "./pack.mjs";
import { drainReconnect, queueReconnect } from "./reconnect.mjs";
import { natural, requireRead as check } from "./read-pull.mjs";

const prefix = "id.reconnect/v1:";
const token = value => typeof value==="string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const retryable = new Set(["offline","retry"]);

export function reconnectTag(owner, policy) {
  check(token(owner) && token(policy),"scope");
  return prefix+digest(new TextEncoder().encode(JSON.stringify([owner,policy]))).slice(-64);
}

function session(host) {
  const { owner, policy, checkpoints, account, authorize, enabled=()=>true } = host;
  const tag = reconnectTag(owner,policy);
  check(typeof checkpoints?.pending==="function" && typeof authorize==="function" &&
    typeof account==="function" && typeof enabled==="function","scope");
  const online = host.online ?? (()=>globalThis.navigator?.onLine!==false);
  function allowed() {
    try { return !host.signal?.aborted && account()===owner && enabled()===true; }
    catch { return false; }
  }
  function context(job,signal) {
    check(token(job) && allowed(),"forbidden");
    return { ...host, owner, policy, checkpoints, account, job, signal,
      async authorize(request,signal) {
        return allowed() && await authorize(request,signal)===true && allowed();
      } };
  }
  function report(state,completed,blocked) {
    const status = Object.freeze({ state,completed,blocked });
    try { Promise.resolve(host.observe?.(status)).catch(()=>{}); } catch {}
    return status;
  }
  async function drain(signal) {
    let completed = 0, blocked = 0, unresolved = false;
    const finish = state=>report(state,completed,blocked);
    const paused = ()=>signal.aborted || !allowed();
    const run = async () => {
      let after = 0;
      for (;;) {
        if (paused()) return finish("paused");
        const rows = await checkpoints.pending(owner,policy,after);
        if (paused()) return finish("paused");
        check(Array.isArray(rows) && rows.length<=16,"checkpoint");
        if (!rows.length) return finish(unresolved ? "unresolved" : blocked ? "blocked" : "idle");
        for (const { job,sequence } of rows) {
          check(natural(sequence) && sequence>after && token(job),"checkpoint");
          after = sequence;
          if (paused()) return finish("paused");
          if (online()!==true) return finish("offline");
          try {
            await drainReconnect(context(job,signal));
            completed++;
          } catch (error) {
            if (paused()) return finish("paused");
            // A permanently quarantined or newly ineligible object
            // cannot hold unrelated eligible work behind it.
            if (error?.code==="acknowledgement" && error.unresolved===true) {
              unresolved = true;
              blocked++;
              continue;
            }
            if (["discrepancy","forbidden"].includes(error?.code)) { blocked++; continue; }
            throw error;
          }
        }
      }
    };
    try {
      const locks = globalThis.navigator?.locks;
      if (locks) return await locks.request(tag,{ signal },run);
      return await run();
    } catch (error) {
      if (paused()) return finish("paused");
      if (error?.code==="checkpoint") {
        blocked++;
        return finish("blocked");
      }
      return finish("retry");
    }
  }
  return { tag, context, drain, allowed };
}

// Start on foreground entry and after each durable enqueue. A concurrent
// wake sets a trailing pass so an enqueue racing the final empty read
// cannot fall through the gap. The opt-out predicate is live at every gate.
export function startReconnect(host, target=globalThis) {
  const { tag, context, drain, allowed } = session(host);
  const closed = new AbortController();
  const lifetime = AbortSignal.any([closed.signal,host.signal].filter(Boolean));
  let retry, running, attempt, registration, requested = false, delay = 500;
  function background() {
    if (!allowed() || lifetime.aborted || !host.background || registration) return;
    try {
      registration = Promise.resolve(host.background.register(tag)).catch(()=>{})
        .finally(()=>{ registration = undefined; });
    } catch {}
  }
  function pause() {
    requested = false;
    clearTimeout(retry);
    attempt?.abort();
  }
  function wake() {
    clearTimeout(retry);
    if (lifetime.aborted || !allowed()) {
      pause();
      return Promise.resolve({ state:"paused",completed:0,blocked:0 });
    }
    requested = true;
    if (!running) running = Promise.resolve().then(async () => {
      try {
        let result;
        do {
          requested = false;
          attempt = new AbortController();
          result = await drain(AbortSignal.any([attempt.signal,lifetime]));
        } while (requested && allowed() && !lifetime.aborted);
        if (allowed() && !lifetime.aborted && retryable.has(result.state)) {
          background();
          if (result.state==="retry") {
            retry = setTimeout(wake,delay);
            retry.unref?.();
            delay = Math.min(delay*2,30000);
          }
        } else delay = 500;
        return result;
      } finally { running = undefined; }
    });
    return running;
  }
  async function queue(job,intent) {
    lifetime.throwIfAborted();
    await queueReconnect(context(job,lifetime),intent);
    // Registration is opportunistic. A browser may not implement it,
    // and a network failure must never roll back the durable checkpoint.
    background();
    void wake();
  }
  for (const event of ["online","pageshow","resume"])
    target.addEventListener?.(event,wake,{ signal:lifetime });
  target.addEventListener?.("offline",pause,{ signal:lifetime });
  lifetime.addEventListener("abort",pause,{ once:true });
  const started = wake();
  return Object.freeze({ tag, started, queue, wake, close:()=>closed.abort() });
}

// Register synchronously in the service worker. Resolve the current
// authenticated host *inside* waitUntil, including on a cold worker start.
// A lost response asks the browser for another attempt. Closed browsers
// without Background Sync resume when a foreground session next opens.
export function listenReconnect(target, resolve) {
  const sync = event => {
    if (typeof event.tag!=="string" || !event.tag.startsWith(prefix) ||
        !/^[a-f0-9]{64}$/.test(event.tag.slice(prefix.length))) return;
    const run = async () => {
      const host = await resolve(event.tag);
      if (!host) return;
      try {
        const { tag, drain } = session(host);
        if (tag!==event.tag) return;
        const status = await drain(host.signal ?? new AbortController().signal);
        if (retryable.has(status.state)) throw Error("Pending reconnect");
      } finally { await host.closeReconnect?.(); }
    };
    event.waitUntil(run().catch(()=>{ throw Error("Pending reconnect"); }));
  };
  target.addEventListener("sync",sync);
  return ()=>target.removeEventListener("sync",sync);
}
