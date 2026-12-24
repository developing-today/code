import {getVersion, receiveTransaction, sendableSteps} from "prosemirror-collab";
import {Step} from "prosemirror-transform";
import {schema} from "./schema.mjs";

export const MAX_STEP_BYTES = 508 * 1024; // leave space for the request envelope
const encoder = new TextEncoder();
export const sizeOf = value => encoder.encode(JSON.stringify(value)).length;

export function outbound(state) {
  const pending = sendableSteps(state);
  if (!pending) return [];
  let bytes = 2;
  const batch = [];
  for (const step of pending.steps.slice(0, 48)) {
    const value = step.toJSON();
    bytes += sizeOf(value) + 1;
    if (bytes > MAX_STEP_BYTES) {
      if (!batch.length) throw new RangeError("This edit is too large to save together.");
      break;
    }
    batch.push(value);
  }
  return batch;
}

// The server is authoritative. A lost response may include our own steps
// when we retry. Only an echoed prefix confirms those local changes.
export function receive(state, response, client) {
  const {steps, clients, version, more} = response;
  const end = getVersion(state) + steps.length;
  if (clients.length !== steps.length || end > version || (!more && end !== version) ||
      (more && !steps.length)) throw new RangeError("Invalid page version.");
  let ack = 0;
  while (ack < clients.length && clients[ack] === client) ack++;
  const pending = sendableSteps(state)?.steps || [];
  if (ack > pending.length || clients.indexOf(client, ack) >= 0) throw new RangeError("Unexpected page update.");
  const changes = steps.map(step => Step.fromJSON(schema, step));
  const tr = changes.length ? receiveTransaction(state, changes, clients) : null;
  const next = tr ? state.apply(tr) : state;
  const dropped = (sendableSteps(next)?.steps.length || 0) < pending.length - ack;
  return {next, mapping:tr?.mapping, maps:changes.map(step => step.getMap()), dropped};
}

export function mapSelection(peer, state, confirmed, local) {
  const count = getVersion(state) - peer.version;
  if (!Number.isSafeInteger(peer.version) || count < 0 || count > confirmed.length) return null;
  let {anchor, head} = peer;
  if (!Number.isSafeInteger(anchor) || !Number.isSafeInteger(head) || anchor < 0 || head < 0) return null;
  for (let index = confirmed.length - count; index < confirmed.length; index++) {
    anchor = confirmed[index].map(anchor);
    head = confirmed[index].map(head);
  }
  for (const step of local) {
    const map = step.getMap();
    anchor = map.map(anchor);
    head = map.map(head);
  }
  if (anchor > state.doc.content.size || head > state.doc.content.size ||
      !state.doc.resolve(head).parent.inlineContent) return null;
  return {anchor, head};
}
