/**
 * Reload changed shell assets after a reconnect (#26248).
 *
 * TODO.md: "if reconnect and new server has new css then reload new
 * css/html". The shell assets are content-hashed (sw-policy.ts: the
 * build manifest maps "main.js" -> main.<hash>.js and "styles.css" ->
 * styles.<hash>.css, served at /assets/manifest.json). Before this
 * module, reconnecting to a server that had been rebuilt kept the old
 * stylesheet and HTML shell until a manual hard reload.
 *
 * Policy:
 * - only the stylesheet hash differs -> swap the stylesheet in place
 *   (no document reload, so editor state is untouched);
 * - the script (HTML shell) hash differs -> the document must reload
 *   to pick it up;
 * - either way, when a draft is dirty the caller is told to warn
 *   first ("warn" action) and nothing is applied until it re-runs
 *   with the warning acknowledged;
 * - an unparseable loaded or served manifest is a safe no-op: a
 *   malformed manifest must never force a reload loop.
 */

import { parseShellManifest, type ShellManifest } from "./sw-policy";

export type AssetReloadAction =
  | { action: "none" }
  | { action: "swap-stylesheet"; href: string }
  | { action: "reload-document" }
  | { action: "warn"; pending: "swap-stylesheet" | "reload-document"; href?: string };

/** Which shell assets differ between the loaded and served manifests. */
export function diffAssetManifests(
  loaded: ShellManifest,
  served: ShellManifest,
): { cssChanged: boolean; jsChanged: boolean } {
  return {
    cssChanged: loaded["styles.css"] !== served["styles.css"],
    jsChanged: loaded["main.js"] !== served["main.js"],
  };
}

/**
 * Decide what a reconnect should do. `loadedRaw`/`servedRaw` are
 * unvalidated manifest payloads (the served one was just fetched);
 * both go through parseShellManifest, and any invalid side yields
 * "none".
 */
export function planAssetReload(
  loadedRaw: unknown,
  servedRaw: unknown,
  opts: { draftDirty: boolean },
): AssetReloadAction {
  const loaded = parseShellManifest(loadedRaw);
  const served = parseShellManifest(servedRaw);
  if (!loaded || !served) return { action: "none" };
  const { cssChanged, jsChanged } = diffAssetManifests(loaded, served);
  if (!cssChanged && !jsChanged) return { action: "none" };
  if (jsChanged) {
    return opts.draftDirty ? { action: "warn", pending: "reload-document" } : { action: "reload-document" };
  }
  const href = `/assets/${served["styles.css"]}`;
  return opts.draftDirty ? { action: "warn", pending: "swap-stylesheet", href } : { action: "swap-stylesheet", href };
}

/**
 * The manifest of the assets this document actually loaded, derived
 * from the stylesheet <link> and the bundle <script> in the DOM.
 * Returns null when either asset cannot be identified (e.g. an
 * unhashed dev build), which planAssetReload treats as a no-op.
 */
export function loadedAssetManifest(doc: Document = document): ShellManifest | null {
  const cssHref = doc.querySelector<HTMLLinkElement>('link[rel="stylesheet"]')?.getAttribute("href") ?? "";
  const jsSrc = doc.querySelector<HTMLScriptElement>("script[src]")?.getAttribute("src") ?? "";
  const css = cssHref.split("/").pop() ?? "";
  const js = jsSrc.split("/").pop() ?? "";
  return parseShellManifest({ "main.js": js, "styles.css": css });
}

/** Swap the loaded stylesheet for `href` in place; false when there is no stylesheet link to swap. */
export function swapStylesheet(href: string, doc: Document = document): boolean {
  const link = doc.querySelector<HTMLLinkElement>('link[rel="stylesheet"]');
  if (!link) return false;
  link.setAttribute("href", href);
  return true;
}

export type AssetReloadDeps = {
  fetchManifest: () => Promise<unknown>;
  loaded: () => ShellManifest | null;
  draftDirty: () => boolean;
  warn: (pending: "swap-stylesheet" | "reload-document") => boolean;
  swap: (href: string) => void;
  reload: () => void;
};

/**
 * The reconnect check, with every platform effect injected so it is
 * unit-testable: fetch the served manifest, plan, warn if a draft is
 * dirty (aborting when the user declines), then apply. Returns the
 * action that was applied (or "none" / "warn" when aborted).
 */
export async function checkAssetsAfterReconnect(deps: AssetReloadDeps): Promise<AssetReloadAction["action"]> {
  let served: unknown;
  try {
    served = await deps.fetchManifest();
  } catch {
    return "none";
  }
  const plan = planAssetReload(deps.loaded(), served, { draftDirty: deps.draftDirty() });
  if (plan.action === "none") return "none";
  if (plan.action === "warn") {
    if (!deps.warn(plan.pending)) return "warn";
    // Warning acknowledged: re-plan without the dirty gate and apply.
    const acknowledged = planAssetReload(deps.loaded(), served, { draftDirty: false });
    if (acknowledged.action === "swap-stylesheet") deps.swap(acknowledged.href);
    else if (acknowledged.action === "reload-document") deps.reload();
    return acknowledged.action;
  }
  if (plan.action === "swap-stylesheet") deps.swap(plan.href);
  else deps.reload();
  return plan.action;
}
