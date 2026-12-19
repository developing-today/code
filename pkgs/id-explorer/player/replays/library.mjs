import { mountReplayLibrary } from "../replay-library.mjs";
import { inspect } from "../replay-inspect.mjs";
import { createLocalRunStore, mountReplayPanel } from "../replay-viewer.mjs";
import { openEvidence } from "./evidence.mjs";

const status = document.querySelector("#notice");
const player = document.querySelector("#check");
const get = async path => {
  const res = await fetch(path, { mode: "same-origin", credentials: "same-origin", redirect: "error", cache: "no-store" });
  if (!res.ok) throw Error("Unable to retrieve evidence.");
  return res;
};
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
  let panel, selection = 0;
  mountReplayLibrary(document.querySelector("#objects"), {
    initialId: new URL(location.href).searchParams.get("id"),
    viewerId: profile?.id ?? null, pins: [key.publicKey], inspect,
    async onSelect(item) {
      const current = ++selection;
      try {
        const bundle = await openEvidence(item, key, inspect, async id =>
          new Uint8Array(await (await get("/try/replay-objects/v1/" + id)).arrayBuffer()));
        if (current !== selection) return;
        panel ??= mountReplayPanel({ standaloneRoot: player, hosted: true,
          runStore: createLocalRunStore(), title: "Public replay" });
        await panel.openBundle(bundle, { enterPlayerReplay: false, autoVerify: true });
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
