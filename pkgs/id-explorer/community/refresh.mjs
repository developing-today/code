// One deadline queue per client, with a separate lifetime for each reader.
// Only schedule repeatable reads. Writes and user actions stay with their app.
const second = 1000;
const minute = 60 * second;
const maxWait = 2147483647;

export function retryAfter(response, now = Date.now()) {
  const value = response.headers.get("retry-after")?.trim();
  if (!value) return 0;
  const delay = /^\d+$/.test(value) ? Number(value) * second : Date.parse(value) - now;
  return Number.isNaN(delay) ? 0 : Math.max(0, Math.min(delay, maxWait));
}

// Retain one removable entry per watch, even across repeated wakeups.
// FIFO ordering at equal deadlines prevents a noisy app from overtaking peers.
function deadlines() {
  const heap = [];
  let order = 0;
  const earlier = (a,b) => a.at < b.at || (a.at === b.at && a.order < b.order);
  function place(i, job) {
    heap[i] = job;
    job.index = i;
  }
  function move(i, job) {
    while (i && earlier(job,heap[(i-1)>>1])) {
      const parent = (i-1)>>1;
      place(i,heap[parent]);
      i = parent;
    }
    while (i*2+1 < heap.length) {
      let child = i*2+1;
      if (child+1 < heap.length && earlier(heap[child+1],heap[child])) child++;
      if (!earlier(heap[child],job)) break;
      place(i,heap[child]);
      i = child;
    }
    place(i,job);
  }
  function remove(job) {
    const i = job.index;
    if (i < 0) return;
    const last = heap.pop();
    if (i < heap.length) move(i,last);
    job.index = -1;
  }
  function set(job,at) {
    job.at = at;
    job.order = order++;
    move(job.index < 0 ? heap.length : job.index,job);
  }
  return {set, remove, first:()=>heap[0], size:()=>heap.length};
}

