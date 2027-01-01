import {personBadge} from "../community/people.mjs";
import {accountIdSetting,accountSuffix,showAccountIds} from "../player/club/identity.mjs";
// A device key survives sign-in changes. Private save access never grants
// a posting session. Linking always requires both proofs and user review.
import { rememberSignOut } from "./device-id.mjs";
import {PairingStartGate, pairingErrorKind, pairingErrorMessage, recoverPairingApproval} from "./pairing-recovery.mjs";

const android=typeof navigator!=="undefined" && /IDLaunchpadAndroid\//.test(navigator.userAgent);
const picker=android && document.documentElement.dataset.androidGoogle==="ready" && /\bIDGoogle\/1\b/.test(navigator.userAgent) && typeof location!=="undefined" && location.pathname==="/try/store/";
const pairingStartGate=new PairingStartGate();

function waitBeforePairingStart(button,error) {
  const delay=pairingStartGate.remainingMs();
  button.disabled=true;
  error.textContent="Too many active Launchpad requests. Wait a few minutes before trying again.";
  setTimeout(()=>{
    if (button.isConnected && pairingStartGate.canStart()) button.disabled=false;
  },delay);
}

export const STREAMER_MODE_KEY="id.streamerMode";
export function isStreamerMode() {
  try {
    const raw=localStorage.getItem(STREAMER_MODE_KEY);
    return raw==="1" || raw==="true";
  } catch { return false; }
}
export function setStreamerMode(on) {
  const enabled=!!on;
  try { localStorage.setItem(STREAMER_MODE_KEY,enabled?"1":"0"); } catch {}
  try {
    if (typeof window!=="undefined" && typeof window.dispatchEvent==="function" && typeof CustomEvent==="function") {
      window.dispatchEvent(new CustomEvent("id-streamer-mode",{detail:{enabled}}));
    }
  } catch {}
  return enabled;
}
export function maskId(){ return ""; }
export function maskName(){ return "Player"; }
const shownId=id=>showAccountIds()?id:"";

function googleButton() {
  const link=document.createElement("a");
  link.id="android-google";
  link.href="/try/store/?native-google=1";
  const image=document.createElement("img");
  image.width=180;
  image.height=40;
  image.alt="Sign in with Google";
  image.src="/try/store/google-android.png";
  image.onerror=()=>link.textContent=image.alt;
  link.append(image);
  return link;
}

// A hint to other tabs to recheck their cookies. Never publish an account,
// session identifier, credential or authentication result.
function changed() {
  try { localStorage.setItem("id.launchpad.auth-changed",crypto.randomUUID()); } catch {}
}
async function clearShellCache() {
  if (typeof caches === "undefined" || typeof caches.keys !== "function") return;
  try {
    const keys = await caches.keys();
    await Promise.all(keys.filter((k) => /^id-launchpad-shell-v\d+$/.test(k)).map((k) => caches.delete(k)));
  } catch {}
}
async function signedIn(id,ticket) {
  // Verify the session in the same cookie jar the player will use. A
  // successful credential exchange alone does not prove cookie acceptance.
  const who=await fetch("/try/player/profile",{cache:"no-store"});
  if (!who.ok || (await who.json()).id!==id)
    throw new Error("Launchpad couldn’t confirm the signed-in ID. Check that cookies are enabled and try again.");
  rememberSignOut(false);
  changed();
  await clearShellCache();
  const approveTicket=typeof location!=="undefined" ? new URLSearchParams(location.search).get("approve-link") : "";
  if (ticket) location.replace("/try/store/?android="+ticket);
  else if (android && location.pathname==="/try/store/") {
    const next=/^[a-f0-9]{64}$/.test(approveTicket||"")
      ? "/try/store/?connected=1&approve-link="+encodeURIComponent(approveTicket)
      : "/try/store/?connected=1";
    location.replace(next);
  }
  else location.reload();
}

// Tell same-page readers when a request can replace the session. Do
// not include a command, credential, identity or result in the event.
async function auth(command, changesSession = ["switch","logout","android-finish"].includes(command.op)) {
  if (!changesSession) return requestAuth(command);
  const notify = name => globalThis.window?.dispatchEvent?.(new Event(name));
  notify("id-session-pending");
  let changed = false;
  try {
    const result = await requestAuth(command);
    // Android polls can succeed before a browser has approved sign-in.
    changed = command.op !== "android-finish" || !!result.id;
    return result;
  } finally {
    notify(changed ? "id-account-changed" : "id-session-recheck");
  }
}
async function requestAuth(command) {
  const res = await fetch("/try/store/auth",{method:"POST",referrerPolicy:"same-origin",
    headers:{"content-type":"application/json"},body:JSON.stringify(command)});
  const value = await res.json();
  if (!res.ok) {
    const failure=new Error(value.error || "Could not sign in.");
    failure.code=value.code;
    failure.status=res.status;
    failure.retryAfterSeconds=value.retryAfterSeconds;
    throw failure;
  }
  if (["logout","switch","unlink"].includes(command.op)) {
    changed();
    await clearShellCache();
  }
  return value;
}
export function accountDialog({androidApproval="",browser=false,switchFrom}={}) {
  const ticket=/^[a-f0-9]{64}$/.test(androidApproval) ? androidApproval : "";
  proof(undefined,undefined,undefined,ticket,undefined,switchFrom);
  if (android && browser) document.getElementById("android-begin")?.click();
}

