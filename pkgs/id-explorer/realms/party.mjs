import { WebWasmApp } from "../runtime.mjs";
import { peerLink, peerMode } from "../player/club/peers.mjs";
import { populate, restore, hostWorld, joinWorld } from "./party-engine.mjs";

import { hostSocial, guestSocial } from "./vale-social.mjs";
import { hostVale, guestVale } from "./vale-peers.mjs";

const $ = selector => document.querySelector(selector);
const gameName = "loomdeep-lr2";
const interval = 5000;

export function setupParty({world, show, lock, notify, presence}) {
  const key = "id.loomdeep.private.v1." + world;
  const url = new URL(location.href);
  const supplied = new URLSearchParams(url.hash.slice(1)).get("invite");
  const mode = peerMode(supplied);
  const invited = supplied !== null;
  const links = new Map();
  let game, host, guest, guestLink, saving = false, stored, running, wait;
  let town, townRaw, onTown, social, onSocial;
  const showSocial = event => onSocial?.(event);
  const socialMessage = msg => typeof msg?.kind === "string" && msg.kind.startsWith("vale-social-");
  const townKey = key + ".vale";
  const showTown = (...args) => onTown?.(...args);
  function openTown(resume) {
    try {
      if (!saving) return;
      townRaw = localStorage.getItem(townKey);
      if (!resume && townRaw !== null) {
        localStorage.removeItem(townKey);
        townRaw = null;
      }
      social = hostSocial({show:showSocial, close:disconnect});
      town = hostVale(world, townRaw === null ? null : JSON.parse(townRaw), {
        show:showTown, close:disconnect,
        save(state) {
          if (!saving || localStorage.getItem(key) !== stored || localStorage.getItem(townKey) !== townRaw)
            throw new Error("This town changed in another tab. Reopen the saved expedition.");
          const text = JSON.stringify(state);
          localStorage.setItem(townKey, text);
          townRaw = text;
        }
      });
    } catch {
      town = null;
      social?.destroy();
      social = null;
      notify("Unable to open the town save. Your expedition can continue.", true);
    }
  }
  let submitted, feedback, lastEvent;
  const status = message => { $("#partyStatus").textContent = message; };
  const saveStatus = message => { $("#saveStatus").textContent = message; };
  const guestSeat = () => Number($("#guestSeat").value);

  $("#publicRealm").href = "./?world=" + world;
  $("#partyTitle").textContent = "Private expedition · Map " + world;
  $("#partyPanel").hidden = false;
  $("#partySetup").hidden = invited;
  $("#partyJoin").hidden = !invited;
  $("#clock").textContent = "Private map";
  document.body.dataset.state = "lobby";
  if (invited) {
    $("#enterParty").disabled = !mode || supplied.split(".")[1] !== gameName;
    status($("#enterParty").disabled ? "Invalid invitation. Ask for a fresh expedition link." :
      mode === "iroh" ? "Iroh invitation · Join to connect to the host through a relay." :
      "Local invitation · Open this page in the same browser profile as the host.");
  } else {
    try {
      stored = localStorage.getItem(key);
      saving = true;
      $("#resumeParty").hidden = stored === null;
      if (stored !== null) saveStatus("A private expedition is cached locally; syncs on Launchpad when signed in.");
    } catch { saveStatus("Local storage unavailable. This game will last only until you close the tab."); }
  }

  function persist(snapshot) {
    if (!saving) return;
    try {
      if (localStorage.getItem(key) !== stored) {
        saving = false;
        saveStatus("Another tab changed this save. Automatic saving stopped in this tab.");
        return;
      }
      localStorage.setItem(key, snapshot);
      stored = snapshot;
      saveStatus("Saved here · Day " + snapshot.split("|", 3)[2]);
    } catch {
      saving = false;
      saveStatus("Could not save on this device. Keep the host open to continue.");
    }
  }

  function paint(me, seq, actor, action) {
    const record = game.records();
    const own = actor === me;
    if (own) {
      clearTimeout(wait);
      lock(false);
    }
    if (actor && action) lastEvent = {day:record.day, event:"Hall #" + actor + " · " + action};
    document.body.dataset.seat = String(me);
    document.body.dataset.event = String(seq);
    show({...record, me, capacity:record.sites.length, goal:1000, behind:0, signedIn:false,
      version:0, nextAt:0, history:lastEvent ? [lastEvent] : []}, own ? action : undefined);
    $("#partyRole").textContent = (me === 1 ? "Host" : "Guest") + " · Hall #" + me;
    if (own && submitted === action && feedback) notify(feedback);
    if (own) submitted = feedback = null;
  }

  async function start(resume) {
    if (host || invited) return;
    if (!resume && stored != null && !confirm("Replace the saved private expedition for map " + world + "?")) return;
    $("#startParty").disabled = $("#resumeParty").disabled = true;
    status("Opening the caverns…");
    try {
      game = await open();
      if (resume) restore(game, world, stored);
      else populate(game, Number($("#partySize").value));
      host = hostWorld(game, (snapshot, seq, seat, action) => {
        persist(snapshot);
        paint(1, seq, seat, action);
      }, online => {
        for (const [id, peer] of links) {
          if (!online.includes(id) || peer.connected) continue;
          clearTimeout(peer.deadline);
          peer.connected = true;
          town?.attach(id, peer.link.send);
          social?.attach(id, peer.link.send);
          status("Hall #" + id + " connected via " + (peer.channel === "iroh" ? "Iroh." : "a local tab."));
        }
        peers();
        presence(online);
      });
      paint(1, 0);
      presence([1]);
      if (!resume) persist(game.snapshot());
      openTown(resume);
      $("#partySetup").hidden = true;
      $("#partyHost").hidden = false;
      status("You control time. Invite a friend to take a neighboring hall.");
      peers();
    } catch {
      status("Could not open this map. Check the game files or try again. The stored game was kept.");
      $("#startParty").disabled = $("#resumeParty").disabled = false;
    }
  }

  async function open() {
    const response = await fetch("./realm.wasm", {cache:"no-store"});
    if (!response.ok) throw new Error("Missing rules");
    return WebWasmApp.instantiate(await response.arrayBuffer(), world);
  }

  function peers() {
    const selected = links.get(guestSeat());
    const joined = [...links.values()].filter(p => p.connected).length;
    $("#partyPeers").textContent = joined + "/3 connected";
    for (const opt of $("#guestSeat").options) {
      const peer = links.get(Number(opt.value));
      opt.textContent = "Hall #" + opt.value + (peer ? peer.connected ? " · Playing" : peer.session ? " · Syncing" : " · Waiting" : " · Free");
    }
    $("#inviteFriend").disabled = !!selected;
    $("#disconnectSeat").disabled = !selected;
    $("#disconnectSeat").textContent = selected?.connected ? "Disconnect" : "Cancel invite";
    $("#channel").disabled = !!selected;
    $("#inviteBox").hidden = !selected?.url;
    $("#inviteURL").value = selected?.url || "";
  }

  function disconnect(seat) {
    const peer = links.get(seat);
    if (!peer) return;
    links.delete(seat);
    town?.detach(seat);
    social?.detach(seat);
    clearTimeout(peer.deadline);
    peer.session?.detach();
    peer.link.close();
    peers();
  }

  function offer() {
    const seat = guestSeat();
    if (!host || links.has(seat)) return;
    const peer = {};
    links.set(seat, peer);
    const channel = $("#channel").value;
    peer.channel = channel;
    peers();
    status(channel === "iroh" ? "Connecting to Iroh…" : "Preparing a local invitation…");
    peer.link = peerLink({
      game:gameName, mode:channel,
      onInvite(code) {
        if (links.get(seat) !== peer) return;
        peer.url = new URL("./?world=" + world + "&party=1#invite=" + code, location.href).href;
        status("Invite ready for hall #" + seat + ". Share only with the intended player.");
        peers();
      },
      onOpen() {
        if (links.get(seat) !== peer) return;
        peer.url = "";
        peer.deadline = setTimeout(() => peer.link.close("Map transfer timed out."), 20000);
        peer.session = host.attach(seat, peer.link);
        status("Sending the map to hall #" + seat + "…");
        peers();
      },
      onMessage(msg) {
        if (links.get(seat) !== peer) return;
        if (typeof msg?.kind === "string" && msg.kind.startsWith("vale-")) {
          if (!peer.connected || !town) return disconnect(seat);
          if (socialMessage(msg)) social?.receive(seat, msg);
          else town.receive(seat, msg);
        } else peer.session?.receive(msg);
      },
      onClose(reason) {
        if (links.get(seat) !== peer) return;
        disconnect(seat);
        status("Hall #" + seat + " · " + reason);
      },
    });
  }

  function closed(reason) {
    clearTimeout(wait);
    guest = guestLink = null;
    social?.destroy();
    social = null;
    town = null;
    $("#valeGate").hidden = true;
    showTown(null, reason + " Return to Realms to reconnect.", true, false);
    submitted = feedback = null;
    lock(true);
    presence([]);
    $("#leaveParty").hidden = true;
    document.body.dataset.state = "disconnected";
    $("#clock").textContent = "Disconnected";
    status(reason + " Ask the host for a new link to the same hall.");
    $("#enterParty").disabled = false;
  }

  async function enter() {
    if (!invited || guestLink || $("#enterParty").disabled) return;
    $("#enterParty").disabled = true;
    status("Joining the expedition…");
    try { game = await open(); }
    catch { closed("Could not load the game."); return; }
    guestLink = peerLink({
      game:gameName, invite:supplied,
      onOpen() {
        status("Receiving the map…");
        wait = setTimeout(() => guestLink?.close(), 20000);
        guest = joinWorld(game, world, guestLink, (me, seq, seat, action) => {
          if (seat == null) {
            social ??= guestSocial({seat:me, send:guestLink.send, show:showSocial, close:() => guestLink?.close()});
            town ??= guestVale({world, seat:me, send:guestLink.send, show:showTown, close:() => guestLink?.close()});
            clearTimeout(wait);
            lock(false);
            $("#partyJoin").hidden = true;
            $("#leaveParty").hidden = false;
            status("Connected by " + (mode === "iroh" ? "Iroh" : "local tab") + ". The host controls time and saves.");
          }
          paint(me, seq, seat, action);
        }, kind => {
          clearTimeout(wait);
          submitted = feedback = null;
          lock(false);
          notify(kind === "stale" ? "The map changed. Check it and send again." : "No change. Check range and supplies.", true);
        }, presence);
      },
      onMessage(msg) {
        if (socialMessage(msg)) social?.receive(msg);
        else if (typeof msg?.kind === "string" && msg.kind.startsWith("vale-")) town?.receive(msg);
        else guest?.receive(msg);
      },
      onClose:closed,
    });
  }

  function pause() {
    clearInterval(running);
    running = null;
    $("#autoRun").textContent = "Run · 5s";
    $("#autoRun").setAttribute("aria-pressed","false");
  }
  function tick(days) {
    if (!host) return;
    try { host.next(days); }
    catch { pause(); status("Time paused. Reload the last save to continue."); }
  }
  $("#startParty").onclick = () => start(false);
  $("#resumeParty").onclick = () => start(true);
  $("#enterParty").onclick = enter;
  $("#leaveParty").onclick = () => guestLink?.close();
  $("#guestSeat").onchange = peers;
  $("#inviteFriend").onclick = offer;
  $("#disconnectSeat").onclick = () => {
    const seat = guestSeat();
    disconnect(seat);
    status("Hall #" + seat + " is free for a fresh invitation.");
  };
  $("#copyInvite").onclick = async () => {
    const input = $("#inviteURL");
    try { await navigator.clipboard.writeText(input.value); status("Private link copied."); }
    catch { input.select(); status("Select and copy the link."); }
  };
  $("#nextDay").onclick = () => tick(1);
  $("#nextSeason").onclick = () => tick(12);
  $("#autoRun").onclick = () => {
    if (running) return pause();
    running = setInterval(() => tick(1), interval);
    $("#autoRun").textContent = "Pause";
    $("#autoRun").setAttribute("aria-pressed","true");
  };
  document.addEventListener("visibilitychange", () => {
    if (document.hidden && running) {
      pause();
      status("Paused while the host was away. Select Run to resume.");
    }
  });
  // A second invitation for the same map can be a fragment-only
  // navigation. Never reuse an earlier guest connection for that seat.
  window.addEventListener("hashchange", () => {
    const next = new URLSearchParams(location.hash.slice(1)).get("invite");
    if (next === supplied) return;
    if (host) {
      history.replaceState(null, "", url.href);
      status("This tab hosts a world. Open invitations in a different tab.");
      return;
    }
    location.reload();
  });
  window.addEventListener("pagehide", () => {
    pause();
    for (const seat of links.keys()) disconnect(seat);
    guestLink?.close();
  });
  return {
    openVale(cb, events) { onTown = cb; onSocial = events; return town?.open(); },
    sayVale(text) { return social?.say(text); },
    moveVale(x,y,look) { social?.move(x,y,look); },
    playVale(cmd) { return town?.play(cmd); },
    closeVale() { onTown = onSocial = null; social?.leave(); },
    play(command, success) {
      submitted = command;
      feedback = success;
      if (host) {
        if (!host.play(command)) {
          submitted = feedback = null;
          notify("No change. Check the order, range and supplies.", true);
        }
      } else if (guest && guest.play(command)) {
        lock(true);
        wait = setTimeout(() => guestLink?.close(), 20000);
      } else notify("Join with a fresh invitation before issuing orders.", true);
    },
  };
}
