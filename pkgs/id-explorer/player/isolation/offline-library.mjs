// Optional private host only. Catalog fields, guest messages and room
// state cannot select a trust root, authorize a pin or grant execution.
import { installedBootIds,reviewPartialInstall } from "../../graph/boot-cache.mjs";
import { acquireOfflineSet, previewOfflineSet, lastInstallation, offlineInstallation, offlinePlan, removeInstallation } from "../../src/offline-install.mjs";
import { monitorOfflineAccess } from "../../src/offline-revalidation.mjs";
import { appendReleasePlayer } from "./release-player.mjs";
import { requireListingRegion } from "./source-listing.mjs";

const bytes = value=>value.toLocaleString("en-US")+" bytes";
const messages = {
  "cache-metadata":"Offline storage cannot hold this many records. Remove some copies or choose a smaller set.",
  "offline-set":"This selection is unavailable or incomplete. Ask for a current catalog.",
  "offline-set-limit":"This scope is too large to review in one set. Choose a smaller scope.",
  "offline-set-changed":"The selection or storage changed. Review the set before continuing.",
  "pin-refused":"Your current policy does not allow this pin.",
  "cache-quota":"Not enough space. Remove a copy or review your storage allowance.",
  "storage-pressure":"Storage is full. Free space and resume this download.",
  "cache-unavailable":"Storage is unavailable. Check this device and retry.",
  "cache-corrupt":"This copy is damaged. Remove it and download again.",
  "offline-incomplete":"Required files are missing. Resume the download before opening.",
  "not-held":"This source does not have the required files.",
  "absent":"This release is no longer available from its publisher.",
  "revoked":"This release has been withdrawn. Opening is blocked.",
  "offline-denied":"You no longer have permission to open this release.",
  "forbidden":"Access changed. Check your account and permissions.",
  "unavailable":"Connect to recheck permission before opening.",
};
const progress = {
  unresolved:"Your progress needs review. The local version has not been replaced.",
  blocked:"A private update needs review. Your local progress is unchanged.",
  retry:"A private update is pending. Sync will retry.",
  paused:"Private sync is paused.",
  offline:"Private updates are waiting for a connection.",
  idle:"",
};