function proof(step,owner,approval,androidApproval=false,verified,switchFrom) {
  const modal = document.querySelector("#modal"), box = document.querySelector("#form");
  box.innerHTML = '<h2>Sign in to publish</h2><p>Keep your publisher ID by signing in with the same passkey on your next visit.</p>'+
    '<div class="actions"><button id="login" class="primary">Use a passkey</button><button id="register">Create a publisher ID</button></div>'+
    '<details><summary>Use an existing Ed25519 ID</summary>'+
    '<p>Use your own signer to sign the exact UTF-8 message below, with no extra newline. Enter only your public ID and signature.</p>'+
    '<button id="challenge">Get message</button><div hidden id="proof"><textarea readonly rows="4" aria-label="Sign-in message"></textarea>'+
    '<label>Public key in hex<input id="pub" autocomplete="off"></label><label>Signature in hex<input id="sig" autocomplete="off"></label>'+
    '<button id="confirm-key">Verify ID</button></div></details><p role="alert" id="form-error"></p>';
  const $ = selector=>box.querySelector(selector);
  const start = op=>auth({op,step,owner,approval});
  if (androidApproval) {
    $("h2").textContent = "Sign in to connect Android";
    $("p").textContent = "Choose your Launchpad ID. Then enter the code shown in the app and approve the connection.";
  } else if (!step && location.pathname==="/try/store/") {
    $("h2").textContent = "Sign in to Launchpad";
    $("p").textContent = "Signing in keeps your device ID and its saves separate. Use Linked IDs to connect accounts later.";
  }
  if (step) {
    $("h2").textContent = step==="verify" ? "1 · Confirm your signed-in ID" : "2 · Prove your other ID";
    if (step!=="verify") $("p").textContent="Choose a different account that you own. You’ll review both IDs before they can access each other.";
    $("p").style.overflowWrap = "anywhere";
    $("#register").hidden = step==="verify";
  }
  // Sign-in can remain open while privacy changes in another tab.
  const instruction=$("p");
  let refreshDevice;
  watchAccountPanel(()=>{
    if (step==="verify") instruction.textContent="Use the same sign-in method for this account"+
      accountSuffix(owner)+". This prevents accidental links on shared devices.";
    refreshDevice?.();
  });
  let current, pending=false;
  const run = fn=>async e=>{
    if (pending) return;
    const button = e.currentTarget;
    const error = $("#form-error");
    pending = button.disabled = true;
    error.textContent = "";
    let keepDisabled=false;
    try { await fn(); }
    catch (err) {
      if (pairingErrorKind(err)==="rate-limited") {
        pairingStartGate.blockFor(err.retryAfterSeconds);
        waitBeforePairingStart(button,error);
        keepDisabled=true;
      } else {
        error.textContent = err instanceof TypeError ? "Could not reach Launchpad. Check your connection and try again."
          : err.message || "Please try again.";
      }
    }
    finally { pending=false; button.disabled=keepDisabled || (button.id==="android-begin" && !pairingStartGate.canStart()); }
  };
  async function finish(ticket,response) {
    // Proofs for linking or verification do not replace the active account.
    const result = await auth({op:"finish",ticket,response}, !verified && !step);
    if (verified) await verified(result.approval);
    else if (step==="verify") proof("second",owner,result.approval);
    else if (step==="second") review(owner,result);
    else await signedIn(result.id,androidApproval);
  }
  for (const op of ["register","login"]) {
    $("#"+op).onclick = run(async ()=>{
      if (!window.PublicKeyCredential?.parseCreationOptionsFromJSON)
        throw new Error("Use an up-to-date browser with passkeys or sign in with your Ed25519 ID.");
      const {options,ticket} = await start(op);
      const cred = op === "register" ?
        await navigator.credentials.create({publicKey:PublicKeyCredential.parseCreationOptionsFromJSON(options)}) :
        await navigator.credentials.get({publicKey:PublicKeyCredential.parseRequestOptionsFromJSON(options)});
      await finish(ticket,cred.toJSON());
    });
  }
  $("#challenge").onclick = run(async ()=>{
    current = await start("key");
    $("#proof").hidden = false;
    $("textarea").value = current.options.challenge;
    $("#sig").value = "";
  });
  $("#confirm-key").onclick = run(()=>finish(current.ticket,{
    id:$("#pub").value.trim().toLowerCase().replace(/^u-/,""),
    signature:$("#sig").value.trim().toLowerCase(),
  }));
  const choices = $(".actions");
  const begin = document.createElement("button");
  begin.type = "button";
  if (android) {
    choices.replaceChildren();
    if (!step) {
      $("h2").textContent = "Sign in to Launchpad";
      $("p").textContent = "Choose an account. Your device ID keeps its saves.";
      choices.classList.add("account-choices");
      if (picker) choices.append(googleButton());
      begin.textContent = picker ? "Use Google or a passkey in your browser" : "Sign in with Google or a passkey";
      begin.className = picker ? "" : "primary";
      begin.id = "android-begin";
      begin.onclick = run(async ()=>{
        if (!pairingStartGate.canStart()) {
          waitBeforePairingStart(begin,$("#form-error"));
          return;
        }
        const request = await auth({op:"android-start",owner:switchFrom});
        if (begin.isConnected && modal.open) pair(request,undefined,switchFrom);
      });
      choices.append(begin);
    }
  }
  if (android || location.protocol==="https:") {
    const device=document.createElement("button"), note=document.createElement("p");
    device.type="button";
    device.id="device-id";
    device.className=android && !step ? "" : "primary";
    device.textContent="Checking this device…";
    device.disabled=true;
    note.id="device-info";
    device.setAttribute("aria-describedby",note.id);
    if (android && !step) choices.insertBefore(device,picker ? begin : null);
    else choices.prepend(device);
    choices.after(note);
    const active=()=>device.isConnected && modal.open;
    import("/try/store/device-id.mjs").then(async provider=>{
      const id=await provider.ensureDeviceID();
      if (!active()) return;
      if (step && (step==="verify") !== (owner==="u-"+id)) {
        device.remove();
        if (android) note.textContent = step==="verify"
          ? "In Linked IDs, choose Link device ID with Google or a passkey to verify your account."
          : "Sign with a different ID below.";
        else note.remove();
        return;
      }
      refreshDevice=()=>{
        const deviceTag=accountSuffix(id);
        device.textContent=androidApproval ? "Use this browser’s ID"+deviceTag
          : (step ? "Confirm" : "Sign in")+" with device ID"+deviceTag;
      };
      refreshDevice();
      note.textContent=androidApproval ? "This browser has its own ID, separate from your Android device ID." :
        "Your device ID keeps private saves while signed out. Anyone using this profile can use it. "+
        "Clearing the app or browser data can permanently remove access. Link a second ID for recovery.";
      device.disabled=false;
      device.onclick=run(async ()=>{
        begin.disabled=true;
        try {
          if (!active()) return;
          const {ticket,options}=await start("key");
          const response=await provider.deviceResponse(id,options.challenge,step,owner);
          if (active()) await finish(ticket,response);
        } finally { begin.disabled=false; }
      });
    }).catch(()=>{
      if (!active()) return;
      note.textContent="Device sign-in is unavailable. Check your connection and storage, or use an existing ID.";
      if (step) device.remove();
      else {
        device.textContent="Retry device sign-in";
        device.disabled=false;
        device.onclick=()=>{
          const approveTicket=typeof location!=="undefined" ? new URLSearchParams(location.search).get("approve-link") : "";
          const query=androidApproval
            ? "android="+androidApproval
            : (/^[a-f0-9]{64}$/.test(approveTicket||"")
              ? "account=1&approve-link="+encodeURIComponent(approveTicket)
              : "account=1");
          location.replace("/try/store/?"+query);
        };
      }
    });
  }
  if (!android) {
    const mount=document.createElement("div");
    mount.id="google";
    choices.before(mount);
    const connect=async()=>{
      try {
        const methods=await auth({op:"methods"});
        if (!mount.isConnected || !modal.open) return;
        if (!methods.google) { mount.remove(); return; }
        const {mountGoogle}=await import("/try/store/google.mjs");
        if (mount.isConnected && modal.open)
          await mountGoogle(mount,methods,()=>start("google"),finish,step,()=>proof("verify",owner));
      } catch {
        if (!mount.isConnected || !modal.open) return;
        const retry=document.createElement("button");
        retry.type="button";
        retry.textContent="Retry Google sign-in";
        retry.onclick=connect;
        mount.replaceChildren(retry);
      }
    };
    connect();
  }
  if (!modal.open) modal.showModal();
}
export async function signOut() {
  try {
    rememberSignOut(true);
    await auth({op:"logout"});
  } finally {
    await clearShellCache();
  }
  location.reload();
}

