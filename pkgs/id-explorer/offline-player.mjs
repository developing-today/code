// Strip the known online resources before injecting the self-contained
// edition. HTML formatters may wrap the closing tag across two lines.
export function offlinePlayer(html) {
  const shell = html
    .replace(/<p>\s*<a\s+href="\/try\/player\/replays\/"\s*>\s*Public replay library\s*<\/a\s*>\s*<\/p\s*>/,"")
    .replace(/<link rel="stylesheet"[^>]+>/g,"")
    .replace(/<link\s+rel="icon"[\s\S]*?\/>/g,"")
    .replace(/<a class="skip-link"[^>]*>[^<]*<\/a\s*>/,"")
    .replace(/<script type="module"[^>]+><\/script\s*>/,"")
    .replace(/<button\b[^>]*\bid="player-sidebar-reopen"[^>]*>[\s\S]*?<\/button\s*>/,"")
    .replace(/<aside\b[^>]*\bdata-public-room\b[^>]*>[\s\S]*?<\/aside\s*>/,"")
    .replace(/<a\s+id="offline"[^>]*>[^<]*<\/a\s*>/,'<span id="offline" hidden></span>');
  if (/\b(?:href|src)\s*=/i.test(shell)) throw new Error("External Midway resource");
  return shell;
}
