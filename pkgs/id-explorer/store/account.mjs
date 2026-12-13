// Browser passkeys stay with their authenticator. The Android device option
// keeps its non-extractable signing key in the app's WebView storage.
async function auth(command) {
  const res = await fetch("./auth",{method:"POST",referrerPolicy:"same-origin",
    headers:{"content-type":"application/json"},body:JSON.stringify(command)});
  const value = await res.json();
  if (!res.ok) throw new Error(value.error || "Could not sign in.");
  return value;
}
export function accountDialog({androidApproval=false}={}) { proof(undefined,undefined,undefined,androidApproval); }

function proof(step,owner,approval,androidApproval=false) {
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
    $("p").textContent = "Use the same sign-in method to return to your messages, library and published apps.";
  }
  if (step) {
    $("h2").textContent = step==="verify" ? "1 · Confirm your signed-in ID" : "2 · Prove your other ID";
    $("p").textContent = step==="verify"
      ? "Use the same sign-in method for "+owner+". This prevents accidental links on shared devices."
      : "Choose a different account that you own. You’ll review both IDs before they can access each other.";
    $("p").style.overflowWrap = "anywhere";
    $("#register").hidden = step==="verify";
  }
  let current, pending=false;
  const run = fn=>async e=>{
    if (pending) return;
    const button = e.currentTarget;
    const error = $("#form-error");
    pending = button.disabled = true;
    error.textContent = "";
    try { await fn(); }
    catch (err) {
      error.textContent = err instanceof TypeError ? "Could not reach Launchpad. Check your connection and try again."
        : err.message || "Please try again.";
    }
    finally { pending = button.disabled = false; }
  };
  async function finish(ticket,response) {
    const result = await auth({op:"finish",ticket,response});
    if (step==="verify") proof("second",owner,result.approval);
    else if (step==="second") review(owner,result);
    else location.reload();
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
  if (/IDLaunchpadAndroid\//.test(navigator.userAgent)) {
    choices.replaceChildren();
    // Retain the same browser approval flow for Google or a passkey. A
    // separate device ID is created locally only after an explicit tap.
    const begin = document.createElement("button");
    if (!step) {
      $("h2").textContent = "Sign in to Launchpad";
      $("p").textContent = "Use an ID saved in this app or connect an existing browser account.";
      begin.textContent = "Google, passkey or browser ID";
      begin.id = "android-begin";
      begin.onclick = run(async ()=>{
        const request = await auth({op:"android-start"});
        if (begin.isConnected && modal.open) pair(request);
      });
      choices.append(begin);
    }
    const device=document.createElement("button"), note=document.createElement("p");
    device.id="device-id";
    device.className="primary";
    device.textContent="Checking this device…";
    device.disabled=true;
    note.id="device-info";
    device.setAttribute("aria-describedby",note.id);
    choices.prepend(device);
    choices.after(note);
    const active=()=>device.isConnected && modal.open;
    import("/try/store/device-id.mjs").then(async provider=>{
      let id=await provider.deviceID();
      if (!active()) return;
      if (step && (!id || (step==="verify") !== (owner==="u-"+id))) {
        device.remove();
        note.textContent = step==="verify"
          ? "To verify a Google ID or passkey, open Linked IDs in your browser."
          : "Sign with a different ID below.";
        return;
      }
      const describe=()=>{
        device.textContent=id ? (step ? "Confirm" : "Sign in")+" with device ID · "+id.slice(-8)
          : "Create a device ID";
        note.textContent=(id ? "Your device ID stays in this app after sign-out. " :
          "A new device ID is separate from your Google or browser account. ")+
          "Anyone who can open this app can use it. Uninstalling or clearing app data can permanently remove access.";
      };
      describe();
      device.disabled=false;
      device.onclick=run(async ()=>{
        begin.disabled=true;
        try {
          if (!id) {
            id=await provider.createDeviceID();
            describe();
          }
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
        device.onclick=()=>location.replace("/try/store/?account=1");
      }
    });
  } else {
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
  await auth({op:"logout"});
  location.reload();
}

function panel(title) {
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
  const button = (id,title,action)=>{
    const b = add("button",title);
    b.id = id;
    b.onclick = async ()=>{
      b.disabled = true;
      try { await action(); }
      catch (e) { error.textContent = e.message; }
      finally { b.disabled = false; }
    };
    return b;
  };
  if (!modal.open) modal.showModal();
  return {add,button,error};
}

function review(owner,{peer,approval}) {
  const {add,button} = panel("3 · Review access");
  add("p","Either sign-in will be able to use both IDs, including publishing, posting and viewing private libraries. Only link IDs that belong to you.");
  add("code",owner);
  add("p","and");
  add("code",peer);
  add("p","Your releases, group permissions and libraries stay with their original IDs. You can disconnect later.");
  button("confirm-link","Link these IDs",async()=>{
    await auth({op:"connect",owner,peer,approval});
    await manageIDs(owner);
  }).className = "primary";
  button("cancel-link","Cancel",()=>manageIDs(owner));
}

export async function manageIDs(owner) {
  const {add,button,error} = panel("Linked IDs");
  add("p","Active ID");
  add("code",owner);
  try {
    const {root,peers} = await auth({op:"ids",owner});
    if (!error.isConnected) return;
    add("p","Switching changes who you publish and post as across tabs in this browser. Your library follows the active ID.");
    if (owner===root) {
      button("link-id","Link another ID",()=>proof("verify",owner)).className="primary";
    } else {
      add("p","Switch back to manage links.");
    }
    for (const [i,peer] of [root,...peers].entries()) {
      if (peer===owner) continue;
      add("h3",peer===root ? "Signed in with" : "Linked ID");
      add("code",peer);
      button("switch-"+i,"Switch to this ID",async()=>{
        await auth({op:"switch",peer,owner});
        location.reload();
      });
      if (root===owner) button("unlink-"+i,"Disconnect",async()=>{
        if (!confirm("Remove access in both directions? This closes switched sessions, keeping both IDs and their data.")) return;
        await auth({op:"unlink",owner,peer});
        await manageIDs(owner);
      });
    }
  } catch(e) { error.textContent=e.message; }
}


// Keep the verifier in the originating WebView closure. Neither browser
// credentials nor publisher cookies cross an intent or a JavaScript bridge.
function pair({ticket,verifier,code}) {
  const {add,button,error}=panel("Connect this Android app");
  add("p","Remember this code. Enter it only in the Launchpad tab you open below. It expires in three minutes.");
  const pin=add("h2",code);
  pin.id="android-code";
  const link=add("a","Continue in browser");
  link.href="/try/store/?android="+ticket;
  link.className="primary";
  link.id="android-open";
  add("p","After approving, close the tab to return here. If the code expires, go back to sign-in options and request another.");
  const modal=document.querySelector("#modal");
  let busy=false;
  async function check(manual) {
    if (busy || !pin.isConnected || !modal.open) return;
    busy=back.disabled=true;
    try {
      const result=await auth({op:"android-finish",response:{verifier}});
      if (result.id) location.reload();
      else if (manual) error.textContent="Waiting for approval in your browser.";
    } catch (e) { error.textContent=e.message; }
    finally { busy=back.disabled=false; }
  }
  const resume=()=>{ if (!document.hidden) check(false); };
  function stop() {
    document.removeEventListener("visibilitychange",resume);
    window.removeEventListener("focus",resume);
    modal.removeEventListener("close",stop);
  }
  button("android-finish","I approved this app",()=>check(true));
  const back=button("android-back","Back to sign-in options",()=>{
    if (busy) return;
    stop();
    accountDialog();
  });
  document.addEventListener("visibilitychange",resume);
  window.addEventListener("focus",resume);
  modal.addEventListener("close",stop,{once:true});
}

export function approveAndroid(ticket,owner) {
  const {add,button,error}=panel("Sign in on Android");
  add("p","Approve only the ID Launchpad app on your own phone. It will have full access to this ID, its linked IDs, publishing and private library.");
  add("code",owner);
  add("p","Enter the six digits shown in your app. Never use a code someone sends you.");
  const field=add("input","");
  field.setAttribute("aria-label","Android code");
  field.id="android-pin";
  field.inputMode="numeric";
  field.maxLength=6;
  field.autocomplete="off";
  button("android-approve","Approve sign-in",async()=>{
    if (!/^[0-9]{6}$/.test(field.value)) { error.textContent="Enter all six digits.";return; }
    await auth({op:"android-approve",ticket,owner,response:{code:field.value}});
    history.replaceState(null,"",location.pathname);
    panel("Android connected").add("p","Close this tab and return to ID Launchpad.");
  });
  button("android-decline","Cancel",()=>location.replace(location.pathname));
}