let accountListeners;
function watchAccountPanel(syncPrivacy) {
  accountListeners?.abort();
  const listeners=accountListeners=new AbortController();
  const {signal}=listeners;
  document.querySelector("#modal").addEventListener("close",()=>listeners.abort(),{once:true,signal});
  window.addEventListener("id-streamer-mode",syncPrivacy,{signal});
  window.addEventListener("id-account-ids",syncPrivacy,{signal});
  window.addEventListener("pageshow",syncPrivacy,{signal});
  window.addEventListener("storage",event=>{
    if(!event.key || event.key===STREAMER_MODE_KEY || event.key==="id.showAccountIds")syncPrivacy();
  },{signal});
  syncPrivacy();
}
function panel(title) {
  accountListeners?.abort();
  const modal = document.querySelector("#modal"), box = document.querySelector("#form");
  box.replaceChildren();
  const add = (tag,text)=>{
    const el = document.createElement(tag);
    el.textContent = text;
    if (tag==="code") {
      el.style.display = "block";
      el.style.overflowWrap = "anywhere";
    }
    box.append(el);
    return el;
  };
  add("h2",title);
  const error = add("p","");
  error.id = "form-error";
  error.role = "alert";
  const button = (id,title,action,onError)=>{
    const b = add("button",title);
    b.type = "button";
    b.id = id;
    b.onclick = async ()=>{
      b.disabled = true;
      let keepDisabled=false;
      try { await action(); }
      catch (e) {
        if (onError) keepDisabled=onError(e,b)===true;
        else {
          error.textContent=pairingErrorMessage(e);
          if (pairingErrorKind(e)==="rate-limited") {
            pairingStartGate.blockFor(e.retryAfterSeconds);
            waitBeforePairingStart(b,error);
            keepDisabled=true;
          }
        }
      }
      finally { b.disabled = keepDisabled || (id==="link-device" && !pairingStartGate.canStart()); }
    };
    return b;
  };
  if (!modal.open) modal.showModal();
  return {add,button,error};
}

