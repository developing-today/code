import { mountReplayLibrary } from "../replay-library.mjs";
import { inspect } from "../replay-inspect.mjs";
import { createLocalRunStore, mountReplayPanel } from "../replay-viewer.mjs";
import { openEvidence, openPeerFiles } from "./evidence.mjs";

const status = document.querySelector("#notice");
const player = document.querySelector("#check");
const get = async path => {
  const res = await fetch(path, { mode: "same-origin", credentials: "same-origin", redirect: "error", cache: "no-store" });
  if (!res.ok) throw Error("Unable to retrieve evidence.");
  return res;
};
let panel, selection = 0;
const replayPanel = () => panel ??= mountReplayPanel({ standaloneRoot: player, hosted: true,
  runStore: createLocalRunStore(), title: "Replay" });
const peerNotice = document.querySelector("#peer-notice");
document.querySelector("#open-peer").addEventListener("click", async () => {
  const current = ++selection;
  const peerPin = document.querySelector("#pin").value.trim().toLowerCase();
  const compareRuntime = document.querySelector("#compare-runtime").checked;
  try {
    const files = Array.from(document.querySelector("#peer-files").files);
    const bundle = await openPeerFiles(files, peerPin, inspect);
    if (current !== selection) return;
    const error = await replayPanel().openBundle(bundle, { enterPlayerReplay: false, autoVerify: false,
      peerPin, compareRuntime });
    if (current !== selection) return;
    if (error && !error.ok) throw Error("Invalid replay structure.");
    peerNotice.textContent = "Peer envelopes checked against " + peerPin + ". " +
      "Choose Verify to check the simulation and any receipt. Choose a local Wasm to avoid requesting a build. " +
      "This does not add a score to this host.";
    player.scrollIntoView({ block: "start" });
  } catch (error) {
    if (current === selection) peerNotice.textContent = "Could not open peer files. " + error.message;
  }
});
async function start() {
  const [registry, profile] = await Promise.all([
    get("/.well-known/id-run-keys.json").then(r => r.json()),
    get("/try/player/profile").then(r => r.json()).catch(() => null),
  ]);
  const key = registry.keys?.[0];
  if (registry.issuer !== location.origin || key?.algorithm !== "Ed25519" ||
      !/^[a-f0-9]{64}$/.test(key.publicKey)) throw Error("Unexpected signing authority.");
  document.querySelector("#public-key").textContent = key.publicKey;
  status.textContent = profile?.id ? "Signed in. Deposits are public and permanent."
    : "Browsing public replays. Sign in to deposit a copy.";
  mountReplayLibrary(document.querySelector("#objects"), {
    initialId: new URL(location.href).searchParams.get("id"),
    viewerId: profile?.id ?? null, pins: [key.publicKey], inspect,
    async onSelect(item) {
      const current = ++selection;
      try {
        const bundle = await openEvidence(item, key, inspect, async id =>
          new Uint8Array(await (await get("/try/replay-objects/v1/" + id)).arrayBuffer()));
        if (current !== selection) return;
        peerNotice.textContent = "";
        await replayPanel().openBundle(bundle, { enterPlayerReplay: false, autoVerify: true });
        if (current === selection) player.scrollIntoView({ block: "start" });
      } catch {
        status.textContent = "Could not open this evidence. Check the signature and the linked run.";
      }
    },
  });
}
start().catch(() => {
  status.textContent = "The replay service or its public key is unavailable on this host.";
});
