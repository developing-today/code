// No private keys enter this page. A passkey stays with its authenticator.
// Existing Ed25519 identities can instead sign the short-lived challenge separately.
async function auth(command) {
  const res = await fetch("./auth",{method:"POST",referrerPolicy:"same-origin",
    headers:{"content-type":"application/json"},body:JSON.stringify(command)});
  const value = await res.json();
  if (!res.ok) throw new Error(value.error || "Could not sign in.");
  return value;
}
export function accountDialog() { proof(); }

function proof(step,owner,approval) {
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
  if (step) {
    $("h2").textContent = step==="verify" ? "1 · Confirm your signed-in ID" : "2 · Prove your other ID";
    $("p").textContent = step==="verify"
      ? "Use the same sign-in method for "+owner+". This prevents accidental links on shared devices."
      : "Choose a different account that you own. You’ll review both IDs before they can access each other.";
    $("p").style.overflowWrap = "anywhere";
    $("#register").hidden = step==="verify";
  }
  let current;
  const run = fn=>async e=>{
    const button = e.currentTarget;
    button.disabled = true;
    $("#form-error").textContent = "";
    try { await fn(); }
    catch (err) { $("#form-error").textContent = err.message || "Please try again."; }
    finally { button.disabled = false; }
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
  const google = document.createElement("button");
  google.textContent = "Use Google";
  google.id = "google";
  const mount = document.createElement("div");
  const error = $("#form-error"), choices = $(".actions");
  if (/IDLaunchpadAndroid\//.test(navigator.userAgent)) {
    choices.replaceChildren();
    if (!step) {
      $("h2").textContent = "Sign in to Launchpad";
      $("p").textContent = "Use your browser to verify your ID, then come back to the app.";
      const begin = document.createElement("button");
      begin.textContent = "Google, passkey or browser ID";
      begin.id = "android-begin";
      begin.className = "primary";
      begin.onclick = run(async ()=>pair(await auth({op:"android-start"})));
      choices.append(begin);
    } else {
      $("p").textContent += " Use Browser in the toolbar to link a Google ID or passkey.";
    }
  } else auth({op:"methods"}).then(methods=>{
    if (!methods.google || !choices.isConnected) return;
    choices.append(google);
    choices.after(mount);
    google.onclick = run(async ()=>{
      const {renderGoogle} = await import("/try/store/google.mjs");
      const {ticket,options} = await start("google");
      await renderGoogle(mount,options,credential=>finish(ticket,{id:credential}),err=>{error.textContent=err.message;});
    });
  }).catch(()=>{}); // Passkeys and independent signers still work.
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
  add("p","After approving, close the tab to return here.");
  const modal=document.querySelector("#modal");
  let busy=false;
  async function check(manual) {
    if (busy || !pin.isConnected || !modal.open) return;
    busy=true;
    try {
      const result=await auth({op:"android-finish",response:{verifier}});
      if (result.id) location.reload();
      else if (manual) error.textContent="Waiting for approval in your browser.";
    } catch (e) { error.textContent=e.message; }
    finally { busy=false; }
  }
  const resume=()=>{ if (!document.hidden) check(false); };
  document.addEventListener("visibilitychange",resume);
  window.addEventListener("focus",resume);
  modal.addEventListener("close",()=>{
    document.removeEventListener("visibilitychange",resume);
    window.removeEventListener("focus",resume);
  },{once:true});
  button("android-finish","I approved this app",()=>check(true));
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
