// Pure TypeScript helper for CSP-safe UI pages (/settings/hosts, /settings/pools,
// /settings/enroll) and minimal inline placeholder QR badge generator (SVG
// with zero external assets, strict nonce CSP, zero innerHTML, zero web storage).

export function generatePageNonce(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(18));
  return btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function cspHeaders(nonce: string): Record<string, string> {
  return {
    "content-type": "text/html; charset=utf-8",
    "cache-control": "no-store",
    "x-content-type-options": "nosniff",
    "content-security-policy": `default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'; img-src 'self' data:; media-src 'self' mediastream:; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'`,
  };
}

/**
 * Render a deterministic, CSP-safe SVG matrix representation for a URL/code.
 * (No external requests; paired with copyable URL & text user_code.)
 */
export function renderSimpleQrMatrixSvg(payload: string): string {
  const size = 21;
  const cells: string[] = [];
  let hash = 2166136261;
  for (let i = 0; i < payload.length; i++) {
    hash ^= payload.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  const drawFinder = (ox: number, oy: number) => {
    for (let y = 0; y < 7; y++) {
      for (let x = 0; x < 7; x++) {
        const edge = x === 0 || x === 6 || y === 0 || y === 6;
        const inner = x >= 2 && x <= 4 && y >= 2 && y <= 4;
        if (edge || inner) cells.push(`<rect x="${ox + x}" y="${oy + y}" width="1" height="1"/>`);
      }
    }
  };
  drawFinder(0, 0);
  drawFinder(size - 7, 0);
  drawFinder(0, size - 7);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const inFinder = (x < 8 && y < 8) || (x >= size - 8 && y < 8) || (x < 8 && y >= size - 8);
      if (inFinder) continue;
      hash ^= (x * 31 + y * 17) ^ payload.charCodeAt((x + y) % Math.max(payload.length, 1));
      hash = Math.imul(hash, 16777619);
      if ((hash >>> 0) % 2 === 0) {
        cells.push(`<rect x="${x}" y="${y}" width="1" height="1"/>`);
      }
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}" width="168" height="168" role="img" aria-label="Enrollment code matrix" fill="currentColor"><rect width="${size}" height="${size}" fill="#fff"/><g fill="#111">${cells.join("")}</g></svg>`;
}
