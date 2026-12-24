import { afterEach, describe, expect, it, vi } from "vitest";
import {
  checkAssetsAfterReconnect,
  diffAssetManifests,
  loadedAssetManifest,
  planAssetReload,
  swapStylesheet,
} from "./asset-reload";

const LOADED = { "main.js": "main.aaaa1111.js", "styles.css": "styles.1111aaaa.css" };
const NEW_CSS = { "main.js": "main.aaaa1111.js", "styles.css": "styles.2222bbbb.css" };
const NEW_JS = { "main.js": "main.bbbb2222.js", "styles.css": "styles.1111aaaa.css" };

afterEach(() => {
  document.head.innerHTML = "";
  document.body.innerHTML = "";
});

// Oracle (#26248): the hash comparison decides — CSS-only change swaps
// the stylesheet, a shell (JS) change reloads the document, a dirty
// draft warns before either, and bad manifests never force anything.
describe("asset reload after reconnect", () => {
  it("diffs css and js hashes independently", () => {
    expect(diffAssetManifests(LOADED, LOADED)).toEqual({ cssChanged: false, jsChanged: false });
    expect(diffAssetManifests(LOADED, NEW_CSS)).toEqual({ cssChanged: true, jsChanged: false });
    expect(diffAssetManifests(LOADED, NEW_JS)).toEqual({ cssChanged: false, jsChanged: true });
  });

  it("plans none / swap / reload from the hash comparison", () => {
    expect(planAssetReload(LOADED, LOADED, { draftDirty: false })).toEqual({ action: "none" });
    expect(planAssetReload(LOADED, NEW_CSS, { draftDirty: false })).toEqual({
      action: "swap-stylesheet",
      href: "/assets/styles.2222bbbb.css",
    });
    expect(planAssetReload(LOADED, NEW_JS, { draftDirty: false })).toEqual({ action: "reload-document" });
    expect(planAssetReload(LOADED, { ...NEW_CSS, ...NEW_JS }, { draftDirty: false })).toEqual({
      action: "reload-document",
    });
  });

  it("warns first when a draft is dirty, for both swap and reload", () => {
    expect(planAssetReload(LOADED, NEW_CSS, { draftDirty: true })).toMatchObject({
      action: "warn",
      pending: "swap-stylesheet",
    });
    expect(planAssetReload(LOADED, NEW_JS, { draftDirty: true })).toEqual({
      action: "warn",
      pending: "reload-document",
    });
  });

  it("treats invalid manifests as a safe no-op", () => {
    for (const bad of [null, "x", { "main.js": "main.js" }, { "main.js": 1, "styles.css": "styles.1111aaaa.css" }]) {
      expect(planAssetReload(bad, NEW_CSS, { draftDirty: false })).toEqual({ action: "none" });
      expect(planAssetReload(LOADED, bad, { draftDirty: false })).toEqual({ action: "none" });
    }
  });

  it("reads the loaded manifest from the DOM and swaps the stylesheet in place", () => {
    document.head.innerHTML =
      '<link rel="stylesheet" href="/assets/styles.1111aaaa.css"><script src="/assets/main.aaaa1111.js"></script>';
    expect(loadedAssetManifest()).toEqual(LOADED);
    expect(swapStylesheet("/assets/styles.2222bbbb.css")).toBe(true);
    expect(document.querySelector("link")?.getAttribute("href")).toBe("/assets/styles.2222bbbb.css");
    document.head.innerHTML = "";
    expect(loadedAssetManifest()).toBeNull();
    expect(swapStylesheet("/assets/styles.2222bbbb.css")).toBe(false);
  });

  it("applies a css-only change without reloading, and a js change by reloading", async () => {
    const swap = vi.fn();
    const reload = vi.fn();
    const base = {
      loaded: () => LOADED,
      draftDirty: () => false,
      warn: () => true,
      swap,
      reload,
    };
    await expect(checkAssetsAfterReconnect({ ...base, fetchManifest: async () => NEW_CSS })).resolves.toBe(
      "swap-stylesheet",
    );
    expect(swap).toHaveBeenCalledWith("/assets/styles.2222bbbb.css");
    expect(reload).not.toHaveBeenCalled();
    await expect(checkAssetsAfterReconnect({ ...base, fetchManifest: async () => NEW_JS })).resolves.toBe(
      "reload-document",
    );
    expect(reload).toHaveBeenCalledOnce();
    await expect(checkAssetsAfterReconnect({ ...base, fetchManifest: async () => LOADED })).resolves.toBe("none");
  });

  it("does not apply anything when the dirty-draft warning is declined or the fetch fails", async () => {
    const swap = vi.fn();
    const reload = vi.fn();
    const base = { loaded: () => LOADED, draftDirty: () => true, swap, reload };
    await expect(
      checkAssetsAfterReconnect({ ...base, fetchManifest: async () => NEW_CSS, warn: () => false }),
    ).resolves.toBe("warn");
    expect(swap).not.toHaveBeenCalled();
    await expect(
      checkAssetsAfterReconnect({
        ...base,
        draftDirty: () => false,
        fetchManifest: async () => {
          throw new Error("offline");
        },
        warn: () => true,
      }),
    ).resolves.toBe("none");
    expect(reload).not.toHaveBeenCalled();
  });
});
