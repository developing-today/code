// Transport for mountTakedownForm and the takedown commands of
// mountAccountReview. The top-level host retains the signing key.
import { formPaths } from "./takedown-form.mjs";

export const reviewPath = "/private/takedowns";

export function takedownTransport(principal, send = fetch) {
  const actor = principal().actor;
  function current(signal) {
    signal?.throwIfAborted();
    if (!actor || principal().actor !== actor) throw Error("Account changed");
  }
  async function post(path, body, signal) {
    current(signal);
    const response = await send(path, {
      method: "POST", credentials: "same-origin", mode: "same-origin", redirect: "error",
      cache: "no-store", referrerPolicy: "same-origin", signal,
      headers: { "content-type": "application/json" }, body: JSON.stringify(body),
    });
    if (!response.ok) throw Error("Account request refused");
    const result = await response.json();
    current(signal);
    return result;
  }
  return Object.freeze({
    call(op, value = {}, signal) { return post(reviewPath, { actor, op, value }, signal); },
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
