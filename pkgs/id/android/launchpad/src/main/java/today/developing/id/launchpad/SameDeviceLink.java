package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.text.Normalizer;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;
import java.util.regex.Pattern;

import javax.net.ssl.HttpsURLConnection;

/**
 * Same-device {@code "Approve this link?"} protocol helper and strict JSON validator.
 * Uses only the WebView session cookie against {@code POST /try/store/auth} with no redirects.
 */
final class SameDeviceLink {
    static final String AUTH_PATH = "/try/store/auth";
    static final String AUTH_URL = Catalog.ORIGIN + AUTH_PATH;
    static final long ENABLE_DELAY_MS = 500L;
    static final int MAX_RESPONSE_BYTES = 16 * 1024;
    static final int MAX_DISPLAY_CHARS = 80;
    static final int MAX_NOTE_CHARS = 240;
    static final int CONNECT_TIMEOUT_MS = 5000;
    static final int READ_TIMEOUT_MS = 5000;

    private static final Pattern HEX_64 = Pattern.compile("[0-9a-f]{64}");
    private static final Pattern USER_ID = Pattern.compile("u-[0-9a-f]{64}");
    private static final Pattern UNSAFE_TEXT = Pattern.compile(
            "[\\p{Cc}\\p{Cs}\\p{Zl}\\p{Zp}\\u061C\\u200E\\u200F\\u202A-\\u202E\\u2066-\\u2069\\uFFFD]");
    private static final Pattern WHITESPACE = Pattern.compile("\\s+");
    private static final Set<String> VALID_RELATIONS = Collections.unmodifiableSet(new HashSet<>(Arrays.asList(
            "same_person", "device", "alt", "backup", "supersedes", "superseded_by", "bot", "org", "related")));

    private SameDeviceLink() {}

    static final class Preview {
        final String sourceId;
        final String targetId;
        final String sourceAlias;
        final String targetAlias;
        final String sourceLabel;
        final String matchBadge;
        final String approvalNonce;
        final long expiresAt;

        Preview(String sourceId, String targetId, String sourceAlias, String targetAlias,
                String sourceLabel, String matchBadge, String approvalNonce, long expiresAt) {
            this.sourceId = sourceId;
            this.targetId = targetId;
            this.sourceAlias = sourceAlias;
            this.targetAlias = targetAlias;
            this.sourceLabel = sourceLabel;
            this.matchBadge = matchBadge;
            this.approvalNonce = approvalNonce;
            this.expiresAt = expiresAt;
        }

        String sourceTail() {
            return sourceId.substring(sourceId.length() - 8);
        }

        String targetTail() {
            return targetId.substring(targetId.length() - 8);
        }

        String formatMessage() {
            StringBuilder sb = new StringBuilder();
            sb.append("Link ").append(sourceAlias).append(" (#").append(sourceTail()).append(")\n")
                    .append("with ").append(targetAlias).append(" (#").append(targetTail()).append(")\n\n");
            if (!sourceLabel.isEmpty()) {
                sb.append("From: ").append(sourceLabel).append('\n');
            }
            if (!matchBadge.isEmpty()) {
                sb.append("Match badge: ").append(matchBadge).append('\n');
            }
            sb.append("\nApprove only if you just clicked Link on this device.");
            return sb.toString();
        }
    }

    static final class HttpResult {
        final int status;
        final String body;
        final String error;

        HttpResult(int status, String body, String error) {
            this.status = status;
            this.body = body;
            this.error = error;
        }
    }

    static boolean isValidTicket(String ticket) {
        return ticket != null && HEX_64.matcher(ticket).matches();
    }

    static boolean isValidUserId(String id) {
        return id != null && USER_ID.matcher(id).matches();
    }

    static boolean isValidRelation(String relation) {
        return relation != null && VALID_RELATIONS.contains(relation);
    }

    static boolean isValidNonce(String nonce) {
        if (nonce == null) return false;
        int len = nonce.length();
        return len >= 1 && len <= 256 && !UNSAFE_TEXT.matcher(nonce).find();
    }

    static boolean isCrossMachineOrFallbackStatus(int status) {
        return status == 400 || status == 404 || status == 409 || status == 410 || status == 422;
    }

    static String sanitizeDisplay(String raw, int maxLen, String fallback) {
        if (raw == null) return fallback;
        String value = Normalizer.normalize(raw, Normalizer.Form.NFC);
        value = UNSAFE_TEXT.matcher(value).replaceAll("");
        value = WHITESPACE.matcher(value).replaceAll(" ").trim();
        if (value.isEmpty()) return fallback;
        return value.length() > maxLen ? value.substring(0, maxLen).trim() : value;
    }

    static String buildPreviewRequest(String ticket) {
        if (!isValidTicket(ticket)) throw new IllegalArgumentException("Invalid link ticket");
        try {
            return new JSONObject()
                    .put("op", "link-pending-preview")
                    .put("ticket", ticket)
                    .toString();
        } catch (JSONException unexpected) {
            throw new IllegalStateException(unexpected);
        }
    }

