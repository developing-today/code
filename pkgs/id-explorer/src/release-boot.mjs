// Optional trusted host for #32437. The signed namespace binding pins
// the plan. The transport never selects a key, policy or trust anchor.
import { loadBootPack, publishBootPack } from "../graph/boot.mjs";
import { assertBootCacheAccess } from "../graph/boot-cache.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { releaseManifest } from "./named-release.mjs";
import { recordDelivery } from "./release-session.mjs";

function requireBoot(ok) {
  if (!ok) throw Error("boot-unavailable");
}

export async function prepareBootRelease({ artifact, demos, source = null, builtIn = null, services = [], ...options }) {
  const { record } = options.release;
  const media = [artifact, ...demos];
  const listed = [...new Set([...media, ...(options.authorRefs ?? [])])];
  const authorize = (row, scope) => row.object !== source && options.authorize(row, scope);
  const result = await publishBootPack({ ...options, authorRefs: listed, authorize });
  requireBoot(media.every(id => result.plan.rows.some(row => row.object === id)));
  const manifest = releaseManifest({ record, artifact, demos, source, boot: result.id, builtIn, services });
  return { ...result, manifest };
}

export function bootReader(resolve, observe) {
  return async ({ id, variant, artifact, demos, source, signal, approved: releaseApproved }) => {
    const options = await resolve(id, signal);
    const { cache, cacheIntent } = options;
    requireBoot(cache === undefined || [undefined, "install", "open"].includes(cacheIntent));
    const approved = () => {
      if (cache !== undefined) assertBootCacheAccess(cache);
      return releaseApproved();
    };
    requireBoot(approved() && options.plan?.rows?.length <= 1000);
    const plan = structuredClone(options.plan);
    const rows = new Map(plan.rows.map(row => [row.object, row.file]));
    const media = new Set([artifact, ...demos]);
    requireBoot([...media].every(key => rows.has(key)) && !rows.has(source) &&
      Number.isSafeInteger(plan.wireBytes) && plan.wireBytes > 0 && plan.wireBytes <= 40 << 20);
    const { scope, store } = options;
    const authorize = async row => {
      requireBoot(approved());
      const decision = await options.authorize(row, scope);
      requireBoot(approved());
      return decision;
    };
    const { transfer, startup } = await loadBootPack({ ...options, id, variant, plan, signal, authorize });
    requireBoot(approved());
    const delivery = recordDelivery({
      wireBytes: plan.wireBytes,
      async read(object) {
        requireBoot(media.has(object));
        const file = structuredClone(rows.get(object));
        async function check() {
          const verdict = await authorize({ object, file: structuredClone(file) });
          requireBoot(verdict === "public" || (scope !== undefined && verdict === "scoped"));
        }
        await check();
        const input = await store.get(file.hash);
        requireBoot(input instanceof Uint8Array && input.length === file.size);
        const bytes = new Uint8Array(input);
        requireBoot(descriptor(file) === object && digest(bytes) === file.hash);
        await check();
        return { file, bytes };
      },
    }, id, variant, transfer, startup);
    try { await observe?.({ ...transfer, startup }); } catch {}
    requireBoot(approved());
    return delivery;
  };
}
