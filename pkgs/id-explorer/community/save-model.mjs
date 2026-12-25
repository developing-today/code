// The base is the last mutually acknowledged revision. An absent file is
// a cache miss unless the app explicitly committed a deletion.
export function reconcile(base,hash,remote,removed) {
  if (hash===null) {
    if (!remote) return "empty";
    if (remote.deleted) return "agree";
    if (!removed) return "pull";
    return base?.rev===remote.rev ? "remove" : "conflict";
  }
  if (!remote) return base ? "conflict" : "write";
  if (!remote.deleted && hash===remote.hash) return "agree";
  if (base?.rev===remote.rev) return "write";
  if (base && !base.deleted && base.hash===hash) return "pull";
  return "conflict";
}
