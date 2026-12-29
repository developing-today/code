// Minimal Node-environment shim for `cloudflare:workers` so Vitest unit tests
// can import `src/index.ts` without starting a Workers runtime pool.
export class WorkerEntrypoint<Env = unknown> {
  protected readonly ctx: ExecutionContext;
  protected readonly env: Env;

  constructor(ctx: ExecutionContext, env: Env) {
    this.ctx = ctx;
    this.env = env;
  }
}