function review(owner,{peer,approval}) {
  const {add,button} = panel("3 · Review access");
  add("p","Either sign-in can access both IDs, including private saves, libraries, publishing and posting. Link only IDs that belong to you.");
  add("div","").append(personBadge(owner));
  add("p","and");
  add("div","").append(personBadge(peer));
  add("p","Your saves, releases and libraries stay with their original IDs. Switch IDs to open them. You can disconnect later.");
  button("confirm-link","Link these IDs",async()=>{
    await auth({op:"connect",owner,peer,approval});
    await manageIDs(owner);
  }).className = "primary";
  button("cancel-link","Cancel",()=>manageIDs(owner));
}

export async function manageIDs(owner,connected=false) {
  const {add,button,error} = panel(connected ? "Signed in to Launchpad" : "Your account");
  add("p",connected ? "Use Close to return to your app. Your active ID is" : android ? "Signed in to this app" : "Active ID");
  const ownerCode=add("code",shownId(owner));
  const maskedCodes=[[ownerCode,owner]];
  const relationshipLabels=[];
  let deviceNoteEl=null,deviceIdRaw="";
  const streamerLabel=document.createElement("label");
  streamerLabel.className="id-check";
  const streamerToggle=document.createElement("input");
  streamerToggle.type="checkbox";
  streamerToggle.id="streamer-mode-toggle";
  streamerToggle.checked=isStreamerMode();
  const ids=accountIdSetting();
  streamerToggle.onchange=()=>setStreamerMode(streamerToggle.checked);
  // A profile can change either preference while this dialog stays open.
  // Read both together so a stale checkbox cannot disable streamer mode.
  function syncPrivacy(){
    streamerToggle.checked=isStreamerMode();
    ids.firstChild.disabled=streamerToggle.checked;
    ids.firstChild.checked=showAccountIds();
    for (const [el,raw] of maskedCodes) el.textContent=shownId(raw);
    for (const [node,label,list] of relationshipLabels)
      node.textContent=label+list.map(x=>shownId(x)||"linked ID").join(", ");
    if (deviceNoteEl && deviceIdRaw) {
      deviceNoteEl.textContent="Device ID"+accountSuffix(deviceIdRaw)+" keeps its own saves. "+
        (android ? "Use the browser link above to connect it." : "Choose Link another ID, then confirm with your device ID as the second method.");
    }
  }
  watchAccountPanel(syncPrivacy);
  streamerLabel.append(streamerToggle," Streamer mode (hide true names and IDs)");
  const identity=add("details","");
  identity.className="account-details";
  const identityTitle=document.createElement("summary");
  identityTitle.textContent="ID and privacy";
  identity.append(identityTitle,personBadge(owner,owner),ownerCode,streamerLabel,ids);
  const methods=add("div","");
  methods.className="account-choices";
  identity.before(methods);
  // A plain sign-in changes the active ID. Sharing access is always
  // a separate operation requiring both proofs and an explicit review.
  const hasProfile=document.body.hasAttribute("data-people");
  if (hasProfile) {
    const profileBtn=button("edit-profile","My profile & linked accounts",async()=>{
      const people=await import("../community/people.mjs");
      await people.inspectPerson(owner,owner);
    });
    profileBtn.className="primary";
    methods.append(profileBtn);
  }
  if (picker) methods.append(googleButton());
  const other=button("other-signin",picker ? "Other sign-in options" : "Switch to a different account",
    ()=>accountDialog({switchFrom:owner,browser:android && !picker}));
  if (!picker && !hasProfile) other.className="primary";
  methods.append(other);
  const help=add("p","Signing in switches accounts. Choose Link to keep access to both IDs.");
  methods.after(help);
  try {
    const {root,peers,links:linkMeta,readOnly} = await auth({op:"ids",owner});
    if (!error.isConnected) return;
    const metaByPeer=new Map(Array.isArray(linkMeta) ? linkMeta.map(item=>[item.peer,item]) : []);
    if (readOnly || owner!==root) {
      add("p","Viewing a switched account (read-only). Switch back to your primary ID to manage links.");
    } else {
      if (android) {
        const link=button("link-device","Link device ID with Google or a passkey",async()=>{
          if (!pairingStartGate.canStart()) {
            waitBeforePairingStart(link,error);
            return;
          }
          const provider=await import("/try/store/device-id.mjs");
          const device=await provider.ensureDeviceID();
          const request=await auth({op:"android-link-start",owner,peer:"u-"+device});
          if (link.isConnected && link.closest("dialog")?.open) pair(request,{owner,device,provider});
        });
        link.className="link-action";
      }
      button("link-id",android ? "Link an external Ed25519 ID" : "Link another ID",()=>proof("verify",owner))
        .className="";
    }
    if (android) button("app-signout","Sign out of this app",signOut);
    let device;
    try {
      const provider=await import("/try/store/device-id.mjs");
      device="u-"+await provider.ensureDeviceID();
    } catch { /* Existing links also work without local key storage. */ }
    if (!error.isConnected) return;
    if (device===owner) identity.append(add("p","Link another ID to recover these saves on other devices."));
    else if (device && !peers.includes(device) && device!==root && owner===root) {
      deviceIdRaw=device;
      deviceNoteEl=add("p","Device ID"+accountSuffix(device)+" keeps its own saves. "+
        (android ? "Use the browser link above to connect it." : "Choose Link another ID, then confirm with your device ID as the second method."));
    }
    if (deviceNoteEl) identity.append(deviceNoteEl);
    for (const [i,peer] of [root,...peers].entries()) {
      if (peer===owner) continue;
      const meta=metaByPeer.get(peer);
      const heading=add("h3",peer===device ? "Device ID" : peer===root ? "Signed in with" : "Linked ID");
      if (meta?.relation) {
        const badge=document.createElement("span");
        badge.className="link-meta-badge";
        badge.textContent=meta.relation.replaceAll("_"," ");
        heading.append(badge);
      }
      add("div","").append(personBadge(peer,owner));
      if (meta?.note) add("p",meta.note);
      if (meta?.supersedes?.length) relationshipLabels.push([add("p",""),"Supersedes → ",meta.supersedes]);
      if (meta?.supersededBy?.length) relationshipLabels.push([add("p",""),"Superseded by ← ",meta.supersededBy]);
      maskedCodes.push([add("code",shownId(peer)),peer]);
      button("switch-"+i,"Switch to this ID",async()=>{
        await auth({op:"switch",peer,owner});
        location.reload();
      });
      if (root===owner && !readOnly) button("unlink-"+i,"Disconnect",async()=>{
        if (!confirm("Remove access in both directions? This closes switched sessions, keeping both IDs and their data.")) return;
        await auth({op:"unlink",owner,peer});
        await manageIDs(owner);
      });
    }
    syncPrivacy();
  } catch(e) { error.textContent=e.message; }
}


