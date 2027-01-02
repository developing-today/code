import { readRunKeys } from "../club/score-proof.mjs";
import { mountReplayLibrary } from "../replay-library.mjs";
import { inspect } from "../replay-inspect.mjs";
import { createLocalRunStore, mountReplayPanel } from "../replay-viewer.mjs";
import { openEvidence, openPeerFiles } from "./evidence.mjs";
import { buildReciprocalLinks, parseReplayLibraryParams } from "./params.mjs";

export { buildReciprocalLinks, parseReplayLibraryParams };

if (typeof document !== "undefined" && typeof location !== "undefined") {
  const status = document.querySelector("#notice");
  const player = document.querySelector("#check");
  const { appId, initialId, overlay } = parseReplayLibraryParams(location.search);
  const links = buildReciprocalLinks(appId);

  if (overlay) {
    document.documentElement.dataset.replayOverlay = "1";
  }

  const navLeaderboards = document.querySelector("#nav-leaderboards");
  if (navLeaderboards) navLeaderboards.href = links.leaderboardsUrl;

  const navApp = document.querySelector("#nav-app");
  if (navApp && appId) {
    navApp.href = links.storeUrl;
    navApp.textContent = `${appId} page`;
    navApp.hidden = false;
  }

  const filterBanner = document.querySelector("#filter-banner");
  if (filterBanner && appId) {
    const label = document.createElement("span");
    label.textContent = `Filtered to app: ${appId}`;
    const clear = document.createElement("a");
    clear.href = overlay ? `${links.allReplaysUrl}?overlay=1` : links.allReplaysUrl;
    clear.textContent = "Show all replays";
    filterBanner.append(label, clear);
    filterBanner.hidden = false;
    const title = document.querySelector("#page-title");
    if (title) title.textContent = `Replays · ${appId}`;
    document.title = `${appId} replays · ID`;
  }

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
  function showRoutes(pin) {
    const details = document.querySelector("#routes");
    const commands = document.querySelector("#commands");
    if (!/^https:\/\/[a-z0-9.-]+(:[0-9]+)?$/.test(location.origin)) { details.hidden = true; return; }
    const base = "id-replay --store public-replays --pin " + pin;
    function add(label, command) {
      const title = document.createElement("p");
      title.textContent = label;
      const code = document.createElement("code");
      code.textContent = command;
      commands.append(title, code);
    }
    add("HTTPS from this site", base + " fetch --origin " + location.origin + " --mirror");
    let started = false;
    const reveal = async () => {
      if (!details.open || started) return;
      started = true;
      try {
        const { replays } = await (await get("/.well-known/id-graph")).json();
        if (replays?.schema !== "id.replay.routes/v1" ||
            replays.inventory !== location.origin + "/try/replay-objects/v1/") throw Error();
        const provider = replays.providers?.[0];
        if (!provider) return;
        const { endpoint, relay } = provider;
        if (!/^[a-f0-9]{64}$/.test(endpoint) || typeof endpoint !== "string" ||
            typeof relay !== "string" || !/^https:\/\/[a-z0-9.-]+\/$/.test(relay)) throw Error();
        add("Iroh replica via " + new URL(relay).hostname,
          base + " --relay " + relay + " --relay-only pull --peer " + endpoint + " --mirror");
      } catch {
        commands.append(document.createTextNode(" Iroh directory unavailable."));
      }
    };
    details.addEventListener("toggle", reveal);
    reveal();
  }

  async function start() {
    const [registry, profile] = await Promise.all([
      readRunKeys(path => get(path).then(r => r.json())),
      get("/try/player/profile").then(r => r.json()).catch(() => null),
    ]);
    const key = registry.keys?.[0];
    if (registry.issuer !== location.origin || key?.algorithm !== "Ed25519" ||
        !/^[a-f0-9]{64}$/.test(key.publicKey)) throw Error("Unexpected signing authority.");
    document.querySelector("#public-key").textContent = key.publicKey;
    showRoutes(key.publicKey);
    status.textContent = profile?.id ? "Signed in. Deposits are public and permanent."
      : "Browsing public replays. Sign in to sync your runs automatically.";
    mountReplayLibrary(document.querySelector("#objects"), {
      initialId,
      app: appId,
      appId,
      overlay,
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
}
