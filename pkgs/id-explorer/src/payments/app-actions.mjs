// Only trusted private host adapters can commit these actions. The resource
// is a graph reference to an exact decision or payload. Never pass a secret.
import { graphRecord } from "../namespace-registry.mjs";
import { isAdmissionBroker } from "../named-release.mjs";
import { releaseReader } from "../release-service.mjs";
import { validPersonID } from "../linked-ids.mjs";
import { commitment, verifies } from "./signing.mjs";
import { graphId } from "./evidence.mjs";
import { publicKey } from "./stage.mjs";

const accepted = purpose => ["record", "attest", "ops", "secrets"].includes(purpose);
const mediated = purpose => purpose === "ops" || purpose === "secrets";

function check(ok) {
  if (!ok) throw Error("App action unavailable");
}

export async function performAppAction(service, broker, actions, purpose, resource, authenticated) {
  check(isAdmissionBroker(broker) && accepted(purpose) && graphId(resource));
  const { binding, release } = broker;
  const reader = await releaseReader(service, release);
  const action = Object.freeze({
    schema: "id.app.action/v1", app: binding.app, binding: binding.id, key: binding.key,
    world: binding.world, namespace: release.namespace, manifest: release.manifest,
    build: release.buildSha256, reader, purpose, resource,
  });
  function allowed() {
    check(authenticated(reader) && actions?.allow(action) === true &&
      !service.signal.aborted && release.current() && authenticated(reader));
  }
  allowed();
  const subject = graphRecord(action).id;
  const challenge = mediated(purpose) ? broker.challenge(purpose, subject) : null;
  const proof = purpose === "record" ? await broker.record(subject) :
    await broker.attest(challenge?.subject ?? subject);
  if (challenge) await challenge.accept(proof);
  const statement = challenge?.statement ?? null;
  const receipt = Object.freeze({ schema: "id.app.action-receipt/v1", action, proof, statement });
  const id = graphRecord(receipt).id;
  // No asynchronous gap between the final authority check and the host's
  // synchronous handoff. Expose only the evidence ID to the caller.
  check(await releaseReader(service, release) === reader);
  allowed();
  check(!statement || Date.now() < statement.until);
  check(actions.commit(id, receipt) === true);
  return id;
}

// Historical evidence only. Use an ID independently recorded at acceptance.
// No past receipt can be submitted as a live operation or secret grant.
export async function verifyAppAction(registry, id, input) {
  try {
    const receipt = structuredClone(input);
    const { action, proof, statement } = receipt;
    const { app, binding, key, world, namespace, manifest, reader, purpose, resource, build } = action;
    const { domain, body, signature } = proof;
    check(receipt.schema === "id.app.action-receipt/v1" && graphRecord(receipt).id === id &&
      action.schema === "id.app.action/v1" && accepted(purpose) && validPersonID(reader) &&
      graphId(resource) && graphId(manifest) && publicKey(build));
    const historical = registry.asOfTime(app, body.at, binding);
    check(historical?.key === key && historical.namespace === namespace && historical.world === world &&
      body.app === app && body.binding === binding && body.key === key && body.build === build &&
      domain === (purpose === "record" ? "app-record" : "app-attestation"));
    const subject = graphRecord(action).id;
    if (mediated(purpose)) {
      check(statement.purpose === purpose && statement.resource === subject && statement.app === app &&
        statement.binding === binding && publicKey(statement.nonce) &&
        statement.until > body.at && statement.until <= body.at + 30_000 &&
        commitment("app-challenge", statement) === body.subject);
    } else check(statement === null && body.subject === subject);
    return await verifies(key, signature, domain, body);
  } catch { return false; }
}