// Keep the verifier in the originating WebView closure. Neither browser
// credentials nor publisher cookies cross an intent or a JavaScript bridge.
function pair({ticket,verifier,code},linking,switchFrom) {
  const {add,button,error}=panel(linking ? "Link your device ID" : "Connect this Android app");
  if (linking) {
    add("p","Link only to your own Google, passkey or browser account. You’ll review both IDs before linking.");
    const id="u-"+linking.device;
    add("div","").append(personBadge(id,linking.owner));
    const deviceCode=add("code","");
    watchAccountPanel(()=>{deviceCode.textContent=shownId(id);});
  }
  add("p","Choose your account in the browser, then enter this code. It expires in three minutes.");
  const pin=add("h2",code);
  pin.id="android-code";
  const link=add("a","Continue with Google or a passkey");
  link.href="/try/store/?android="+ticket;
  link.className="primary";
  link.id="android-open";
  const progress=add("p","Return here after approving. Launchpad will check automatically.");
  progress.setAttribute("role","status");
  const modal=document.querySelector("#modal");
  // Custom tabs normally resume the WebView on return. Split screen,
  // ChromeOS and some OEM browsers never deliver that focus change.
  // Start a bounded check only after a real tap, without moving credentials
  // across the browser boundary. The server still requires explicit approval.
  let busy=false,connected,started=false,stopped=false,timer;
  let delay=1200;
  const deadline=Date.now()+180000;
  const active=()=>pin.isConnected && modal.open;
  function schedule() {
    clearTimeout(timer);
    if (!started || stopped || document.hidden || !active()) return;
    const remaining=deadline-Date.now();
    if (remaining<=0) {
      progress.textContent="The code has expired. Go back to request another.";
      return;
    }
    timer=setTimeout(()=>check(false),Math.min(delay,remaining));
    delay=Math.min(10000,delay*2);
  }
  link.addEventListener("click",event=>{
    if (!event.isTrusted || started || stopped) return;
    started=true;
    progress.textContent="Waiting for browser approval…";
    schedule();
  });
  async function check(manual) {
    if (busy || !active() || (!manual && (stopped || document.hidden))) return;
    clearTimeout(timer);
    busy=back.disabled=true;
    try {
      if (connected) return await signedIn(connected);
      const result=await auth({op:linking ? "android-link-poll" : "android-finish",
        owner:linking?.owner,response:{verifier}});
      if (!active()) return;
      error.textContent="";
      if (result.id) {
        stop();
        connected=result.id;
        link.hidden=true;
        progress.textContent="Approved. Checking your account…";
        done.textContent="Check signed-in account";
        await signedIn(connected);
      }
      else if (linking && result.challenge) {
        stop();
        reviewDeviceLink(linking,verifier,result);
      } else if (manual) error.textContent="Waiting for approval in your browser.";
    } catch (e) {
      if (!active()) return;
      if (e.status>=400 && e.status<500) stop();
      if (connected) progress.textContent="Approved. Check your account again to finish.";
      if (manual || stopped) error.textContent=e.message;
    } finally {
      busy=back.disabled=false;
      schedule();
    }
  }
  const resume=()=>{
    if (document.hidden) clearTimeout(timer);
    else if (started) check(false);
  };
  function stop() {
    stopped=true;
    clearTimeout(timer);
    document.removeEventListener("visibilitychange",resume);
    window.removeEventListener("focus",resume);
    modal.removeEventListener("close",stop);
  }
  const done=button("android-finish",linking ? "Review link" : "Check approval",()=>check(true));
  const back=button("android-back",linking ? "Back to Linked IDs" : "Back to sign-in options",async()=>{
    if (busy) return;
    stop();
    if (linking) return manageIDs(linking.owner);
    if (connected) {
      await clearShellCache();
      return location.replace("/try/store/?account=1");
    }
    accountDialog({switchFrom});
  });
  document.addEventListener("visibilitychange",resume);
  window.addEventListener("focus",resume);
  modal.addEventListener("close",stop,{once:true});
}

