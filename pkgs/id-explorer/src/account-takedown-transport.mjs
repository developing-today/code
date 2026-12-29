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
    submit(path, packet, signal) {
      if ((path !== formPaths.filing && path !== formPaths.official) || packet?.signed?.event?.actor !== actor)
        throw Error("Invalid filing");
      return post(path, packet, signal);
    },
  });
}
