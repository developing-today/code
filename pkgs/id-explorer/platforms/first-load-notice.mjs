// Shared First-Load Copyright, Author & License Notice Module (M2).
//
// Pure ES module with zero DOM globals accessed at import time (safe in Node/SSR/tests).
// - Super cabinets: fast full-screen overlay (~1.2s auto-dismiss; any key/pointer/gamepad skips).
// - Website (Player, Launchpad, /try/system/): compact non-blocking dismissible banner toast.
// - Shared preference key: localStorage["id.hideFirstLoadNotice"] === "1".

export const HIDE_FIRST_LOAD_NOTICE_KEY = "id.hideFirstLoadNotice";

const FORBIDDEN_URL_CHARS_RE = /[\u0000-\u001f\u007f\\\s"'<>]/;
const SKIP_EVENTS = ["keydown", "pointerdown", "mousedown", "touchstart"];

function cleanString(value) {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function safeHttpUrl(value) {
  const s = cleanString(value);
  if (!s || FORBIDDEN_URL_CHARS_RE.test(s)) return null;
  let parsed;
  try {
    parsed = new URL(s);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
  if (parsed.username || parsed.password) return null;
  return s;
}

const DT_CODE_COMMIT_RE =
  /^https:\/\/github\.com\/developing-today\/code\/(?:tree|blob|commit)\/([0-9a-f]{40})(?:\/.*)?$/;
const SPDX_OPERATORS = new Set(["OR", "AND", "WITH"]);
const SPDX_ID_RE = /^[A-Za-z0-9][A-Za-z0-9.+-]*$/;

function extractPrimarySpdxId(license) {
  const s = cleanString(license);
  if (!s) return null;
  const tokens = s.replace(/[()]/g, " ").split(/\s+/).filter(Boolean);
  for (const tok of tokens) {
    if (SPDX_OPERATORS.has(tok.toUpperCase())) continue;
    if (SPDX_ID_RE.test(tok)) return tok;
  }
  return null;
}

export function deriveDefaultLicenseUrl(license, sourceUrl) {
  const safeSrc = safeHttpUrl(sourceUrl);
  if (safeSrc) {
    const match = DT_CODE_COMMIT_RE.exec(safeSrc);
    if (match) {
      return `https://github.com/developing-today/code/blob/${match[1]}/LICENSE-MIT`;
    }
  }
  const primaryId = extractPrimarySpdxId(license);
  if (primaryId) {
    return `https://spdx.org/licenses/${encodeURIComponent(primaryId)}.html`;
  }
  return null;
}

export function resolveLicenseUrl(licenseUrl, license, sourceUrl) {
  if (licenseUrl !== undefined && licenseUrl !== null && String(licenseUrl).trim() !== "") {
    return safeHttpUrl(licenseUrl);
  }
  return safeHttpUrl(deriveDefaultLicenseUrl(license, sourceUrl));
}

function safeGetLocalStorage() {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

export function isFirstLoadNoticeHidden(storage) {
  try {
    const store = storage !== undefined ? storage : safeGetLocalStorage();
    if (!store || typeof store.getItem !== "function") return false;
    return store.getItem(HIDE_FIRST_LOAD_NOTICE_KEY) === "1";
  } catch {
    return false;
  }
}

export function setFirstLoadNoticeHidden(hidden, storage) {
  try {
    const store = storage !== undefined ? storage : safeGetLocalStorage();
    if (!store) return;
    if (Boolean(hidden)) {
      if (typeof store.setItem === "function") {
        store.setItem(HIDE_FIRST_LOAD_NOTICE_KEY, "1");
      }
    } else if (typeof store.removeItem === "function") {
      store.removeItem(HIDE_FIRST_LOAD_NOTICE_KEY);
    } else if (typeof store.setItem === "function") {
      store.setItem(HIDE_FIRST_LOAD_NOTICE_KEY, "0");
    }
  } catch {
    // Ignore storage SecurityError / QuotaExceededError in restricted contexts.
  }
}

function removeElement(el) {
  if (!el) return;
  try {
    if (typeof el.remove === "function") {
      el.remove();
    } else if (el.parentNode && typeof el.parentNode.removeChild === "function") {
      el.parentNode.removeChild(el);
    }
  } catch {
    // Ignore DOM detach errors.
  }
}

function createSourceLinksBlock(doc, sourceUrl, vendorUrl) {
  const safeSource = safeHttpUrl(sourceUrl);
  const safeVendor = safeHttpUrl(vendorUrl);
  if (!safeSource && !safeVendor) return null;

  const box = doc.createElement("div");
  box.className = "id-first-load-links";
  if (box.style) {
    box.style.display = "flex";
    box.style.flexDirection = "column";
    box.style.gap = "4px";
    box.style.marginTop = "6px";
  }

  if (safeSource) {
    const p = doc.createElement("p");
    p.className = "id-first-load-source";
    if (p.style) p.style.margin = "0";
    p.appendChild(doc.createTextNode("True Source: "));
    const a = doc.createElement("a");
    a.setAttribute("href", safeSource);
    a.setAttribute("target", "_blank");
    a.setAttribute("rel", "noopener noreferrer");
    a.setAttribute("data-notice-link", "true-source");
    a.textContent = safeSource;
    p.appendChild(a);
    box.appendChild(p);
  }

  if (safeVendor) {
    const p = doc.createElement("p");
    p.className = "id-first-load-vendor";
    if (p.style) p.style.margin = "0";
    p.appendChild(doc.createTextNode("Vendor Mirror: "));
    const a = doc.createElement("a");
    a.setAttribute("href", safeVendor);
    a.setAttribute("target", "_blank");
    a.setAttribute("rel", "noopener noreferrer");
    a.setAttribute("data-notice-link", "vendor-mirror");
    a.textContent = safeVendor;
    p.appendChild(a);
    box.appendChild(p);
  }

  return box;
}

function invokeOnceSafe(fn) {
  if (typeof fn !== "function") return;
  try {
    fn();
  } catch {
    // Never let callback errors leave listeners dangling.
  }
}

export function showSuperFirstLoadNotice(options = {}) {
  const {
    container,
    title,
    license,
    licenseUrl,
    author,
    copyright,
    sourceUrl,
    vendorUrl,
    autoDismissMs = 1200,
    onDone,
    storage,
    document: docOpt,
    window: winOpt,
  } = options || {};

  if (isFirstLoadNoticeHidden(storage)) {
    invokeOnceSafe(onDone);
    return {
      element: null,
      dismiss() {},
      get dismissed() {
        return true;
      },
    };
  }

  const doc = docOpt || container?.ownerDocument || globalThis.document;
  const win = winOpt || doc?.defaultView || globalThis;
  if (!container || !doc || typeof doc.createElement !== "function") {
    invokeOnceSafe(onDone);
    return {
      element: null,
      dismiss() {},
      get dismissed() {
        return true;
      },
    };
  }

  const overlay = doc.createElement("div");
  overlay.className = "id-first-load-overlay";
  overlay.setAttribute("role", "dialog");
  overlay.setAttribute("aria-modal", "true");
  overlay.setAttribute("aria-label", "License and copyright notice");
  overlay.setAttribute("data-first-load-notice", "super");
  if (overlay.style) {
    overlay.style.position = "fixed";
    overlay.style.inset = "0";
    overlay.style.zIndex = "9999";
    overlay.style.display = "flex";
    overlay.style.alignItems = "center";
    overlay.style.justifyContent = "center";
    overlay.style.padding = "24px";
    overlay.style.background = "rgba(7, 13, 22, 0.92)";
    overlay.style.color = "#ecf5ff";
    overlay.style.fontFamily = "system-ui, -apple-system, sans-serif";
  }

  const card = doc.createElement("div");
  card.className = "id-first-load-card";
  if (card.style) {
    card.style.maxWidth = "560px";
    card.style.width = "100%";
    card.style.padding = "20px 24px";
    card.style.borderRadius = "12px";
    card.style.border = "1px solid rgba(124, 247, 214, 0.35)";
    card.style.background = "rgba(12, 22, 36, 0.96)";
    card.style.boxShadow = "0 16px 40px rgba(0, 0, 0, 0.45)";
  }

  const heading = doc.createElement("h2");
  heading.className = "id-first-load-title";
  heading.textContent = cleanString(title) || "Notice";
  if (heading.style) heading.style.margin = "0 0 8px 0";
  card.appendChild(heading);

  const licText = cleanString(license);
  const resolvedLicenseUrl = resolveLicenseUrl(licenseUrl, licText, sourceUrl);
  if (licText || resolvedLicenseUrl) {
    const p = doc.createElement("p");
    p.className = "id-first-load-license";
    if (p.style) p.style.margin = "4px 0";
    p.appendChild(doc.createTextNode("License: "));
    if (resolvedLicenseUrl) {
      const a = doc.createElement("a");
      a.setAttribute("href", resolvedLicenseUrl);
      a.setAttribute("target", "_blank");
      a.setAttribute("rel", "noopener noreferrer");
      a.setAttribute("data-notice-link", "license");
      a.textContent = licText || resolvedLicenseUrl;
      p.appendChild(a);
    } else {
      p.appendChild(doc.createTextNode(licText));
    }
    card.appendChild(p);
  }

  const authorText = cleanString(author);
  if (authorText) {
    const p = doc.createElement("p");
    p.className = "id-first-load-author";
    if (p.style) p.style.margin = "4px 0";
    p.textContent = `Author: ${authorText}`;
    card.appendChild(p);
  }

  const copyrightText = cleanString(copyright);
  if (copyrightText) {
    const p = doc.createElement("p");
    p.className = "id-first-load-copyright";
    if (p.style) p.style.margin = "4px 0";
    p.textContent = copyrightText;
    card.appendChild(p);
  }

  const linksBlock = createSourceLinksBlock(doc, sourceUrl, vendorUrl);
  if (linksBlock) {
    card.appendChild(linksBlock);
  }

  const hint = doc.createElement("p");
  hint.className = "id-first-load-hint";
  if (hint.style) {
    hint.style.margin = "12px 0 0 0";
    hint.style.opacity = "0.75";
    hint.style.fontSize = "0.85em";
  }
  hint.textContent = "Press any key, button, or click to continue";
  card.appendChild(hint);

  overlay.appendChild(card);
  container.appendChild(overlay);

  let done = false;
  let timerId = null;
  let rafId = null;

  const eventTarget =
    win && typeof win.addEventListener === "function"
      ? win
      : doc && typeof doc.addEventListener === "function"
        ? doc
        : null;
  const raf =
    typeof win?.requestAnimationFrame === "function"
      ? win.requestAnimationFrame.bind(win)
      : typeof globalThis.requestAnimationFrame === "function"
        ? globalThis.requestAnimationFrame.bind(globalThis)
        : null;
  const caf =
    typeof win?.cancelAnimationFrame === "function"
      ? win.cancelAnimationFrame.bind(win)
      : typeof globalThis.cancelAnimationFrame === "function"
        ? globalThis.cancelAnimationFrame.bind(globalThis)
        : null;

  const onSkipEvent = (event) => {
    if (done) return;
    if (event && event.type !== "keydown") {
      const target = event.target;
      const isLink =
        target?.tagName?.toUpperCase?.() === "A" ||
        (typeof target?.closest === "function" && Boolean(target.closest("a[href]")));
      if (isLink) return;
    }
    try {
      if (event && typeof event.stopPropagation === "function") {
        event.stopPropagation();
      }
    } catch {
      // Ignore synthetic event errors.
    }
    dismiss();
  };

  function dismiss() {
    if (done) return;
    done = true;
    if (timerId !== null) {
      clearTimeout(timerId);
      timerId = null;
    }
    if (rafId !== null && typeof caf === "function") {
      try {
        caf(rafId);
      } catch {
        // Ignore cancelAnimationFrame errors.
      }
      rafId = null;
    }
    if (eventTarget && typeof eventTarget.removeEventListener === "function") {
      for (const evt of SKIP_EVENTS) {
        try {
          eventTarget.removeEventListener(evt, onSkipEvent, { capture: true });
        } catch {
          // Ignore removeEventListener errors.
        }
      }
    }
    removeElement(overlay);
    invokeOnceSafe(onDone);
  }

  if (eventTarget && typeof eventTarget.addEventListener === "function") {
    for (const evt of SKIP_EVENTS) {
      try {
        eventTarget.addEventListener(evt, onSkipEvent, { capture: true });
      } catch {
        // Ignore addEventListener errors.
      }
    }
  }

  if (Number.isFinite(autoDismissMs) && autoDismissMs >= 0) {
    timerId = setTimeout(dismiss, autoDismissMs);
  }

  let prevPressedPads = null;
  const pollGamepad = () => {
    if (done) return;
    try {
      const nav = win?.navigator || globalThis.navigator;
      const pads = typeof nav?.getGamepads === "function" ? nav.getGamepads() : null;
      const currentPressedPads = new Map();
      let risingEdge = false;
      if (pads) {
        for (let i = 0; i < pads.length; i += 1) {
          const pad = pads[i];
          if (!pad || !pad.buttons) continue;
          const pressedSet = new Set();
          const prevSet = prevPressedPads?.get(i);
          for (let j = 0; j < pad.buttons.length; j += 1) {
            const btn = pad.buttons[j];
            if (btn && (btn.pressed || (typeof btn.value === "number" && btn.value > 0.5))) {
              pressedSet.add(j);
              if (prevPressedPads !== null && (!prevSet || !prevSet.has(j))) {
                risingEdge = true;
              }
            }
          }
          currentPressedPads.set(i, pressedSet);
        }
      }
      prevPressedPads = currentPressedPads;
      if (risingEdge) {
        dismiss();
        return;
      }
    } catch {
      // Ignore gamepad API errors in restricted contexts.
    }
    if (!done && typeof raf === "function") {
      rafId = raf(pollGamepad);
    }
  };

  if (typeof raf === "function") {
    rafId = raf(pollGamepad);
  }

  return {
    element: overlay,
    dismiss,
    get dismissed() {
      return done;
    },
  };
}

export function showWebNoticeToast(options = {}) {
  const {
    container,
    title,
    license,
    licenseUrl,
    author,
    copyright,
    sourceUrl,
    vendorUrl,
    autoDismissMs = 3500,
    onOpenNotices,
    onHideChange,
    storage,
    document: docOpt,
  } = options || {};

  if (isFirstLoadNoticeHidden(storage)) {
    return {
      element: null,
      dismiss() {},
      get dismissed() {
        return true;
      },
    };
  }

  const doc = docOpt || container?.ownerDocument || globalThis.document;
  if (!container || !doc || typeof doc.createElement !== "function") {
    return {
      element: null,
      dismiss() {},
      get dismissed() {
        return true;
      },
    };
  }

  const toast = doc.createElement("aside");
  toast.className = "id-first-load-toast";
  toast.setAttribute("role", "status");
  toast.setAttribute("aria-live", "polite");
  toast.setAttribute("aria-label", "License and copyright notice");
  toast.setAttribute("data-first-load-notice", "web-toast");
  if (toast.style) {
    toast.style.position = "fixed";
    toast.style.right = "16px";
    toast.style.bottom = "16px";
    toast.style.zIndex = "9500";
    toast.style.maxWidth = "420px";
    toast.style.padding = "12px 14px";
    toast.style.borderRadius = "10px";
    toast.style.border = "1px solid rgba(124, 247, 214, 0.35)";
    toast.style.background = "rgba(11, 20, 34, 0.96)";
    toast.style.color = "#ecf5ff";
    toast.style.boxShadow = "0 10px 28px rgba(0, 0, 0, 0.35)";
    toast.style.fontFamily = "system-ui, -apple-system, sans-serif";
    toast.style.fontSize = "0.875rem";
  }

  const body = doc.createElement("div");
  body.className = "id-first-load-toast-body";

  const titleEl = doc.createElement("strong");
  titleEl.className = "id-first-load-title";
  titleEl.textContent = cleanString(title) || "Notice";
  body.appendChild(titleEl);

  const licText = cleanString(license);
  const resolvedLicenseUrl = resolveLicenseUrl(licenseUrl, licText, sourceUrl);
  const authorText = cleanString(author);
  const copyrightText = cleanString(copyright);
  if (licText || resolvedLicenseUrl || authorText || copyrightText) {
    const metaP = doc.createElement("p");
    metaP.className = "id-first-load-meta";
    if (metaP.style) metaP.style.margin = "4px 0";
    let hasPrev = false;
    const appendSep = () => {
      if (hasPrev) metaP.appendChild(doc.createTextNode(" · "));
      hasPrev = true;
    };
    if (licText || resolvedLicenseUrl) {
      appendSep();
      metaP.appendChild(doc.createTextNode("License: "));
      if (resolvedLicenseUrl) {
        const a = doc.createElement("a");
        a.setAttribute("href", resolvedLicenseUrl);
        a.setAttribute("target", "_blank");
        a.setAttribute("rel", "noopener noreferrer");
        a.setAttribute("data-notice-link", "license");
        a.textContent = licText || resolvedLicenseUrl;
        metaP.appendChild(a);
      } else {
        metaP.appendChild(doc.createTextNode(licText));
      }
    }
    if (authorText) {
      appendSep();
      metaP.appendChild(doc.createTextNode(`Author: ${authorText}`));
    }
    if (copyrightText) {
      appendSep();
      metaP.appendChild(doc.createTextNode(copyrightText));
    }
    body.appendChild(metaP);
  }

  const linksBlock = createSourceLinksBlock(doc, sourceUrl, vendorUrl);
  if (linksBlock) {
    body.appendChild(linksBlock);
  }

  toast.appendChild(body);

  let done = false;
  let timerId = null;

  function dismiss() {
    if (done) return;
    done = true;
    if (timerId !== null) {
      clearTimeout(timerId);
      timerId = null;
    }
    removeElement(toast);
  }

  const actions = doc.createElement("div");
  actions.className = "id-first-load-toast-actions";
  if (actions.style) {
    actions.style.display = "flex";
    actions.style.flexWrap = "wrap";
    actions.style.gap = "8px";
    actions.style.marginTop = "8px";
  }

  const makeBtn = (label, actionName, onClick) => {
    const btn = doc.createElement("button");
    btn.setAttribute("type", "button");
    btn.setAttribute("data-action", actionName);
    btn.textContent = label;
    if (typeof btn.addEventListener === "function") {
      btn.addEventListener("click", onClick);
    } else {
      btn.onclick = onClick;
    }
    return btn;
  };

  actions.appendChild(makeBtn("Dismiss", "dismiss", () => dismiss()));
  actions.appendChild(
    makeBtn("Don't show again", "dont-show-again", () => {
      setFirstLoadNoticeHidden(true, storage);
      if (typeof onHideChange === "function") {
        try {
          onHideChange(true);
        } catch {
          // Ignore callback error.
        }
      }
      dismiss();
    }),
  );
  actions.appendChild(
    makeBtn("Credits & Licenses", "open-notices", () => {
      dismiss();
      invokeOnceSafe(onOpenNotices);
    }),
  );

  toast.appendChild(actions);
  container.appendChild(toast);

  if (Number.isFinite(autoDismissMs) && autoDismissMs >= 0) {
    timerId = setTimeout(dismiss, autoDismissMs);
  }

  return {
    element: toast,
    dismiss,
    get dismissed() {
      return done;
    },
  };
}
