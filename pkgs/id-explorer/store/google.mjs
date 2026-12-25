// Load only in a requested browser sign-in dialog. No One Tap, auto sign-in,
// local token storage or credentials in URLs.
let loading;
let generation = 0;

function library() {
  if (window.google?.accounts?.id) return Promise.resolve(window.google.accounts.id);
  if (!loading) {
    loading = new Promise((resolve,reject)=>{
      const script = document.createElement("script");
      const fail = ()=>{
        clearTimeout(timer);
        script.remove();
        loading = undefined;
        reject(new Error("Google sign-in is unavailable. Retry or use a passkey."));
      };
      const timer = setTimeout(fail,15000);
      script.async = true;
      script.src = "https://accounts.google.com/gsi/client";
      script.referrerPolicy = "origin";
      script.onerror = fail;
      script.onload = ()=>{
        clearTimeout(timer);
        if (window.google?.accounts?.id) resolve(window.google.accounts.id);
        else fail();
      };
      document.head.append(script);
    });
  }
  return loading;
}

export async function renderGoogle(container,{clientId,nonce},callback,onError) {
  const attempt = ++generation;
  const current = ()=>generation === attempt && container.isConnected &&
    (container.closest("dialog")?.open ?? true);
  try {
    const gis = await library();
    if (!current()) return;
    container.replaceChildren();
    // GIS stores one configuration per page. A new challenge replaces it
    // and a late popup response must not affect a subsequent linking flow.
    gis.initialize({
      client_id:clientId, nonce, auto_select:false, ux_mode:"popup",
      callback:async response=>{
        if (!current()) return;
        generation++;
        container.replaceChildren();
        try {
          if (!response?.credential) throw new Error("Please restart Google sign-in.");
          await callback(response.credential);
        } catch (error) {
          if (generation === attempt+1) onError(error);
        }
      },
    });
    // Size the visible control before GIS adds its own iframe gutters.
    const width = Math.min(240, container.clientWidth);
    gis.renderButton(container,width < 200 ?
      {type:"icon",theme:"outline",size:"large"} :
      {type:"standard",theme:"outline",size:"large",text:width < 240 ? "signin_with" : "continue_with",width:String(width)});
  } catch (error) {
    if (current()) onError(error);
  }
}

// A Google challenge lives for three minutes on the Worker and is consumed
// even on verification failure. Each retry gets a fresh ticket and a fresh
// mount so stale popups cannot submit credentials to the next dialog.
export async function mountGoogle(mount,methods,start,finish,step,relink) {
  if (!methods.google || /IDLaunchpadAndroid\//.test(navigator.userAgent)) return;
  const dialog = mount.closest("dialog");
  const active = ()=>mount.isConnected && dialog?.open;
  if (!active()) return;
  const status = document.createElement("span");
  status.setAttribute("role","status");
  const action = (label,run)=>{
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = label;
    button.onclick = run;
    return button;
  };
  async function begin() {
    if (!active()) return;
    const slot = document.createElement("div");
    const current = ()=>active() && slot.isConnected;
    slot.textContent = "Loading Google sign-in…";
    mount.replaceChildren(slot);
    let timer, issued = false;
    const stop = ()=>{
      clearTimeout(timer);
      dialog.removeEventListener("close", stop);
    };
    const retry = error=>{
      stop();
      if (!current()) return;
      status.textContent = error.message || "Google sign-in is unavailable.";
      // Starting the second proof consumes its approval. Reconfirm the
      // original ID before asking for another second-step challenge.
      const restart = step === "second" && issued;
      mount.replaceChildren(status, restart ? action("Restart ID linking",relink) :
        action("Retry Google sign-in",begin));
    };
    try {
      // Do not spend the three-minute window downloading the GIS client.
      await library();
      if (!current()) return;
      const deadline = Date.now()+180000;
      const {ticket,options} = await start();
      if (!current()) return;
      issued = true;
      const expired = new Error("This Google sign-in expired. Start a fresh sign-in.");
      if (Date.now() >= deadline) return retry(expired);
      timer = setTimeout(()=>retry(expired),deadline-Date.now());
      dialog.addEventListener("close",stop,{once:true});
      await renderGoogle(slot,options,async credential=>{
        stop();
        if (!current()) return;
        if (Date.now() >= deadline) throw expired;
        slot.textContent = "Verifying your Google ID…";
        await finish(ticket,{id:credential});
      },retry);
    } catch (error) {
      retry(error);
    }
  }
  // Linking must leave the single-use approval for whichever method the
  // user chooses. Ordinary sign-in shows the official button immediately.
  if (step) mount.replaceChildren(action("Use Google",begin));
  else await begin();
}