function accessNotice(add,device,peer) {
  add("p","Android device ID");
  add("div","").append(personBadge(device));
  add("p","Browser account");
  add("div","").append(personBadge(peer));
  add("p","Either ID can open both sets of private saves and libraries, publish and post. Anyone with access to the app can use these IDs. Link only accounts and devices you own.");
}

function reviewDeviceLink({device,owner,provider},verifier,{peer,challenge}) {
  const {add,button}=panel("Review access");
  accessNotice(add,"u-"+device,peer);
  const confirm=button("confirm-link","Link these IDs",async()=>{
    const signed=await provider.deviceResponse(device,challenge,"second",peer);
    if (!confirm.isConnected || !confirm.closest("dialog")?.open) return;
    await auth({op:"android-link-connect",owner,peer,response:{...signed,verifier}});
    await manageIDs(owner);
  });
  confirm.className="primary";
  button("cancel-link","Cancel",()=>manageIDs(owner));
}

function approveDeviceLink(ticket,owner,device) {
  const {add,button}=panel("Review access");
  accessNotice(add,device,owner);
  button("verify-link","Verify account to approve",()=>proof("verify",owner,undefined,false,async approval=>{
    await auth({op:"android-link-approve",ticket,owner,approval});
    history.replaceState(null,"",location.pathname);
    panel("Account verified").add("p","Close this tab and review the link in ID Launchpad to finish.");
  })).className="primary";
  button("cancel-link","Cancel",()=>location.replace(location.pathname));
}

