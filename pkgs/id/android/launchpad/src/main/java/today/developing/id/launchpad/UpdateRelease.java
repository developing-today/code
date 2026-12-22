package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;
import org.json.JSONTokener;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InterruptedIOException;
import java.io.OutputStream;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Objects;
import java.util.function.IntConsumer;

import javax.net.ssl.HttpsURLConnection;

/** The channel announces a version. It cannot choose an arbitrary download URL or signing key. */
final class UpdateRelease {
    static final String PACKAGE = "today.developing.id.launchpad";
    static final String CERTIFICATE = "9f01e729f56ffc9cbc5bdf5c9eb616c66a99d2ca7d1db7e87d8df9226e87dba5";
    private static final String ORIGIN = "https://github.com/developing-today/code/releases/download/";
    private static final int MAX_METADATA = 4096, MAX_APK = 128 * 1024 * 1024;
    static final long DAILY_INTERVAL_MS = 24L * 60 * 60_000L;
    static final long RETRY_INTERVAL_MS = 60L * 60_000L;

    final int code, size;
    final String version, hash, commit;
    private final String metadata;

    private UpdateRelease(String metadata) throws JSONException {
        JSONTokener tokens = new JSONTokener(metadata);
        JSONObject json = new JSONObject(tokens);
        if (tokens.nextClean() != 0 || integer(json, "schema", 1) != 1 || !PACKAGE.equals(json.get("package")))
            throw new JSONException("Wrong update channel");
        code = integer(json, "versionCode", 2_100_000_000);
        size = integer(json, "size", MAX_APK);
        String n = "(0|[1-9][0-9]{0,8})";
        version = field(json, "versionName", n + "\\." + n + "\\." + n);
        hash = field(json, "sha256", "[0-9a-f]{64}");
        commit = field(json, "commit", "[0-9a-f]{40}");
        this.metadata = metadata;
    }

    private static int integer(JSONObject json, String key, int max) throws JSONException {
        Object value = json.get(key);
        if (!(value instanceof Integer || value instanceof Long)) throw new JSONException(key);
        long n = ((Number) value).longValue();
        if (n <= 0 || n > max) throw new JSONException(key);
        return (int) n;
    }

    private static String field(JSONObject json, String key, String pattern) throws JSONException {
        Object value = json.get(key);
        if (!(value instanceof String) || !((String) value).matches(pattern)) throw new JSONException(key);
        return (String) value;
    }

    static UpdateRelease parse(String text) throws JSONException {
        if (text == null || text.length() > MAX_METADATA) throw new JSONException("Invalid channel size");
        return new UpdateRelease(text);
    }

    String metadata() { return metadata; }

    static String channelUrl() {
        return ORIGIN + "id-launchpad-android/latest.json";
    }

    String tag() {
        return "id-launchpad-v" + version;
    }

    String fileName() {
        return "ID-Launchpad-" + version + ".apk";
    }

    String url() {
        return ORIGIN + tag() + "/" + fileName();
    }

    boolean isNewerThan(long installedCode) {
        return installedCode > 0 && code > installedCode;
    }

    boolean accepts(long installedCode, String installedSigner, String packageName, long apkCode,
                    String apkVersion, boolean debuggable, String apkSigner) {
        return isNewerThan(installedCode) && code == apkCode
                && PACKAGE.equals(packageName) && version.equals(apkVersion) && !debuggable
                && CERTIFICATE.equals(installedSigner) && CERTIFICATE.equals(apkSigner);
    }

    static long nextCheckDelayMs(boolean enabled, long now, long lastAttempt, long lastSuccess) {
        if (!enabled) return -1L;
        long age = now - lastAttempt;
        long interval = lastAttempt == lastSuccess ? DAILY_INTERVAL_MS : RETRY_INTERVAL_MS;
        if (lastAttempt <= 0 || age < 0 || age >= interval) return 0L;
        return interval - age;
    }

    static boolean due(boolean enabled, long now, long lastAttempt, long lastSuccess) {
        return nextCheckDelayMs(enabled, now, lastAttempt, lastSuccess) == 0L;
    }

