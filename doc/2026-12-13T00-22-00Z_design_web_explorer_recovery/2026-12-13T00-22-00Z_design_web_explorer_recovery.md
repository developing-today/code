# Explorer on small screens and restricted browsers

ID should let a user find, reopen and edit a file on a narrow screen. The server-rendered page, SPA swaps and WebSocket refreshes should agree on the current filters. A storage exception during theme or identity setup must not strand the entire interface before navigation or editing starts.

Keep native GET forms available. Use the current controls for changes and pagination, listen to input (including paste and software keyboards), and avoid re-running a detached page's work. Wrap the navigation, file tools and metadata at narrow widths, retain the existing three themes, and expose the current choice to assistive technology. Local storage is best effort. When it cannot be used the browser may keep the active identity only until the page is reloaded. Keep a known identity through a transient server error, and never show a failed name removal as a successful save.

## Verification

Verified when browser and DOM checks demonstrate a reachable file link and controls on a phone, search and pagination retaining filters, working theme controls across navigation even without storage, and a clear distinction between rejected and confirmed profile changes. The release check also includes the browser build and TypeScript checks.
