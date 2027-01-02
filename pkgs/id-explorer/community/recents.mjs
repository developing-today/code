import { hasOverride } from "./target.mjs";

// Opt in separately on each origin. Never store the current URL, account,
// room, search terms, subject, save, peer destination or an external launch.
const key = "id.recent-apps.v1";
const routes = new Map([
  ["/try/","Everyday"], ["/try/graph/","Connections"], ["/try/reach/","Aurora Reach"],
  ["/try/crew/","Crew Calls"], ["/try/signal/","Signal Loom"], ["/try/haven/","Sky Courier"],
  ["/try/flight/","Flight Simulator"], ["/try/tables/","Tables"], ["/try/realms/","Realms"],
  ["/try/peers/","Peers"], ["/try/realms/expedition.html","Lantern Trail"],
]);
const labels = new Map([["irc","Chat"],["phpbb","Forum"],["forums","Forums"],["obsidian","Vault"],["vault","Vault"]]);
const slug = /^[a-z0-9][a-z0-9-]{0,79}$/;

export function appPath(url) {
  if (!["http:", "https:"].includes(url.protocol) || hasOverride(url.searchParams)) return null;
  const path = url.pathname;
  if (routes.has(path) || /^\/try\/services\/[a-z0-9][a-z0-9-]{0,79}\/$/.test(path)) return path;
  const preview = path === "/try/runtimes/v1/" || path === "/try/platforms/";
  const field = path === "/try/player/" ? "app" : preview ? "id" : null;
  if (!field) return null;
  const ids = url.searchParams.getAll(field);
  return ids.length === 1 && slug.test(ids[0]) ? path+"?"+field+"="+ids[0] : null;
}

export function recents(storage) {
  if (!storage || typeof storage.getItem !== "function") return null;
  const raw = storage.getItem(key);
  if (!raw || raw.length > 8192) return null;
  let rows;
  try { rows = JSON.parse(raw); } catch { return null; }
  if (!Array.isArray(rows)) return null;
  // Reconstruct links even when local storage has been tampered with.
  return rows.slice(0, 12).filter(row => {
    if (typeof row?.path !== "string" || !Number.isSafeInteger(row.at) ||
        row.at <= 0 || row.at > 8640000000000000) return false;
    try { return appPath(new URL(row.path, "https://app.invalid")) === row.path; }
    catch { return false; }
  });
}

export function rememberVisit(url, storage) {
  const path = appPath(url);
  if (!path || url.hash === "#activity") return;
  const items = recents(storage);
  if (items === null) return;
  storage.setItem(key, JSON.stringify([{path,at:Date.now()}, ...items.filter(v=>v.path!==path)].slice(0,12)));
}

function title(path) {
  if (routes.has(path)) return routes.get(path);
  const name = path.replace(/\/$/, "").split(/[=/]/).at(-1);
  return labels.get(name) ?? name.replaceAll("-", " ").replace(/\b[a-z]/g, c=>c.toUpperCase());
}

export function renderRecents(container) {
  const details = document.createElement("details");
  // Static markup only. App names and timestamps go through textContent.
  details.innerHTML = '<summary>Recent apps</summary><label><input type="checkbox" id="remember-apps"> Remember apps on this device</label> ' +
    '<button type="button" id="clear-recents">Clear history</button><small></small><ol></ol>';
  const box = details.querySelector("input"), clear = details.querySelector("button");
  const status = details.querySelector("small"), list = details.querySelector("ol");
  function update(action) {
    list.replaceChildren();
    try {
      if (action === "erase") localStorage.removeItem(key);
      if (action === "enable" || (action === "clear" && recents(localStorage) !== null))
        localStorage.setItem(key, "[]");
      const rows = recents(localStorage);
      box.checked = rows !== null;
      clear.disabled = !rows?.length;
      status.textContent = rows === null ? " Off. Turning this off erases this history." :
        " Only the last 12 apps on this site. Anyone using this browser profile can see them.";
      for (const {path,at} of rows ?? []) {
        const li = document.createElement("li"), link = document.createElement("a");
        link.href = path;
        link.textContent = title(path);
        let crossOrigin = false;
        try { crossOrigin = new URL(path, location.href).origin !== location.origin; } catch {}
        if (crossOrigin) {
          link.target = "_blank";
          link.rel = "noopener noreferrer";
        }
        li.append(link, " · " + new Date(at).toLocaleString());
        list.append(li);
      }
    } catch {
      box.checked = false;
      box.disabled = clear.disabled = true;
      status.textContent = " Device history unavailable. Check browser storage settings.";
    }
  }
  box.onchange = () => update(box.checked ? "enable" : "erase");
  const controller = new AbortController();
  const dialog = container.closest("dialog");
  if (dialog) {
    dialog.addEventListener("close", () => controller.abort(), {once:true});
    window.addEventListener("storage", event => {
      if (event.key === key || event.key === null) update();
    }, {signal:controller.signal});
  }
  clear.onclick = () => update("clear");
  update();
  container.replaceChildren(details);
}