export async function approveAndroid(ticket,owner) {
  const checking=panel("Checking Android request…");
  const choose=()=>accountDialog({androidApproval:ticket});
  const change=button=>button("android-change","Use Google or a different ID",choose);
  let link;
  try { ({link}=await auth({op:"android-purpose",ticket,owner})); }
  catch (e) {
    if (!checking.error.isConnected || !checking.error.closest("dialog")?.open) return;
    checking.error.textContent=e.message;
    change(checking.button);
    return;
  }
  if (!checking.error.isConnected || !checking.error.closest("dialog")?.open) return;
  const {add,button,error}=panel(link ? "Link an Android ID" : "Sign in on Android");
  add("p",link ? "Check the browser ID below. You’ll review both IDs before approving." :
    "Approve only the ID Launchpad app on your own phone. It will have full access to this ID, linked IDs, private saves and publishing.");
  add("div","").append(personBadge(owner));
  change(button);
  add("p","Enter the six digits shown in your app. Never use a code someone sends you.");
  const field=add("input","");
  field.setAttribute("aria-label","Android code");
  field.id="android-pin";
  field.inputMode="numeric";
  field.maxLength=6;
  field.autocomplete="off";
  field.placeholder="000000";
  field.enterKeyHint="done";
  const approve=button("android-approve",link ? "Review IDs" : "Approve sign-in",async()=>{
    if (!/^[0-9]{6}$/.test(field.value)) { error.textContent="Enter all six digits.";return; }
    const result=await auth({op:link ? "android-link-review" : "android-approve",ticket,owner,response:{code:field.value}});
    if (link) {
      if (field.isConnected && field.closest("dialog")?.open) approveDeviceLink(ticket,owner,result.device);
      return;
    }
    history.replaceState(null,"",location.pathname);
    panel("Android connected").add("p","Close this tab and return to ID Launchpad.");
  },(failure,submit)=>{
    const kind=pairingErrorKind(failure);
    if (kind==="wrong" || kind==="expired") {
      field.focus();
      error.textContent=recoverPairingApproval(failure,field,submit);
      return true;
    }
    if (kind==="rate-limited") {
      pairingStartGate.blockFor(failure.retryAfterSeconds);
      waitBeforePairingStart(submit,error);
      return true;
    }
    error.textContent=failure.message || "Could not approve this request.";
    return false;
  });
  approve.className="primary";
  field.addEventListener("keydown",event=>{
    if (event.key!=="Enter" || event.isComposing || event.repeat) return;
    event.preventDefault();
    approve.click();
  });
  button("android-decline","Cancel",()=>location.replace(location.pathname));
}

export const LINK_APPROVAL_CHANNEL = "id-link-approval";
const SAME_MACHINE_RELATIONS = [
  ["same_person", "Same person"],
  ["device", "My device"],
  ["alt", "Alternate account"],
  ["backup", "Backup account"],
  ["supersedes", "Supersedes"],
  ["superseded_by", "Superseded by"],
  ["bot", "Bot / automation"],
  ["org", "Organization / group"],
  ["related", "Related account"],
];

function validateLoopbackRedirect(rawUrl, ticket) {
  if (typeof rawUrl !== "string") return null;
  const m = /^http:\/\/127\.0\.0\.1:([1-9]\d{3,4})\/callback\?ticket=([a-f0-9]{64})&approved=1$/.exec(rawUrl);
  if (!m) return null;
  const port = Number(m[1]);
  if (!Number.isInteger(port) || port < 1024 || port > 65535) return null;
  if (m[2] !== ticket) return null;
  return rawUrl;
}

// Broadcast ONLY opaque { ticket, origin }. Never publish verifiers, cookies, or tokens.
export function notifySameMachineLinkRequest(ticket) {
  if (typeof BroadcastChannel === "undefined" || !/^[a-f0-9]{64}$/.test(ticket || "")) return false;
  try {
    const ch = new BroadcastChannel(LINK_APPROVAL_CHANNEL);
    ch.postMessage({ ticket, origin: location.origin });
    ch.close();
    return true;
  } catch {
    return false;
  }
}