export function createOfflineLibrary(runtime) {
  const { owner, account, signal, cache, lookup, forListing, interactive } = runtime;
  if (typeof owner!=="string" || !/^u-[a-f0-9]{64}$/.test(owner) || owner==="u-"+"0".repeat(64) ||
      typeof account!=="function" ||
      !(signal instanceof AbortSignal) || signal.aborted || account()!==owner)
    throw Error("private-account-required");

  const monitor = monitorOfflineAccess(runtime);
  const panels = new Set();
  let notice = "";
  function syncState(row) {
    if (signal.aborted || account()!==owner || !Object.hasOwn(progress,row?.state)) return;
    notice = progress[row.state];
    for (const panel of panels) panel.textContent = notice;
  }

  runtime.watchSync?.(syncState);

  function mount(root,listing) {
    const doc = requireListingRegion(root);
    const stop = new AbortController();
    const lifetime = AbortSignal.any([stop.signal,signal]);
    const status = make("p","Checking offline storage…");
    const update = make("p",notice);
    const view = make("div");
    status.setAttribute("role","status");
    update.setAttribute("role","status");
    panels.add(update);
    root.replaceChildren(status,update,view);
    let generation = 0, clearCard;
    function make(tag,text) {
      const node = doc.createElement(tag);
      if (text!==undefined) node.textContent = text;
      return node;
    }
    function close() {
      stop.abort();
      clearCard?.();
      panels.delete(update);
      root.replaceChildren();
    }
    function present() {
      if (!lifetime.aborted && root.isConnected && account()===owner) return true;
      close();
      return false;
    }
    signal.addEventListener("abort",close,{ once:true,signal:stop.signal });
    globalThis.addEventListener("pagehide",close,{ once:true,signal:lifetime });

    async function catalog(id) {
      const row = await lookup(id,lifetime);
      if (!present()) throw Error("closed");
      if (row==null) throw Object.assign(Error("Missing catalog"),{ code:"offline-incomplete" });
      const record = offlinePlan(row);
      if (record.id!==id) throw Error("offline-plan");
      return { record, title:typeof row.title==="string" ? row.title.slice(0,160) : record.variant.appId };
    }

    function button(parent,label,action,guard=lifetime) {
      const control = make("button",label);
      control.type = "button";
      control.style.minHeight = "44px";
      control.addEventListener("click",event=>{
        if (!event.isTrusted || !control.isConnected || control.disabled || !present()) return;
        event.preventDefault();
        action();
      },{ signal:guard });
      parent.append(control);
      return control;
    }

    async function showListing(turn,showStore) {
      const current = ()=>present() && generation===turn;
      const item = Object.freeze({ ...listing });
      const id = await forListing(item,lifetime);
      if (!current()) return;
      const listed = id ? await catalog(id) : null;
      if (!current()) return;
      if (listed) {
        const { variant,query } = listed.record;
        if (variant.appId!==item.id || variant.buildSha256!==item.sha256 ||
            (item.version && query.version!==item.version)) throw Error("wrong-release");
      }
      // The advertised build is a separate acquisition. Only a trusted
      // name and the owner's existing attachment can select another copy.
      const slot = listed?.record.query ?? await runtime.bookmarkQuery?.(item,lifetime);
      if (!current()) return;
      const last = slot && await lastInstallation(cache,slot);
      if (!current()) return;
      const previous = last && last!==id && (await installedBootIds(cache)).includes(last);
      if (!current()) return;
      if (!previous) {
        if (!listed) { root.replaceChildren(); return; }
        status.textContent = "";
        card(listed);
        return;
      }
      if (listed && showStore) {
        status.textContent = "Showing the Store version.";
        button(view,"View last-used copy",()=>refresh());
        card(listed);
        return;
      }
      if (listed) button(view,"View Store version",()=>refresh(true));
      try {
        const pinned = await catalog(last);
        if (!current()) return;
        const { variant,query } = pinned.record;
        if (variant.appId!==item.id || query.namespace!==slot.namespace || query.name!==slot.name)
          throw Error("wrong-release");
        status.textContent = "Showing the last-used copy on this device.";
        card(pinned);
      } catch {
        if (current()) status.textContent = "The last-used copy is unavailable. Recheck the offline library.";
      }
    }

    async function offerPartial(id,turn) {
      const review = await reviewPartialInstall(cache,id,lifetime);
      if (!review || !present() || generation!==turn) return;
      button(view,"Remove incomplete download",()=>{
        if (!present() || generation!==turn) return;
        const confirm = ++generation;
        view.replaceChildren();
        status.textContent = "Remove this incomplete download? Your saves and other copies will stay.";
        button(view,"Cancel",refresh);
        button(view,"Remove this download",async()=>{
          if (!present() || generation!==confirm) return;
          view.replaceChildren();
          try {
            // A reconnected catalog may now offer inspection or resume.
            let absent = false;
            try { absent = (await lookup(id,lifetime))==null; }
            catch (error) { absent = runtime.history && error?.code==="offline-incomplete"; }
            if (!absent) return refresh();
            const result = await review.remove();
            if (!result.cleanupPending) return refresh();
            status.textContent = "Download removed. Some encrypted files still need cleanup.";
          } catch {
            status.textContent = "Storage changed or is unavailable. Check your downloads again.";
          }
          if (present()) button(view,"All offline apps",refresh);
        });
      });
    }

    async function refresh(showStore=false) {
      const turn = ++generation;
      clearCard?.();
      view.replaceChildren();
      status.textContent = "Checking offline storage…";
      try {
        if (listing) return await showListing(turn,showStore);
        const ids = await installedBootIds(cache);
        if (!present() || generation!==turn) return;
        if (typeof runtime.selection==="function") {
          const sets = make("div");
          sets.style.cssText = "display:flex;flex-wrap:wrap;gap:0.5rem";
          for (const [kind,label] of [["recommended","Recommended"],["popular","Popular"],["complete","Complete set"]])
            button(sets,label,()=>showSet(kind,label));
          view.append(make("h3","Offline sets"),sets);
        }
        let unavailable = 0;
        for (const id of ids) {
          let row, last;
          try {
            row = await catalog(id);
            last = await lastInstallation(cache,row.record.query);
          } catch (error) {
            unavailable++;
            if (error?.code==="offline-incomplete") await offerPartial(id,turn);
            continue;
          }
          if (!present() || generation!==turn) return;
          const line = make("div");
          const label = runtime.authorized(row.record)===true ?
            row.title+" · "+row.record.query.version+(last===id?" · Last used":"") : "Unavailable app";
          button(line,label,()=>{
            if (generation!==turn) return;
            // A later row may still be waiting for its catalog metadata.
            ++generation;
            status.textContent = "";
            view.replaceChildren();
            button(view,"All offline apps",refresh);
            card(row);
          });
          view.append(line);
        }
        if (!present() || generation!==turn) return;
        status.textContent = !ids.length ? "No offline copies yet. Choose Keep offline in the Store." :
          unavailable ? "Reconnect to the Store with this account to restore missing catalog records." : "Choose a copy to inspect or open.";
      } catch {
        if (present() && generation===turn) status.textContent = "Offline storage unavailable. Check your account.";
      }
    }

    function showSet(kind,heading) {
      const turn = ++generation;
      clearCard?.();
      const cardLife = new AbortController();
      clearCard = ()=>cardLife.abort();
      const alive = AbortSignal.any([cardLife.signal,lifetime]);
      const current = ()=>!alive.aborted && generation===turn && present();
      view.replaceChildren();
      button(view,"All offline apps",refresh,alive);
      const region = make("section");
      region.setAttribute("aria-label","Offline set");
      region.style.overflowWrap = "anywhere";
      const title = make("h3",heading), summary = make("p"), members = make("ul"), actions = make("div");
      region.append(title,summary,members,actions);
      view.append(region);
      const retry = ()=>button(actions,"Review set",()=>showSet(kind,heading),alive);
      function failed(error) {
        if (!current()) return;
        summary.textContent = "";
        members.replaceChildren();
        actions.replaceChildren();
        status.textContent = messages[error?.code] ?? "Could not check this set. Review it before continuing.";
        retry();
      }
      function display(review) {
        if (!current()) return;
        actions.replaceChildren();
        members.replaceChildren();
        summary.textContent = review.scope+" · "+review.count+(review.count===1?" release":" releases")+
          " · Storage after decoding · "+bytes(review.requiredBytes)+" total · "+bytes(review.missingBytes)+" missing · "+
          bytes(review.sharedBytes)+" saved by reusing files · "+review.completed+" of "+
          review.required+" packs pinned";
        for (const row of review.members)
          members.append(make("li",row.title+" · "+row.version+" · Build "+row.build.slice(0,12)));
        if (review.quotaConflict) status.textContent = messages["cache-quota"];
        else if (review.metadataConflict) status.textContent = messages["cache-metadata"];
        else if (review.pinConflict) status.textContent = messages["pin-refused"];
        else if (review.completed===review.required) {
          status.textContent = "Set pinned. Select each app to check whether it can open.";
          return;
        } else {
          status.textContent = "Review the included releases and required storage before downloading.";
          button(actions,review.completed ? "Resume set download" : "Keep set offline",()=>{
            actions.replaceChildren();
            const pause = new AbortController();
            const signal = AbortSignal.any([alive,pause.signal]);
            status.textContent = "Rechecking the set…";
            button(actions,"Pause set download",()=>pause.abort(),signal);
            acquireOfflineSet(review,{ ...runtime,signal },row=>{
              if (current()) status.textContent = "Pinned "+row.completed+" of "+row.required+" packs.";
            }).then(display,error=>{
              if (!current()) return;
              if (!pause.signal.aborted) return failed(error);
              actions.replaceChildren();
              summary.textContent = "";
              members.replaceChildren();
              status.textContent = "Download paused. Review the set to resume from verified files.";
              retry();
            });
          },alive);
          return;
        }
        retry();
      }
      status.textContent = "Checking the set and available storage…";
      previewOfflineSet(kind,{ ...runtime,signal:alive }).then(display,failed);
    }

    function card({ record,title },blocked) {
      clearCard?.();
      const cardLife = new AbortController();
      const alive = AbortSignal.any([cardLife.signal,lifetime]);
      const section = make("section");
      section.setAttribute("aria-label","Offline copy");
      section.style.overflowWrap = "anywhere";
      const heading = make("h3"), label = make("p");
      function describe() {
        let visible = false;
        try { visible = runtime.authorized(record)===true; } catch { /* fail closed */ }
        heading.textContent = !visible ? "Unavailable app" : listing ? "Offline copy" : title;
        label.textContent = visible ? "Version "+record.query.version+" · Build "+record.variant.buildSha256.slice(0,12) : "";
      }
      const details = make("p"), state = make("p","Inspecting…"), actions = make("div"), player = make("div");
      state.setAttribute("role","status");
      actions.style.cssText = "display:flex;flex-wrap:wrap;gap:0.5rem";
      section.append(heading,label,details,state,actions,player);
      view.append(section);
      let busy = false, paused = false, session, transfer;
      function current() { return !alive.aborted && section.isConnected && present(); }
      function end() {
        const previous = session;
        session = undefined;
        previous?.disconnect();
        player.replaceChildren();
      }
      clearCard = () => {
        cardLife.abort();
        end();
        section.remove();
      };
      const action = (text,fn)=>button(actions,text,fn,alive);
      function operate(task) {
        if (busy || !current()) return;
        busy = true;
        end();
        describe();
        actions.replaceChildren();
        state.textContent = "Checking…";
        Promise.resolve().then(task).catch(async error=>{
          if (!current()) return;
          const pinned = await installedBootIds(cache).then(ids=>ids.includes(record.id),()=>false);
          if (!current()) return;
          describe();
          details.textContent = "";
          state.textContent = messages[error?.code] ?? (paused ?
            "Download paused. Resume when you are ready." : "Could not verify this copy. Recheck access and try again.");
          actions.replaceChildren();
          if (paused) action("Resume download",download);
          action("Inspect storage",inspect);
          if (pinned) action("Remove offline copy",confirmRemoval);
        }).finally(()=>{ busy=false; });
      }
      function confirmRemoval() {
        if (busy || !current()) return;
        end();
        actions.replaceChildren();
        state.textContent = "Remove this offline copy? Your saves and recorded runs will stay.";
        action("Cancel",inspect);
        action("Remove this copy",()=>operate(async ()=>{
          const result = await removeInstallation(cache,record);
          if (!current()) return;
          if (result.cleanupPending) {
            state.textContent = "Copy removed. Some encrypted files still need cleanup.";
            action("Inspect storage",inspect);
          } else await refresh();
        }));
      }
      const controller = signal=>offlineInstallation(record.id,{ ...runtime,signal });
      function sizes(row) {
        details.textContent = "Required files · "+bytes(row.requiredBytes)+" total · "+
          bytes(row.missingBytes)+" missing · "+row.completed+" of "+row.required+" packs pinned";
      }
      async function show(controller,row) {
        if (!current()) return;
        sizes(row);
        actions.replaceChildren();
        if (row.state==="pinned") {
          const checked = await controller.open();
          checked.release.disconnect();
          if (!current()) return;
          state.textContent = checked.stale ? "Ready offline with last-known permission." : "Ready offline.";
          if (row.pinConflict) state.textContent += " This pin conflicts with your current policy.";
          action("Open offline",open);
        } else if (row.quotaConflict) state.textContent = messages["cache-quota"];
        else if (row.metadataConflict) state.textContent = messages["cache-metadata"];
        else if (row.pinConflict) state.textContent = messages["pin-refused"];
        else {
          state.textContent = row.lost ? "Some pinned files were lost. Resume to restore this copy." :
            !row.missingBytes ? "Files are cached but not pinned for this version." :
            row.state==="missing-late" ? "Additional required files are missing. This copy cannot open yet." :
            "Required files are not pinned yet.";
          action(row.completed || row.lost || paused ? "Resume download":"Keep offline",download);
        }
        action("Inspect storage",inspect);
        if (row.completed || (await installedBootIds(cache)).includes(record.id)) {
          if (current()) action("Remove offline copy",confirmRemoval);
        }
      }
      function inspect() {
        operate(async ()=>{
          const install = await controller(alive);
          await show(install,await install.inspect());
        });
      }
      function download() {
        operate(async ()=>{
          paused = false;
          transfer = new AbortController();
          const work = AbortSignal.any([alive,transfer.signal]);
          const pause = action("Pause download",()=>{ paused=true; transfer.abort(); });
          const install = await controller(work);
          let row = await install.inspect();
          while (row.state!=="pinned") {
            if (!current()) return;
            work.throwIfAborted();
            state.textContent = "Downloading pack "+(row.completed+1)+" of "+row.required+"…";
            sizes(row);
            const advanced = await install.advance();
            if (advanced.completed<=row.completed) throw Error("interrupted");
            row = advanced;
          }
          pause.disabled = true;
          await show(install,row);
        });
      }
      function open() {
        operate(async ()=>{
          const install = await controller(alive);
          const opened = await install.open({ remember:true });
          if (!current()) { opened.release.disconnect(); return; }
          const release = session = opened.release;
          state.textContent = "Offline play · This session has no verified score."+
            (opened.stale ? " Using last-known permission." : "");
          release.signal.addEventListener("abort",()=>{
            if (session!==release || !current()) return;
            end();
            state.textContent = release.signal.reason==="disconnected" ? "Session ended." :
              "This release is no longer available.";
            action("Inspect storage",inspect);
          },{ once:true,signal:alive });
          const progress = runtime.progressFor?.(record.id);
          appendReleasePlayer(player,release,{ ...interactive,progress },()=>current() && release.current(),release.signal);
        });
      }
      monitor.watch(record.id,result=>{
        if (!current()) return;
        if (result.error) {
          // Replace this card and abort all of its work. A response from
          // an earlier inspection must not restore a withdrawn player.
          card({ record,title },result.error);
        } else if (session?.current()) {
          state.textContent = "Offline play · This session has no verified score."+
            (result.stale ? " Using last-known permission." : " Permission rechecked.");
        }
      },alive);
      if (blocked) {
        describe();
        state.textContent = messages[blocked]??"Access could not be confirmed. Inspect the copy to retry.";
        action("Inspect storage",inspect);
        action("Remove offline copy",confirmRemoval);
      } else inspect();
    }

    void refresh();
    return close;
  }

  return Object.freeze({ owner, signal, syncState, revalidate:monitor.revalidate,
    listing:(region,row)=>mount(region,row), shelf:region=>mount(region,null) });
}
