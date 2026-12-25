package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import javax.net.ssl.HttpsURLConnection;



/** Only the first-party Worker receives the Google credential. No redirects or browser cookies. */
final class GoogleExchange {
    // Credential Manager requests a token for the server. Android package
    // and signing-certificate registrations are maintained by Google.
    static final String WEB_CLIENT_ID = "709345419199-91gorg3mupd3m093vc1v7kiu7fv6546m.apps.googleusercontent.com";
    private static final Pattern SESSION = Pattern.compile("(?:^|;\\s*)__Host-launchpad=([a-f0-9]{64})(?=;|$)");
    private static final Pattern COOKIE = Pattern.compile(
            "__Host-launchpad=[0-9a-f]{64}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=604800");
    private static final Pattern HEX = Pattern.compile("[0-9a-f]{64}");
    private static final Pattern USER_ID = Pattern.compile("u-[0-9a-f]{64}");
    static String session(String cookies) {
        Matcher match = SESSION.matcher(cookies == null ? "" : cookies);
        return match.find() ? match.group(1) : "";
    }
    static final class Challenge {
        final String ticket, nonce;

        Challenge(JSONObject data) throws JSONException, Rejected {
            if (data == null) throw new JSONException("Invalid Google challenge");
            ticket = data.getString("ticket");
            JSONObject options = data.getJSONObject("options");
            if (!options.optBoolean("androidReady", false) || !WEB_CLIENT_ID.equals(options.getString("clientId"))) throw new Rejected("google_client");
            nonce = options.getString("nonce");
            if (!HEX.matcher(ticket).matches() || !HEX.matcher(nonce).matches()) {
                throw new JSONException("Invalid Google challenge");
            }
        }
    }
    static final class Login {
        final String id, cookie;

        Login(JSONObject body, String header) throws JSONException {
            if (body == null) throw new JSONException("Invalid Launchpad session");
            id = body.getString("id");
            if (!USER_ID.matcher(id).matches() || header == null || !COOKIE.matcher(header).matches()) {
                throw new JSONException("Invalid Launchpad session");
            }
            cookie = header;
        }
    }
    static Challenge start() throws IOException, JSONException {
        return post(new JSONObject().put("op", "google"), (body, header) -> new Challenge(body));
    }
    static Login finish(Challenge challenge, String token) throws IOException, JSONException {
        if (challenge == null || challenge.ticket == null) throw new JSONException("Invalid Google challenge");
        if (token == null || token.isEmpty() || token.length() > MAX_TOKEN_LENGTH) throw new JSONException("Invalid token");
        return post(new JSONObject().put("op", "finish").put("ticket", challenge.ticket)
                .put("response", new JSONObject().put("id", token)), Login::new);
    }
    static final class Rejected extends IOException {
        final boolean needsPairing;