export function createReadPool({
  concurrency = 4, capacity = 4096, random = Math.random,
  now = () => performance.now(), schedule = setTimeout, clear = clearTimeout,
} = {}) {
  if (![concurrency,capacity].every(n=>Number.isSafeInteger(n) && n > 0))
    throw new RangeError("Invalid read pool limits");
  const queue = deadlines();
  const jobs = new Set();
  const totals = {started:0, peak:0, failed:0, timeouts:0, cancelled:0, skipped:0};
  let timer, next, paused = false, running = 0;

  function arm() {
    const at = paused || running >= concurrency ? undefined : queue.first()?.at;
    if (next === at) return;
    if (timer !== undefined) clear(timer);
    timer = undefined;
    next = at;
    if (at !== undefined) timer = schedule(drain,Math.min(maxWait,Math.max(0,Math.ceil(at-now()))));
  }
  function drain() {
    timer = next = undefined;
    // Yield to input even if thousands of disabled watchers become due at once.
    let quota = 64;
    while (!paused && running < concurrency && quota-- && queue.first()?.at <= now()) {
      const job = queue.first();
      queue.remove(job);
      run(job);
    }
    arm();
  }
  const jitter = ms => Math.floor(random()*ms);
  function enqueue(job, at) {
    if (!jobs.has(job) || paused) return;
    queue.set(job,Math.max(at,job.notBefore));
  }
  function later(job) {
    return now() + job.interval + jitter(job.interval/5);
  }
  function wakeAt(job) {
    return now()+jitter(Math.min(job.interval,5000));
  }
  function soon(job) {
    return Math.max(now(),job.lastStart+Math.min(job.minSpacing,job.interval));
  }
  async function run(job) {
    const controller = new AbortController();
    job.active = controller;
    running++;
    let timedOut = false, watchdog;
    try {
      if (!job.enabled()) { totals.skipped++; return; }
      job.lastStart = now();
      totals.started++;
      totals.peak = Math.max(totals.peak,running);
      watchdog = schedule(()=>{
        if (controller.signal.aborted) return;
        timedOut = true;
        controller.abort();
      },job.timeout);
      const value = await job.read(controller.signal);
      if (timedOut) throw controller.signal.reason;
      if (!controller.signal.aborted) {
        job.failures = 0;
        job.notBefore = 0;
        if (job.apply && job.enabled()) job.apply(value);
      }
    } catch (error) {
      if (jobs.has(job) && !paused && (!controller.signal.aborted || timedOut)) {
        totals.failed++;
        if (timedOut) totals.timeouts++;
        job.failures = Math.min(10, job.failures+1);
        const backoff = Math.min(Math.max(5*minute,job.interval),job.interval*2**job.failures);
        const hint = Number.isFinite(error?.retryAfterMs) ? Math.min(error.retryAfterMs,maxWait) : 0;
        job.notBefore = now()+Math.max(hint,backoff)+jitter(Math.min(5000,backoff/4));
        const reason = timedOut ? new Error("Background read timed out") : error;
        try { job.onError?.(reason); } catch (e) { console.error(e); }
      }
    } finally {
      if (watchdog !== undefined) clear(watchdog);
      running--;
      job.active = null;
      enqueue(job,job.waking ? wakeAt(job) : job.dirty ? soon(job) : later(job));
      job.waking = job.dirty = false;
      arm();
    }
  }
  function cancel(job) {
    job.waking = job.dirty = false;
    if (job.active && !job.active.signal.aborted) {
      totals.cancelled++;
      job.active.abort();
    }
    queue.remove(job);
  }
  function watch({read, apply, interval, enabled = ()=>true, signal, onError, timeout = 15000, immediate = false, minSpacing = 1000}) {
    if (typeof read !== "function" || typeof enabled !== "function" ||
        ![timeout,interval,minSpacing].every(n=>Number.isSafeInteger(n) && n>=1 && n<=maxWait))
      throw new TypeError("Provide a reader and positive timer durations in milliseconds");
    if (jobs.size >= capacity) throw new RangeError("Read pool is full");
    const job = {read,apply,interval,minSpacing,enabled,onError,timeout,failures:0,notBefore:0,lastStart:-Infinity,index:-1};
    function stop() {
      if (!jobs.delete(job)) return;
      signal?.removeEventListener("abort",stop);
      cancel(job);
      arm();
    }
    function defer() {
      if (!jobs.has(job)) return;
      cancel(job);
      if (!job.active) enqueue(job,later(job));
      arm();
    }
    if (!signal?.aborted) {
      jobs.add(job);
      signal?.addEventListener("abort",stop,{once:true});
      enqueue(job,immediate ? now() : later(job));
      arm();
    }
    // Coalesce hints from a transport, component or another local process.
    // One active read and at most one follow-up, respecting Retry-After.
    function invalidate() {
      if (!jobs.has(job) || paused) return;
      if (job.active) job.dirty = true;
      else {
        const at = Math.max(job.notBefore,soon(job));
        if (at < job.at) { enqueue(job,at); arm(); }
      }
    }
    return {stop,defer,invalidate};
  }
  function pause(value) {
    if (paused === value) return;
    paused = value;
    for (const job of jobs) {
      if (paused) cancel(job);
      else if (job.active) job.waking = true;
      else enqueue(job,wakeAt(job));
    }
    arm();
  }
  const stats = () => ({...totals,running,paused,watching:jobs.size,queued:queue.size()});
  return {watch,pause,stats};
}

// Proxies may return HTML, an empty body or JSON null during overload.
// Preserve status and retry hints on failures. Malformed successes still fail.
export async function readJson(response) {
  if (response.ok) return response.json();
  return (await response.json().catch(()=>null)) ?? {};
}

// Lazy so importing a portable bundle in a non-browser host has no effects.
let browserPool;
export function watchReads(options) {
  if (!browserPool) {
    browserPool = createReadPool();
    let away = false;
    const sync = () => browserPool.pause(away || document.hidden || navigator.onLine === false);
    window.addEventListener("pagehide",()=>{ away = true; sync(); });
    window.addEventListener("pageshow",()=>{ away = false; sync(); });
    window.addEventListener("online",sync);
    window.addEventListener("offline",sync);
    document.addEventListener("visibilitychange",sync);
    sync();
  }
  return browserPool.watch(options);
}