    static String buildApproveRequest(String ticket, String owner, String approvalNonce,
                                      String relation, String note) {
        if (!isValidTicket(ticket)) throw new IllegalArgumentException("Invalid link ticket");
        if (!isValidUserId(owner)) throw new IllegalArgumentException("Invalid owner ID");
        if (!isValidNonce(approvalNonce)) throw new IllegalArgumentException("Invalid approval nonce");
        try {
            JSONObject obj = new JSONObject()
                    .put("op", "link-approve-same-machine")
                    .put("ticket", ticket)
                    .put("confirm", true)
                    .put("owner", owner)
                    .put("approvalNonce", approvalNonce);
            if (isValidRelation(relation)) {
                obj.put("relation", relation);
            }
            if (note != null) {
                String cleanedNote = sanitizeDisplay(note, MAX_NOTE_CHARS, "");
                if (!cleanedNote.isEmpty()) obj.put("note", cleanedNote);
            }
            return obj.toString();
        } catch (JSONException unexpected) {
            throw new IllegalStateException(unexpected);
        }
    }

    static Preview parsePreviewResponse(String raw, long nowMs) {
        if (raw == null || raw.isEmpty() || raw.length() > MAX_RESPONSE_BYTES) return null;
        try {
            JSONObject obj = new JSONObject(raw);
            if (!Boolean.TRUE.equals(obj.opt("ok"))) return null;
            Object srcObj = obj.opt("sourceId");
            Object tgtObj = obj.opt("targetId");
            Object nonceObj = obj.opt("approvalNonce");
            Object expObj = obj.opt("expiresAt");
            if (!(srcObj instanceof String) || !(tgtObj instanceof String)
                    || !(nonceObj instanceof String) || !(expObj instanceof Number)) {
                return null;
            }
            String sourceId = (String) srcObj;
            String targetId = (String) tgtObj;
            String nonce = (String) nonceObj;
            long expiresAt = ((Number) expObj).longValue();
            if (!isValidUserId(sourceId) || !isValidUserId(targetId) || sourceId.equals(targetId)) {
                return null;
            }
            if (!isValidNonce(nonce) || expiresAt <= nowMs) return null;
            String sourceAlias = sanitizeDisplay(optString(obj, "sourceAlias"), MAX_DISPLAY_CHARS, "Account");
            String targetAlias = sanitizeDisplay(optString(obj, "targetAlias"), MAX_DISPLAY_CHARS, "Account");
            String sourceLabel = sanitizeDisplay(optString(obj, "sourceLabel"), MAX_DISPLAY_CHARS, "");
            String matchBadge = sanitizeDisplay(optString(obj, "matchBadge"), 32, "");
            return new Preview(sourceId, targetId, sourceAlias, targetAlias, sourceLabel, matchBadge, nonce, expiresAt);
        } catch (JSONException malformed) {
            return null;
        }
    }

    static boolean isApproveSuccess(String raw) {
        if (raw == null || raw.isEmpty() || raw.length() > MAX_RESPONSE_BYTES) return false;
        try {
            JSONObject obj = new JSONObject(raw);
            return Boolean.TRUE.equals(obj.opt("ok"));
        } catch (JSONException malformed) {
            return false;
        }
    }

    static HttpResult postAuth(String jsonPayload, String cookieHeader) {
        if (cookieHeader == null || cookieHeader.isEmpty()) {
            return new HttpResult(401, "", "Sign in first to approve this link.");
        }
        byte[] bodyBytes = jsonPayload.getBytes(StandardCharsets.UTF_8);
        HttpsURLConnection conn = null;
        try {
            conn = (HttpsURLConnection) new URL(AUTH_URL).openConnection();
            conn.setInstanceFollowRedirects(false);
            conn.setUseCaches(false);
            conn.setConnectTimeout(CONNECT_TIMEOUT_MS);
            conn.setReadTimeout(READ_TIMEOUT_MS);
            conn.setRequestMethod("POST");
            conn.setDoOutput(true);
            conn.setRequestProperty("Origin", Catalog.ORIGIN);
            conn.setRequestProperty("Sec-Fetch-Site", "same-origin");
            conn.setRequestProperty("Content-Type", "application/json");
            conn.setRequestProperty("Accept", "application/json");
            conn.setRequestProperty("Cookie", cookieHeader);
            try (OutputStream out = conn.getOutputStream()) {
                out.write(bodyBytes);
            }
            int code = conn.getResponseCode();
            InputStream stream = code >= 200 && code < 400 ? conn.getInputStream() : conn.getErrorStream();
            String response = stream == null ? "" : readBounded(stream, MAX_RESPONSE_BYTES);
            return new HttpResult(code, response, null);
        } catch (IOException | RuntimeException error) {
            return new HttpResult(0, "", "Could not reach Launchpad.");
        } finally {
            if (conn != null) conn.disconnect();
        }
    }

    private static String readBounded(InputStream input, int maxBytes) throws IOException {
        try (InputStream in = input; ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            byte[] buf = new byte[1024];
            int n;
            while ((n = in.read(buf)) != -1) {
                if (out.size() + n > maxBytes) throw new IOException("Response too large");
                out.write(buf, 0, n);
            }
            return out.toString("UTF-8");
        }
    }

    private static String optString(JSONObject obj, String key) {
        Object val = obj.opt(key);
        return val instanceof String ? (String) val : null;
    }
}
