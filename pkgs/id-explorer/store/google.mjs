// Load only after an explicit Google action. No One Tap, auto sign-in,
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
    gis.renderButton(container,{type:"standard",theme:"outline",size:"large",text:"continue_with"});
  } catch (error) {
    if (current()) onError(error);
  }
}
