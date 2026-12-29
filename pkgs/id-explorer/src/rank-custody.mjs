// Private score adapter. The operator resolves a stored run against its
// pre-authorized rank archive. No app or HTTP input supplies this callback.
import { canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { verifyClosure } from "./public-closure.mjs";

function requireRank(ok) {
  if (!ok) throw Error("Ranked score evidence unavailable");
}

// The ledger is a commitment. No player ID, seed, input, name or transcript
// is copied to the graph by the board. Its uploader still needs consent.
function commitment(claims) {
  const bytes = new TextEncoder().encode(sha256HexSync(canonicalRunJson(claims)));
  const file = { kind: "file", format: "bytes", label: "id.score.commitment/v1",
    size: bytes.length, hash: digest(bytes), sources: [] };
  return { id: descriptor(file), file, bytes };
}

export function rankCustody(resolve) {
  requireRank(typeof resolve === "function");
  return async ({ pin, release, claims, closure }) => {
    const ledger = commitment(claims);
    const { id, host, publication } = await resolve({
      owner: claims.playerId, runId: claims.runId, release: structuredClone(release),
      ledger: structuredClone(ledger), effects: structuredClone(claims.board.effects),
      ...(closure === undefined ? {} : { closure }),
    });
    requireRank((closure === undefined || id === closure) &&
      host.store.scope === pin.scope && publication.app === pin.app &&
      publication.binding === pin.binding && publication.manifest === pin.manifest &&
      publication.version === release.appVersion && publication.buildSha256 === release.buildSha256);
    const proof = await verifyClosure(publication, id, host);
    requireRank(proof.purpose === "rank" && proof.policy === pin.policy &&
      proof.rank.validatorSha256 === release.validatorSha256 && proof.rank.ledger === ledger.id);

    // A raw hash can name any descriptor of those exact bytes. For a
    // descriptor request the retained descriptor must also match. Multiple
    // roles may reuse one object, but an unrelated effect is never a match.
    const matches = (held, effect) => held.ref === effect.ref &&
      (effect.object === effect.ref || effect.object === held.object);
    const { effects } = claims.board;
    requireRank(effects.every(effect => proof.rank.effects.some(held => matches(held, effect))) &&
      proof.rank.effects.every(held => effects.some(effect => matches(held, effect))) &&
      proof.current());
    return proof;
  };
}
