package today.developing.id.launchpad;

import org.json.JSONObject;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.URL;
import java.util.Objects;
import java.util.regex.Pattern;
import javax.net.ssl.HttpsURLConnection;



/** Only the active Launchpad posting ID belongs in the app bar. Offline play caches saves locally until synced. */
final class AppSession {
    static final AppSession GUEST = new AppSession("Sign in", "This app is signed out.", false, true);
    static final AppSession CHECKING = new AppSession("Checking…", "Checking your app sign-in.", false, false);
    static final AppSession UNVERIFIED = new AppSession("Check ID", "App sign-in could not be verified.", false, false);
    static final AppSession REVOKED = new AppSession("Sign in", "Your app sign-in expired.", false, true);
    static final int MAX_RESPONSE_BYTES = 32768;
    static final int CONNECT_TIMEOUT_MS = 4500;
    static final int READ_TIMEOUT_MS = 4500;
    static final int ACCOUNT_TAIL_LENGTH = 8;
    static final String PROFILE_PATH = "/try/player/profile";
    static final String SESSION_COOKIE_NAME = "__Host-launchpad";
    private static final Pattern USER_ID = Pattern.compile("u-[0-9a-f]{64}");
    private static final Pattern SESSION_TOKEN = Pattern.compile("[0-9a-f]{64}");
    final String label, description, svg, rgb;
    final boolean signedIn;
    final boolean confirmedSignedOut;
    /** The signed-in user's graph identity (`u-<hex>`), retained
     * for scoped first-party calls (Atlas search, #30921). Null
     * unless signed in; never rendered — the badge shows only the
     * account tail, exactly as before. */
    final String userId;
    private AppSession(String label, String description, boolean signedIn, boolean confirmedSignedOut) {
        this(label, description, signedIn, confirmedSignedOut, "", "", null);
    }
    private AppSession(String label, String description, boolean signedIn, boolean confirmedSignedOut,
                       String svg, String rgb) {
        this(label, description, signedIn, confirmedSignedOut, svg, rgb, null);
    }
    private AppSession(String label, String description, boolean signedIn, boolean confirmedSignedOut,
                       String svg, String rgb, String userId) {
        this.svg = svg;
        this.rgb = rgb;
        this.label = label;
        this.description = description;
        this.signedIn = signedIn;
        this.confirmedSignedOut = confirmedSignedOut;
        this.userId = userId;
    }
    /** The signed-in user's graph identity, or null when signed out. */
    String userId() {
        return signedIn ? userId : null;
    }
    boolean isSettled() {
        return this != CHECKING;
    }
    boolean isGuest() {
        return !signedIn && equals(GUEST);
    }
    boolean isChecking() {
        return this == CHECKING;
    }
    boolean isUnverified() {
        return !signedIn && equals(UNVERIFIED);
    }
    boolean isRevoked() {
        return !signedIn && equals(REVOKED);
    }
    static boolean isValidUserId(String id) {
        return id != null && USER_ID.matcher(id).matches();
    }
    static boolean isValidSessionToken(String session) {
        return session != null && SESSION_TOKEN.matcher(session).matches();
    }
    static String accountTail(String userId) {
        return isValidUserId(userId) ? userId.substring(userId.length() - ACCOUNT_TAIL_LENGTH) : null;
    }
    static String cookieHeader(String session) {
        return isValidSessionToken(session) ? SESSION_COOKIE_NAME + "=" + session : null;
    }
    static AppSession fromJson(String raw) {
        if (raw == null || raw.isEmpty() || raw.length() > MAX_RESPONSE_BYTES) return UNVERIFIED;
        try {
            return from(new JSONObject(raw));
        } catch (Exception invalid) {
            return UNVERIFIED;
        }
    }
    static AppSession from(JSONObject profile) {
        if (profile == null) return UNVERIFIED;
        Object id = profile.opt("id");
        if (id == JSONObject.NULL) return GUEST;
        if (!(id instanceof String)) return UNVERIFIED;
        String tail = accountTail((String) id);
        if (tail == null) return UNVERIFIED;
        String name = profile.optString("name", "").trim();
        if (!name.matches("[\\p{L}\\p{N} ._-]{1,48}") || name.equals(id) || name.equals(tail)) name = "Player";
        String symbol = profile.optString("symbol", "");
        String label = symbol.matches("[🌱🦊🐙🦉🐝🐢🌻🪐🌙🌊🍄🦋]") ? symbol + " " + name : name;
        return new AppSession(label, "Signed in to this app as " + name + ".", true, false,
                profile.optString("svg", ""), profile.optString("rgb", ""), (String) id);
    }
    static AppSession check(String session) {
        String cookie = cookieHeader(session);
        if (cookie == null) return UNVERIFIED;
        // Fixed first-party URL only. No redirects, browser cookies, disk cache or WebView bridge.
        try {
            HttpsURLConnection connection = (HttpsURLConnection)
                    new URL(Catalog.ORIGIN + PROFILE_PATH).openConnection();
            try {
                connection.setInstanceFollowRedirects(false);
                connection.setUseCaches(false);
                connection.setConnectTimeout(CONNECT_TIMEOUT_MS);
                connection.setReadTimeout(READ_TIMEOUT_MS);
                connection.setRequestProperty("Cookie", cookie);
                connection.setRequestProperty("Accept", "application/vnd.launchpad.badge+json");
                int status = connection.getResponseCode();
                if (status == 401 || status == 403) return REVOKED;
                if (status != 200) return UNVERIFIED;
                try (InputStream input = connection.getInputStream()) {
                    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
                    byte[] buffer = new byte[512];
                    for (int n; (n = input.read(buffer)) != -1;) {
                        if (bytes.size() + n > MAX_RESPONSE_BYTES) return UNVERIFIED;
                        bytes.write(buffer, 0, n);
                    }
                    return fromJson(bytes.toString("UTF-8"));
                }
            } finally {
                connection.disconnect();
            }
        } catch (Exception unavailable) {
            return UNVERIFIED;
        }
    }
    @Override public boolean equals(Object other) {
        if (this == other) return true;
        if (!(other instanceof AppSession)) return false;
        AppSession that = (AppSession) other;
        return signedIn == that.signedIn && label.equals(that.label) && description.equals(that.description);
    }
    @Override public int hashCode() {
        return Objects.hash(label, description, signedIn);
    }
    @Override public String toString() {
        return "AppSession{signedIn=" + signedIn + "}";
    }
    /** Returns the "#xxxxxxxx" account tail tag when signed in, or null otherwise. */
    String accountTag() {
        if (!signedIn || label == null) return null;
        int hash = label.indexOf('#');
        return hash >= 0 ? label.substring(hash) : null;
    }
    /** Extracts a validated session token from a Cookie header; fails closed on duplicates or invalid values. */
    static String extractSessionTokenFromCookieHeader(String cookieHeader) {
        if (cookieHeader == null || cookieHeader.isEmpty()) return null;
        String found = null;
        int start = 0;
        int len = cookieHeader.length();
        while (start <= len) {
            int semi = cookieHeader.indexOf(';', start);
            if (semi < 0) semi = len;
            String part = cookieHeader.substring(start, semi).trim();
            int eq = part.indexOf('=');
            if (eq > 0) {
                String name = part.substring(0, eq).trim();
                if (SESSION_COOKIE_NAME.equals(name)) {
                    String value = part.substring(eq + 1).trim();
                    if (!isValidSessionToken(value)) return null;
                    if (found != null && !found.equals(value)) return null;
                    found = value;
                }
            }
            if (semi == len) break;
            start = semi + 1;
        }
        return found;
    }
    /** Builds the HTTPS profile endpoint URL for an origin, or null if origin is not a valid https:// base. */
    static String profileEndpointUrl(String origin) {
        if (origin == null) return null;
        String trimmed = origin.trim();
        if (!trimmed.startsWith("https://") || trimmed.length() <= "https://".length()) return null;
        while (trimmed.endsWith("/")) {
            trimmed = trimmed.substring(0, trimmed.length() - 1);
        }
        if (trimmed.length() <= "https://".length()) return null;
        return trimmed + PROFILE_PATH;
    }
    /** Constructs a signed-in AppSession from a validated user ID, or UNVERIFIED if invalid. */
    static AppSession signedInForUserId(String userId) {
        String tail = accountTail(userId);
        if (tail == null) return UNVERIFIED;
        return new AppSession("Account\n#" + tail, "Signed in to this app as #" + tail + ".", true, false,
                "", "", userId);
    }
}
