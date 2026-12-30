/** An explicit server origin, never a link containing app data or credentials. */
export function serverOrigin(value: string): string | null {
  const raw = value.trim();
  // A control character anywhere refuses the value, before the shape check.
  if ([...raw].some((ch) => ch.charCodeAt(0) < 0x20 || ch.charCodeAt(0) === 0x7f)) return null;
  if (!/^https?:\/\/[^/?#@\\\s]+\/?$/i.test(raw)) return null;
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return null;
  }
  if (url.username || url.password || url.pathname !== "/" || url.search || url.hash) return null;
  if (url.protocol === "https:") return url.origin;
  // No cleartext server handles except the explicit loopback development hosts.
  if (!/^http:\/\/(?:localhost|127\.0\.0\.1|\[::1\])(?::[0-9]+)?\/?$/i.test(raw)) return null;
  return url.origin;
}

/** Delegate so a settings panel loaded by client-side navigation also works. */
export function bindServerOpener(root: Document = document): void {
  const formFor = (target: EventTarget | null) =>
    target instanceof Element ? target.closest<HTMLFormElement>("form[data-server-opener]") : null;
  const clear = (form: HTMLFormElement) => {
    const link = form.querySelector<HTMLAnchorElement>("[data-server-open]");
    if (link) {
      link.hidden = true;
      link.removeAttribute("href");
      link.textContent = "";
    }
    const status = form.querySelector("[data-server-status]");
    if (status) status.textContent = "";
  };
  root.addEventListener("input", (event) => {
    const form = formFor(event.target);
    if (form) clear(form);
  });
  root.addEventListener("submit", (event) => {
    const form = formFor(event.target);
    if (!form) return;
    event.preventDefault();
    clear(form);
    const field = form.querySelector<HTMLInputElement>("[data-server-origin]");
    const status = form.querySelector("[data-server-status]");
    const link = form.querySelector<HTMLAnchorElement>("[data-server-open]");
    if (!field || !status || !link) return;
    const origin = serverOrigin(field.value);
    if (!origin || origin === root.location?.origin) {
      status.textContent = origin
        ? "You are already on this server."
        : "Enter just an HTTPS server address, such as https://id.example.";
      return;
    }
    link.textContent = `Open ${origin} in a new tab`;
    link.href = origin;
    link.hidden = false;
    status.textContent = `Ready to open ${origin}. This tab and its drafts stay here.`;
  });
  root.addEventListener("click", (event) => {
    const form = formFor(event.target);
    const link = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>("[data-server-open]") : null;
    if (!form || !link) return;
    const field = form.querySelector<HTMLInputElement>("[data-server-origin]");
    if (!field || serverOrigin(field.value) !== link.getAttribute("href") || link.hidden) {
      event.preventDefault();
      clear(form);
    }
  });
}