export async function approveSameMachineLink(ticket, owner) {
  if (window !== window.top) return;
  if (!/^[a-f0-9]{64}$/.test(ticket || "")) return;
  const checking = panel("Checking link request…");
  let preview;
  try {
    preview = await auth({ op: "link-pending-preview", ticket });
  } catch (e) {
    if (!checking.error.isConnected || !checking.error.closest("dialog")?.open) return;
    const msg = e.message || "This link request is unavailable.";
    checking.error.textContent = msg;
    const isSwitchedAccount = /original id|switch back|switched/i.test(msg);
    if (!isSwitchedAccount) {
      const fallback = checking.button("same-machine-code-fallback", "Use 6-digit code instead", () => approveAndroid(ticket, owner));
      fallback.className = "primary";
    }
    checking.button("same-machine-cancel", "Close", () => location.replace(location.pathname));
    return;
  }
  if (!checking.error.isConnected || !checking.error.closest("dialog")?.open) return;

  const { add, button, error } = panel("Approve this link?");
  add("p", "Approve only if you just clicked Link on this device. Both accounts will have mutual access.");
  const sourceNote = preview.sourceLabel ? add("p", "") : null;
  const badgeEl = add("p", preview.matchBadge || "--");
  badgeEl.className = "match-badge";
  badgeEl.setAttribute("aria-label", "Visual match code " + (preview.matchBadge || ""));

  add("p", "Account requesting link:");
  add("div", "").append(personBadge(preview.sourceId, owner, null, preview.sourceAlias));
  const sourceCode = add("code", "");

  add("p", "Your signed-in account:");
  const target = preview.targetId || owner;
  add("div", "").append(personBadge(target, owner, null, preview.targetAlias));
  const targetCode = add("code", "");
  // Keep the matching challenge available while concealing both accounts.
  watchAccountPanel(()=>{
    sourceCode.textContent = shownId(preview.sourceId);
    targetCode.textContent = shownId(target);
    if (sourceNote) sourceNote.textContent = isStreamerMode() ? "" : "Request from: " + preview.sourceLabel;
  });

  const relLabel = add("label", "Relationship");
  const relSelect = document.createElement("select");
  for (const [val, label] of SAME_MACHINE_RELATIONS) relSelect.add(new Option(label, val));
  relSelect.value = "same_person";
  relLabel.append(relSelect);

  const noteLabel = add("label", "Note (optional)");
  const noteInput = document.createElement("input");
  noteInput.type = "text";
  noteInput.maxLength = 240;
  noteInput.placeholder = "e.g. desktop browser, work laptop";
  noteLabel.append(noteInput);

  const submit = async (approval) => {
    const result = await auth({
      op: "link-approve-same-machine",
      ticket,
      confirm: true,
      owner,
      approvalNonce: preview.approvalNonce,
      relation: relSelect.value,
      note: noteInput.value,
      ...(approval ? { approval } : {}),
    });
    history.replaceState(null, "", location.pathname);
    const safeRedirect = validateLoopbackRedirect(result.redirectUrl, ticket);
    if (safeRedirect) {
      panel("Link approved").add("p", "Returning to your local app…");
      location.assign(safeRedirect);
      return;
    }
    panel("Link approved").add("p", "You can return to the requesting window or app to finish connecting.");
  };

  const approveBtn = document.createElement("button");
  approveBtn.type = "button";
  approveBtn.id = "same-machine-approve";
  approveBtn.className = "primary";
  approveBtn.textContent = "Yes, approve link";
  // Anti-double-tap / focus guard: keep disabled for 500 ms after dialog opens.
  approveBtn.disabled = true;
  const formBox = document.querySelector("#form");
  formBox.append(approveBtn);
  const enableTimer = setTimeout(() => {
    if (approveBtn.isConnected) approveBtn.disabled = false;
  }, 500);
  const modalEl = document.querySelector("#modal");
  const clearEnableTimer = () => clearTimeout(enableTimer);
  modalEl?.addEventListener("close", clearEnableTimer, { once: true });

  approveBtn.addEventListener("click", async (event) => {
    if (!event.isTrusted || approveBtn.disabled) return;
    approveBtn.disabled = true;
    error.textContent = "";
    try {
      await submit();
    } catch (e) {
      if (e.code === "step_up_required") {
        clearEnableTimer();
        modalEl?.removeEventListener("close", clearEnableTimer);
        proof("verify", owner, undefined, false, async (approval) => {
          await submit(approval);
        });
        return;
      }
      error.textContent = e.message || "Could not approve this link.";
      approveBtn.disabled = false;
    }
  });

  const switchAcctBtn = button("same-machine-switch", "Use a different account", () => {
    clearEnableTimer();
    modalEl?.removeEventListener("close", clearEnableTimer);
    history.replaceState(null, "", location.pathname + "?approve-link=" + encodeURIComponent(ticket));
    accountDialog();
  });
  switchAcctBtn.type = "button";

  const cancelBtn = button("same-machine-cancel", "Cancel", () => {
    clearEnableTimer();
    modalEl?.removeEventListener("close", clearEnableTimer);
    history.replaceState(null, "", location.pathname);
    modalEl?.close();
  });
  cancelBtn.type = "button";
}

export function openSameMachineApprovalListener(owner) {
  if (typeof BroadcastChannel === "undefined" || !owner || window !== window.top) return () => {};
  let ch;
  try {
    ch = new BroadcastChannel(LINK_APPROVAL_CHANNEL);
    ch.onmessage = (event) => {
      const msg = event?.data;
      if (!msg || typeof msg !== "object" || msg.origin !== location.origin) return;
      if (typeof msg.ticket !== "string" || !/^[a-f0-9]{64}$/.test(msg.ticket)) return;
      if (document.querySelector("#modal")?.open) return;
      approveSameMachineLink(msg.ticket, owner);
    };
  } catch {
    return () => {};
  }
  return () => {
    try { ch.close(); } catch {}
  };
}
