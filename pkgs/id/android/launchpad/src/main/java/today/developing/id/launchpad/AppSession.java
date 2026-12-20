package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import org.json.JSONTokener;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.regex.Pattern;

import javax.net.ssl.HttpsURLConnection;

/** Only the active Launchpad posting ID belongs in the app bar. Local saves have a separate owner. */
final class AppSession {
    static final AppSession GUEST = new AppSession("Sign in", "This app is signed out.", false);
    static final AppSession CHECKING = new AppSession("Checking…", "Checking your app sign-in.", false);
    static final AppSession UNVERIFIED = new AppSession("Check ID", "App sign-in could not be verified.", false);
    private static final int MAX_PROFILE_BYTES = 4096;
    private static final Pattern USER_ID = Pattern.compile("u-[0-9a-f]{64}");
    private static final Pattern SESSION_TOKEN = Pattern.compile("[0-9a-f]{64}");
    final String label, description;
    final boolean signedIn;

    private AppSession(String label, String description, boolean signedIn) {
        this.label = label;
        this.description = description;
        this.signedIn = signedIn;
    }

    static AppSession from(JSONObject profile) {
        if (profile == null) return UNVERIFIED;
        Object id = profile.opt("id");
        if (id == JSONObject.NULL) return GUEST;
        if (!(id instanceof String) || !USER_ID.matcher((String) id).matches()) return UNVERIFIED;
        String account = (String) id;
        String tail = account.substring(account.length() - 8);
        return new AppSession("Account\n#" + tail, "Signed in to this app as #" + tail + ".", true);
    }

    static AppSession parse(String body) {
        if (body == null || body.getBytes(StandardCharsets.UTF_8).length > MAX_PROFILE_BYTES) return UNVERIFIED;
        try {
            JSONTokener tokens = new JSONTokener(body);
            JSONObject profile = new JSONObject(tokens);
            if (tokens.nextClean() != 0) return UNVERIFIED;
            return from(profile);
        } catch (JSONException malformed) {
            return UNVERIFIED;
        }
    }

    static AppSession check(String session) {
        if (session == null || !SESSION_TOKEN.matcher(session).matches()) return UNVERIFIED;
        // Fixed first-party URL only. No redirects, browser cookies, disk cache or WebView bridge.
        try {
            HttpsURLConnection connection = (HttpsURLConnection)
                    new URL(Catalog.ORIGIN + "/try/player/profile").openConnection();
            try {
                connection.setInstanceFollowRedirects(false);
                connection.setUseCaches(false);
                connection.setConnectTimeout(4500);
                connection.setReadTimeout(4500);
                connection.setRequestProperty("Cookie", "__Host-launchpad=" + session);
                connection.setRequestProperty("Accept", "application/json");
                connection.setRequestProperty("Accept-Encoding", "identity");
                if (connection.getResponseCode() != 200 || connection.getContentLengthLong() > MAX_PROFILE_BYTES) {
                    return UNVERIFIED;
                }
                try (InputStream input = connection.getInputStream()) {
                    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
                    byte[] buffer = new byte[512];
                    for (int n; (n = input.read(buffer)) != -1;) {
                        if (bytes.size() + n > MAX_PROFILE_BYTES) return UNVERIFIED;
                        bytes.write(buffer, 0, n);
                    }
                    return parse(new String(bytes.toByteArray(), StandardCharsets.UTF_8));
                }
            } finally {
                connection.disconnect();
            }
        } catch (Exception unavailable) {
            return UNVERIFIED;
        }
    }
}