    static boolean trusted(URL url) {
        if (url == null || !"https".equals(url.getProtocol())
                || url.getHost() == null || url.getHost().isEmpty()
                || !url.getHost().equals(url.getAuthority())
                || url.getRef() != null || url.toString().contains("\\")) return false;
        String path = url.getPath();
        if (path == null || path.isEmpty() || path.contains("//") || path.contains("/.") || path.contains("..")) return false;
        String lowerPath = path.toLowerCase(java.util.Locale.ROOT);
        if (lowerPath.contains("%00") || lowerPath.contains("%2e") || lowerPath.contains("%2f") || lowerPath.contains("%5c")) {
            return false;
        }
        return url.toString().startsWith(ORIGIN)
                || url.getHost().equals("release-assets.githubusercontent.com")
                || url.getHost().equals("objects.githubusercontent.com");
    }

    private interface Reader { void read(InputStream source) throws IOException; }

    // These are public, credential-free downloads. Never inherit WebView cookies or follow
    // an unchecked Location header, even on a temporary CDN redirect.
    private static void fetch(String address, int limit, Reader reader) throws IOException {
        URL url = new URL(address);
        for (int hop = 0; hop <= 3 && trusted(url); hop++) {
            HttpsURLConnection c = (HttpsURLConnection) url.openConnection();
            try {
                c.setInstanceFollowRedirects(false);
                c.setUseCaches(false);
                c.setConnectTimeout(8000);
                c.setReadTimeout(20000);
                c.setRequestProperty("Accept-Encoding", "identity");
                c.setRequestProperty("Cache-Control", "no-cache");
                int status = c.getResponseCode();
                if (status == 301 || status == 302 || status == 303 || status == 307 || status == 308) {
                    String location = c.getHeaderField("Location");
                    if (location == null) throw new IOException("Missing redirect");
                    url = new URL(url, location);
                    continue;
                }
                if (status != 200 || c.getContentLengthLong() > limit) throw new IOException("Release unavailable");
                try (InputStream in = c.getInputStream()) { reader.read(in); }
                return;
            } finally {
                c.disconnect();
            }
        }
        throw new IOException("Unexpected release redirect");
    }

    static UpdateRelease latest() throws IOException, JSONException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        fetch(channelUrl(), MAX_METADATA, in -> {
            byte[] buffer = new byte[1024];
            for (int n; (n = in.read(buffer)) >= 0;) {
                if (bytes.size() + n > MAX_METADATA) throw new IOException("Channel too large");
                bytes.write(buffer, 0, n);
            }
        });
        return parse(new String(bytes.toByteArray(), StandardCharsets.UTF_8));
    }

    void download(OutputStream out, IntConsumer progress) throws IOException {
        fetch(url(), size, in -> verify(in, out, progress));
    }

    // One bounded pass for both the initial download and rechecking a cached APK before installation.
    void verify(InputStream in, OutputStream out, IntConsumer progress) throws IOException {
        if (in == null) throw new IOException("Missing release stream");
        MessageDigest digest = sha256();
        byte[] buffer = new byte[65536];
        int count = 0, previous = -1;
        for (int n; (n = in.read(buffer)) >= 0;) {
            if (Thread.currentThread().isInterrupted()) throw new InterruptedIOException();
            count += n;
            if (count > size) throw new IOException("APK too large");
            digest.update(buffer, 0, n);
            if (out != null) out.write(buffer, 0, n);
            int percent = (int) (count * 100L / size);
            if (progress != null && percent != previous) progress.accept(percent);
            previous = percent;
        }
        if (count != size || !hash.equals(hex(digest.digest()))) throw new IOException("APK checksum mismatch");
    }

    static MessageDigest sha256() {
        try { return MessageDigest.getInstance("SHA-256"); }
        catch (NoSuchAlgorithmException impossible) { throw new AssertionError(impossible); }
    }

    static String hex(byte[] digest) {
        if (digest == null) return "";
        StringBuilder value = new StringBuilder(digest.length * 2);
        for (byte b : digest) value.append(Character.forDigit((b & 255) >>> 4, 16))
                .append(Character.forDigit(b & 15, 16));
        return value.toString();
    }

    @Override public boolean equals(Object other) {
        if (this == other) return true;
        if (!(other instanceof UpdateRelease)) return false;
        UpdateRelease that = (UpdateRelease) other;
        return code == that.code && size == that.size
                && version.equals(that.version) && hash.equals(that.hash) && commit.equals(that.commit);
    }

    @Override public int hashCode() {
        return Objects.hash(code, size, version, hash, commit);
    }

    @Override public String toString() {
        return "UpdateRelease{version=" + version + ", code=" + code + ", size=" + size + "}";
    }
}
