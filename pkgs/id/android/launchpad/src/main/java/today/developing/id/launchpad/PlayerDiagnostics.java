package today.developing.id.launchpad;

/**
 * One-line logcat records for the offline player (#24694).
 *
 * <p>A WebView renderer that dies and a guest app that fails look the
 * same to a user: the player falls back to "unavailable". These records
 * keep the two apart, so a device check can tell a broken renderer from
 * a broken app. Guest text is clipped and flattened to one line, and app
 * ids are reduced to catalog-id characters, so a record never spans
 * lines or carries more than a short excerpt.
 */
final class PlayerDiagnostics {
    static final String TAG = "IdLaunchpadPlayer";
    static final int MAX_TEXT = 240;
    private static final int MAX_ID = 64;

    private PlayerDiagnostics() {}

    static String pageFinished(String app) {
        return "page-finished app=" + id(app);
    }

    static String rendererGone(String app, boolean crashed, int priorityAtExit) {
        return "renderer-gone app=" + id(app) + " crashed=" + crashed + " priority=" + priorityAtExit;
    }

    static String loadError(String app, int code, CharSequence description) {
        return "load-error app=" + id(app) + " code=" + code + " " + clip(description);
    }

    static String httpError(String app, int status, String path) {
        return "http-error app=" + id(app) + " status=" + status + " at=" + clip(lastSegment(path));
    }

    static String guestError(String app, String message, String source, int line) {
        return "guest-error app=" + id(app) + " at=" + clip(lastSegment(source)) + ":" + line + " " + clip(message);
    }

    /** A catalog id, or "none"; any other character becomes '_'. */
    static String id(String app) {
        if (app == null || app.isEmpty()) return "none";
        StringBuilder out = new StringBuilder(Math.min(app.length(), MAX_ID));
        for (int i = 0; i < app.length() && out.length() < MAX_ID; i++) {
            char c = app.charAt(i);
            boolean plain = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')
                    || c == '-' || c == '_' || c == '.';
            out.append(plain ? c : '_');
        }
        return out.toString();
    }

    /** One line of at most {@link #MAX_TEXT} characters; control characters become spaces. */
    static String clip(CharSequence text) {
        if (text == null) return "";
        StringBuilder out = new StringBuilder(Math.min(text.length(), MAX_TEXT + 1));
        for (int i = 0; i < text.length(); i++) {
            if (out.length() == MAX_TEXT) {
                out.append('\u2026');
                break;
            }
            char c = text.charAt(i);
            out.append(c < 0x20 || c == 0x7f ? ' ' : c);
        }
        return out.toString();
    }

    /** The last path segment of a URL or path, without its query or fragment. */
    static String lastSegment(String source) {
        if (source == null) return "";
        String path = source;
        int cut = path.length();
        int query = path.indexOf('?');
        int fragment = path.indexOf('#');
        if (query >= 0) cut = Math.min(cut, query);
        if (fragment >= 0) cut = Math.min(cut, fragment);
        path = path.substring(0, cut);
        int slash = path.lastIndexOf('/');
        return slash >= 0 ? path.substring(slash + 1) : path;
    }
}