        Rejected(String code) {
            super(messageFor(code));
            needsPairing = "google_client".equals(code);
        }
    }
    static String messageFor(String code) {
        if (code == null) return "Launchpad couldn’t verify this sign-in. Try again or use Google in your browser.";
        switch (code) {
            case "google_client": return "Continue Google sign-in in your browser.";
            case "google_keys": return "Google’s verification service is temporarily unavailable. Retry in a minute.";
            case "google_time":
            case "google_nonce": return "Your Google sign-in is out of date. Retry to start a fresh sign-in.";
            default: return "Launchpad couldn’t verify this sign-in. Try again or use Google in your browser.";
        }
    }
    private interface Reply<T> {
        T parse(JSONObject body, String header) throws JSONException, Rejected;
    }
    private static <T> T post(JSONObject command, Reply<T> reply) throws IOException, JSONException {
        HttpsURLConnection request = (HttpsURLConnection) new URL(Catalog.STORE + "auth").openConnection();
        try {
            request.setRequestProperty("User-Agent", "IDLaunchpadAndroid/1.0");
            request.setInstanceFollowRedirects(false);
            request.setUseCaches(false);
            request.setConnectTimeout(8000);
            request.setReadTimeout(15000);
            request.setRequestMethod("POST");
            request.setDoOutput(true);
            request.setRequestProperty("Origin", Catalog.ORIGIN);
            request.setRequestProperty("Content-Type", "application/json");
            byte[] payload = command.toString().getBytes(StandardCharsets.UTF_8);
            request.setFixedLengthStreamingMode(payload.length);
            try (OutputStream stream = request.getOutputStream()) {
                stream.write(payload);
            }
            int status = request.getResponseCode();
            if (status != 200 && status < 400) throw new IOException("Sign-in unavailable");
            try (InputStream stream = status == 200 ? request.getInputStream() : request.getErrorStream()) {
                if (stream == null) throw new IOException("Missing reply");
                ByteArrayOutputStream result = new ByteArrayOutputStream();
                byte[] chunk = new byte[1024];
                int n;
                while ((n = stream.read(chunk)) != -1) {
                    if (result.size() + n > 8192) throw new IOException("Invalid reply");
                    result.write(chunk, 0, n);
                }
                JSONObject body = new JSONObject(result.toString("UTF-8"));
                // Map provider errors locally. Never echo exception strings, credentials or server bodies.
                if (status != 200) throw new Rejected(body.optString("code", ""));
                return reply.parse(body, request.getHeaderField("Set-Cookie"));
            }
        } finally {
            request.disconnect();
        }
    }
    private GoogleExchange() {}
    static final int MAX_TOKEN_LENGTH = 16384;
    static final int MAX_REPLY_BYTES = 8192;
    static boolean isValidHexToken(String value) {
        return value != null && HEX.matcher(value).matches();
    }
    static boolean isValidUserId(String id) {
        return id != null && USER_ID.matcher(id).matches();
    }
    static boolean isValidSessionCookie(String header) {
        return header != null && COOKIE.matcher(header).matches();
    }
    static boolean isRetryableError(String code) {
        return "google_keys".equals(code) || "google_time".equals(code) || "google_nonce".equals(code);
    }
    private static <T> T post(JSONObject command, Reply<T> reply) throws IOException, JSONException {
        HttpsURLConnection request = (HttpsURLConnection) new URL(Catalog.STORE + "auth").openConnection();
        try {
            request.setInstanceFollowRedirects(false);
            request.setUseCaches(false);
            request.setConnectTimeout(8000);
            request.setReadTimeout(15000);
            request.setRequestMethod("POST");
            request.setDoOutput(true);
            request.setRequestProperty("Origin", Catalog.ORIGIN);
            request.setRequestProperty("Content-Type", "application/json");
            byte[] payload = command.toString().getBytes(StandardCharsets.UTF_8);
            request.setFixedLengthStreamingMode(payload.length);
            try (OutputStream stream = request.getOutputStream()) {
                stream.write(payload);
            }
            int status = request.getResponseCode();
            if (status != 200 && status < 400) throw new IOException("Sign-in unavailable");
            try (InputStream stream = status == 200 ? request.getInputStream() : request.getErrorStream()) {
                if (stream == null) throw new IOException("Missing reply");
                ByteArrayOutputStream result = new ByteArrayOutputStream();
                byte[] chunk = new byte[1024];
                int n;
                while ((n = stream.read(chunk)) != -1) {
                    if (result.size() + n > MAX_REPLY_BYTES) throw new IOException("Invalid reply");
                    result.write(chunk, 0, n);
                }
                JSONObject body = new JSONObject(result.toString("UTF-8"));
                // Map provider errors locally. Never echo exception strings, credentials or server bodies.
                if (status != 200) throw new Rejected(body.optString("code", ""));
                return reply.parse(body, request.getHeaderField("Set-Cookie"));
            }
        } finally {
            request.disconnect();
        }
    }
}
