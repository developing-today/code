// No private keys enter this page. A passkey stays with its authenticator.
// Existing Ed25519 identities can instead sign the short-lived challenge separately.
async function auth(command) {
  const res = await fetch("./auth",{method:"POST",referrerPolicy:"same-origin",
    headers:{"content-type":"application/json"},body:JSON.stringify(command)});
  const value = await res.json();
  if (!res.ok) throw new Error(value.error || "Could not sign in.");
  return value;
}
export function accountDialog() {
  const modal = document.querySelector("#modal"), box = document.querySelector("#form");
  box.innerHTML = '<h2>Sign in to publish</h2><p>Keep your publisher ID by signing in with the same passkey on your next visit.</p>'+
    '<div class="actions"><button id="login" class="primary">Use a passkey</button><button id="register">Create a publisher ID</button></div>'+
    '<details><summary>Use an existing Ed25519 ID</summary>'+
    '<p>Use your own signer to sign the exact UTF-8 message below, with no extra newline. Enter only your public ID and signature.</p>'+
    '<button id="challenge">Get message</button><div hidden id="proof"><textarea readonly rows="4" aria-label="Sign-in message"></textarea>'+
    '<label>Public key in hex<input id="pub" autocomplete="off"></label><label>Signature in hex<input id="sig" autocomplete="off"></label>'+
    '<button id="confirm-key">Verify ID</button></div></details><p role="alert" id="form-error"></p>';
  const $ = selector=>box.querySelector(selector);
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
    await auth({op:"finish",ticket,response});
    location.reload();
  }
  for (const op of ["register","login"]) {
    $("#"+op).onclick = run(async ()=>{
      if (!window.PublicKeyCredential?.parseCreationOptionsFromJSON)
        throw new Error("Use an up-to-date browser with passkeys or sign in with your Ed25519 ID.");
      const {options,ticket} = await auth({op});
      const cred = op === "register" ?
        await navigator.credentials.create({publicKey:PublicKeyCredential.parseCreationOptionsFromJSON(options)}) :
        await navigator.credentials.get({publicKey:PublicKeyCredential.parseRequestOptionsFromJSON(options)});
      await finish(ticket,cred.toJSON());
    });
  }
  $("#challenge").onclick = run(async ()=>{
    current = await auth({op:"key"});
    $("#proof").hidden = false;
    $("textarea").value = current.options.challenge;
    $("#sig").value = "";
  });
  $("#confirm-key").onclick = run(()=>finish(current.ticket,{
    id:$("#pub").value.trim().toLowerCase().replace(/^u-/,""),
    signature:$("#sig").value.trim().toLowerCase(),
  }));
  modal.showModal();
}
export async function signOut() {
  await auth({op:"logout"});
  location.reload();
}
