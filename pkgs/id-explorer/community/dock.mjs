// Keep a real standalone link for opening another tab. An ordinary tap
// opens the same live panel in the current app without losing its state.
import { pageConnected } from "./panel.mjs";
import { mountDiscussion } from "./embed.mjs";
import { startFollowing } from "./follow.mjs";

startFollowing({guard:pageConnected});
const link=document.querySelector("a[data-discuss-app]");
link?.addEventListener("click",event=>{
  if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey ||
      event.button!==0 || !pageConnected()) return;
  event.preventDefault();
  const target="id:app/"+document.body.dataset.graphRoom;
  const dialog=document.createElement("dialog");
  dialog.className="id-discussion-dock";
  dialog.setAttribute("aria-label","App discussion");
  const sheet=document.createElement("link");
  sheet.rel="stylesheet";
  sheet.href="/try/community/dock.css";
  if (!document.querySelector('link[href="/try/community/dock.css"]')) document.head.append(sheet);
  const close=document.createElement("button");
  close.type="button";
  close.textContent="Back to app";
  close.onclick=()=>dialog.close();
  const full=document.createElement("a");
  full.href=link.href;
  full.target="_blank";
  full.rel="noopener noreferrer";
  full.textContent="Open in new tab ↗";
  const nav=document.createElement("nav");
  nav.append(close,full);
  dialog.append(nav);
  document.body.append(dialog);
  let stop;
  try { stop=mountDiscussion(dialog,{target}); }
  catch { dialog.append(document.createTextNode("Discussion unavailable in this view.")); }
  dialog.onclose=()=>{ stop?.(); dialog.remove(); link.focus(); };
  dialog.showModal();
});
