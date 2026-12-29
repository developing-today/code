// Transport for mountTakedownForm and the takedown commands of
// mountAccountReview. The top-level host retains the signing key.
import { formPaths } from "./takedown-form.mjs";

export const reviewPath = "/private/takedowns";

export function takedownTransport(principal, send = fetch) {
  const { actor, namespace, era } = principal();
  function current(signal) {
    signal?.throwIfAborted();
    const active = principal();
    if (!actor || active.actor !== actor || active.namespace !== namespace || active.era !== era)
      throw Error("Account changed");
  }
  async function post(path, body, signal, file = false) {
    current(signal);
    const response = await send(path, {
      method: "POST", credentials: "same-origin", mode: "same-origin", redirect: "error",
      cache: "no-store", referrerPolicy: "same-origin", signal,
      headers: { "content-type": "application/json" }, body: JSON.stringify(body),
    });
    if (!response.ok) throw Error("Account request refused");
    current(signal);
    if (file) {
      // Never pass through a sender-controlled filename, MIME type or URL.
      const get = name => response.headers.get(name);
      const length = get("content-length");
      if (response.status !== 200 || response.redirected ||
          (response.url && response.url !== new URL(reviewPath, globalThis.location?.origin ?? response.url).href) ||
          get("content-type") !== "application/octet-stream" || get("content-disposition") !== "attachment" ||
          get("x-content-type-options") !== "nosniff" || !get("cache-control")?.split(/,\s*/).includes("no-store") ||
          (length !== null && !/^\d+$/.test(length))) throw Error("Evidence unavailable");
      const bytes = await response.blob();
      current(signal);
      if (length !== null && bytes.size !== Number(length)) throw Error("Incomplete evidence");
      return bytes;
    }
    const result = await response.json();
    current(signal);
    return result;
  }
  return Object.freeze({
    call(op, value = {}, signal) { return post(reviewPath, { actor, op, value }, signal); },
    async downloadMail(id, part, signal) {
      if (typeof id !== "string" || !id ||
          !(part === null || (Number.isSafeInteger(part) && part >= 0 && part < 32)))
        throw Error("Invalid evidence");
      return post(reviewPath, { actor, op: "mail-file", value: { id, part } }, signal, true);
    },
    async readCircle(route, signal) {
      if (route?.viewer !== actor || route.op !== "object" ||
          typeof route.circle !== "string" || typeof route.id !== "string")
        throw Error("Invalid circle post");
      // Reconstruct a read only. A notice is never a generic Circle command.
      const { circle, id } = route;
      const result = await post("/try/community/circles",
        { viewer: actor, op: "object", circle, id, direction: "out", limit: 1 }, signal);
      if (result?.viewer !== actor || result.object?.kind !== "post" ||
          result.object.id !== id || typeof result.object.text !== "string") throw Error("Post unavailable");
      return { viewer: actor, circle, id, text: result.object.text };
    },
    submit(path, packet, signal) {
      if ((path !== formPaths.filing && path !== formPaths.official) || packet?.signed?.event?.actor !== actor)
        throw Error("Invalid filing");
      return post(path, packet, signal);
    },
  });
}
