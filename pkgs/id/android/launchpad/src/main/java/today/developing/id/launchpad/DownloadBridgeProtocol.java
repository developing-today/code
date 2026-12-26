package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.Collections;
import java.util.HashMap;
import java.util.Map;
import java.util.regex.Pattern;

/**
 * Strict JSON protocol parser for the {@code id.downloads/v1} {@code WebMessagePort} bridge.
 * Tested directly on the JVM via {@code org.json}.
 */
final class DownloadBridgeProtocol {
    enum Kind {
        START,
        CHUNK,
        FINISH,
        ABORT,
        SAVE_DATA_URL,
        SAVE_URL,
        ERROR,
        INVALID
    }

    static final class BridgeMessage {
        final Kind kind;
        final int id;
        final String name;
        final String mime;
        final String url;
        final String dataUrl;
        final String chunkBase64;
        final long totalBytes;
        final String error;

        BridgeMessage(Kind kind, int id, String name, String mime, String url,
                      String dataUrl, String chunkBase64, long totalBytes, String error) {
            this.kind = kind;
            this.id = id;
            this.name = name;
            this.mime = mime;
            this.url = url;
            this.dataUrl = dataUrl;
            this.chunkBase64 = chunkBase64;
            this.totalBytes = totalBytes;
            this.error = error;
        }

        static BridgeMessage invalid(int id, String error) {
            return new BridgeMessage(Kind.INVALID, id, null, null, null, null, null, -1L, error);
        }
    }

    private static final long MAX_DATA_URL_CHARS = ((long) DownloadPolicy.MAX_SINGLE_SHOT_BYTES * 4L / 3L) + 4096L;
    private static final int HEADER_PREFIX_CHARS = 128;
    private static final int MAX_ERROR_MESSAGE_CHARS = 200;
    private static final Pattern SAVE_DATA_URL_HEADER = Pattern.compile(
            "^\\s*\\{\\s*(?:\"id\"\\s*:\\s*[0-9]{1,10}\\s*,\\s*)?\"op\"\\s*:\\s*\"saveDataUrl\"\\s*(?:,|\\})");
    private static final Map<String, String> MIME_EXTENSIONS;

    static {
        Map<String, String> ext = new HashMap<>();
        ext.put("application/json", ".json");
        ext.put("application/pdf", ".pdf");
        ext.put("application/wasm", ".wasm");
        ext.put("application/zip", ".zip");
        ext.put("application/gzip", ".gz");
        ext.put("text/html", ".html");
        ext.put("text/plain", ".txt");
        ext.put("text/csv", ".csv");
        ext.put("text/markdown", ".md");
        ext.put("image/png", ".png");
        ext.put("image/jpeg", ".jpg");
        ext.put("image/webp", ".webp");
        ext.put("image/gif", ".gif");
        ext.put("audio/mpeg", ".mp3");
        ext.put("audio/ogg", ".ogg");
        ext.put("audio/wav", ".wav");
        ext.put("video/mp4", ".mp4");
        ext.put("video/webm", ".webm");
        MIME_EXTENSIONS = Collections.unmodifiableMap(ext);
    }

    private DownloadBridgeProtocol() {}

    static BridgeMessage parse(String raw) {
        if (raw == null || raw.isEmpty()) {
            return BridgeMessage.invalid(0, "Empty download message.");
        }
        // Single-shot saveDataUrl may exceed chunk size; only allow > MAX_BRIDGE_MESSAGE_CHARS when the
        // leading JSON header within the first 128 chars declares op="saveDataUrl" (and re-check after parse).
        if (raw.length() > DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS) {
            if (raw.length() > MAX_DATA_URL_CHARS + 2048L
                    || !isLeadingSaveDataUrlHeader(raw)
                    || !hasSingleSaveDataUrlOp(raw)) {
                return BridgeMessage.invalid(0, "Download message exceeds size limit.");
            }
        }
        final JSONObject obj;
        try {
            obj = new JSONObject(raw);
        } catch (JSONException malformed) {
            return BridgeMessage.invalid(0, "Malformed download message.");
        }
        int id = parsePositiveInt(obj.opt("id"));
        if (id <= 0) {
            return BridgeMessage.invalid(0, "Missing or invalid download request id.");
        }
        Object opObj = obj.opt("op");
        if (!(opObj instanceof String)) {
            return BridgeMessage.invalid(id, "Missing download operation.");
        }
        String op = (String) opObj;
        if (raw.length() > DownloadPolicy.MAX_BRIDGE_MESSAGE_CHARS && !"saveDataUrl".equals(op)) {
            return BridgeMessage.invalid(id, "Download message exceeds size limit.");
        }
        switch (op) {
            case "start": {
                String mime = DownloadPolicy.sanitizeMimeType(optStringOrNull(obj, "mime"));
                String name = ensureFilenameWithFallback(optStringOrNull(obj, "name"), mime, "download");
                long totalBytes = -1L;
                if (obj.has("totalBytes") && !obj.isNull("totalBytes")) {
                    Object totalObj = obj.opt("totalBytes");
                    if (!(totalObj instanceof Number)) {
                        return BridgeMessage.invalid(id, "Invalid totalBytes.");
                    }
                    double d = ((Number) totalObj).doubleValue();
                    if (!Double.isFinite(d) || d < 0 || d > DownloadPolicy.MAX_STREAM_BYTES) {
                        return BridgeMessage.invalid(id, "Download exceeds 64 MiB limit.");
                    }
                    totalBytes = (long) d;
                }
                return new BridgeMessage(Kind.START, id, name, mime, null, null, null, totalBytes, null);
            }
            case "chunk": {
                Object dataObj = obj.opt("data");
                if (!(dataObj instanceof String)) {
                    return BridgeMessage.invalid(id, "Missing chunk data.");
                }
                String data = (String) dataObj;
                if (data.isEmpty() || data.length() > DownloadPolicy.MAX_BRIDGE_CHUNK_BASE64_CHARS) {
                    return BridgeMessage.invalid(id, "Chunk size out of range.");
                }
                return new BridgeMessage(Kind.CHUNK, id, null, null, null, null, data, -1L, null);
            }
            case "finish":
                return new BridgeMessage(Kind.FINISH, id, null, null, null, null, null, -1L, null);
            case "abort":
                return new BridgeMessage(Kind.ABORT, id, null, null, null, null, null, -1L, null);
            case "saveDataUrl": {
                Object dataUrlObj = obj.opt("dataUrl");
                if (!(dataUrlObj instanceof String)) {
                    return BridgeMessage.invalid(id, "Missing data URL.");
                }
                String dataUrl = (String) dataUrlObj;
                if (dataUrl.isEmpty() || dataUrl.length() > MAX_DATA_URL_CHARS) {
                    return BridgeMessage.invalid(id, "Data URL exceeds 16 MiB limit.");
                }
                String name = DownloadPolicy.sanitizeFilename(optStringOrNull(obj, "name"), "download");
                return new BridgeMessage(Kind.SAVE_DATA_URL, id, name, null, null, dataUrl, null, -1L, null);
            }
            case "saveUrl": {
                Object urlObj = obj.opt("url");
                if (!(urlObj instanceof String)) {
                    return BridgeMessage.invalid(id, "Missing download URL.");
                }
                String url = (String) urlObj;
                if (!DownloadPolicy.isAllowedHttpDownload(url)) {
                    return BridgeMessage.invalid(id, "Only same-origin HTTPS downloads are allowed.");
                }
                String rawMime = optStringOrNull(obj, "mime");
                String mime = rawMime != null && !rawMime.trim().isEmpty()
                        ? DownloadPolicy.sanitizeMimeType(rawMime) : null;
                String name = optStringOrNull(obj, "name");
                String safeName = name == null ? null : DownloadPolicy.sanitizeFilename(name, "download");
                return new BridgeMessage(Kind.SAVE_URL, id, safeName, mime, url, null, null, -1L, null);
            }
            case "error": {
                String message = sanitizeErrorMessage(optStringOrNull(obj, "message"));
                return new BridgeMessage(Kind.ERROR, id, null, null, null, null, null, -1L, message);
            }
            default:
                return BridgeMessage.invalid(id, "Unsupported download operation.");
        }
    }

    private static boolean isLeadingSaveDataUrlHeader(String raw) {
        int end = Math.min(raw.length(), HEADER_PREFIX_CHARS);
        return SAVE_DATA_URL_HEADER.matcher(raw.substring(0, end)).find();
    }

    /**
     * Zero-allocation top-level JSON scanner that rejects duplicate, escaped, semicolon-separated,
     * or unquoted keys before allocating a {@link JSONObject} DOM for oversize {@code saveDataUrl} messages.
     */
    private static boolean hasSingleSaveDataUrlOp(String raw) {
        int len = raw.length();
        int i = 0;
        int depth = 0;
        int opCount = 0;
        boolean expectKey = false;
        while (i < len) {
            char c = raw.charAt(i++);
            if (c == ' ' || c == '\t' || c == '\r' || c == '\n') continue;
            if (c == '/' || c == '#' || c == '\'') return false;
            if (depth == 1 && expectKey && c != '"' && c != '}') {
                return false;
            }
            if (c == '"') {
                boolean isKey = depth == 1 && expectKey;
                int keyStart = i;
                boolean escaped = false;
                boolean closed = false;
                while (i < len) {
                    char s = raw.charAt(i++);
                    if (s == '\\') {
                        escaped = true;
                        if (i >= len) return false;
                        i++;
                    } else if (s == '"') {
                        closed = true;
                        break;
                    }
                }
                if (!closed) return false;
                if (isKey) {
                    if (escaped) return false;
                    int keyLen = (i - 1) - keyStart;
                    if (keyLen == 2
                            && raw.charAt(keyStart) == 'o'
                            && raw.charAt(keyStart + 1) == 'p') {
                        opCount++;
                        if (opCount > 1) return false;
                    }
                    expectKey = false;
                }
                continue;
            }
            if (c == '{') {
                depth++;
                if (depth == 1) expectKey = true;
            } else if (c == '}') {
                depth--;
                if (depth < 0) return false;
                if (depth == 0) {
                    while (i < len) {
                        char trail = raw.charAt(i++);
                        if (trail != ' ' && trail != '\t' && trail != '\r' && trail != '\n') return false;
                    }
                    return opCount == 1;
                }
            } else if (c == '[') {
                depth++;
            } else if (c == ']') {
                depth--;
                if (depth < 0) return false;
            } else if ((c == ',' || c == ';') && depth == 1) {
                if (c == ';') return false;
                expectKey = true;
            }
        }
        return false;
    }

    private static String sanitizeErrorMessage(String raw) {
        String cleaned = DownloadPolicy.sanitizeHeaderValue(raw);
        if (cleaned.isEmpty()) return "Download failed.";
        if (cleaned.codePointCount(0, cleaned.length()) <= MAX_ERROR_MESSAGE_CHARS) return cleaned;
        int end = cleaned.offsetByCodePoints(0, MAX_ERROR_MESSAGE_CHARS);
        return cleaned.substring(0, end).trim();
    }

    static String fallbackExtensionForMime(String mime) {
        String normalized = DownloadPolicy.sanitizeMimeType(mime);
        return MIME_EXTENSIONS.getOrDefault(normalized, "");
    }

    static String ensureFilenameWithFallback(String rawName, String mime, String defaultBase) {
        String sanitized = DownloadPolicy.sanitizeFilename(rawName, defaultBase);
        if (sanitized.indexOf('.') >= 0) return sanitized;
        String ext = fallbackExtensionForMime(mime);
        if (ext.isEmpty()) return sanitized;
        return DownloadPolicy.sanitizeFilename(sanitized + ext, defaultBase + ext);
    }

    private static String optStringOrNull(JSONObject obj, String key) {
        Object val = obj.opt(key);
        return val instanceof String ? (String) val : null;
    }

    private static int parsePositiveInt(Object value) {
        if (value instanceof Integer) {
            int i = (Integer) value;
            return i > 0 ? i : 0;
        }
        if (value instanceof Long) {
            long l = (Long) value;
            return l > 0 && l <= Integer.MAX_VALUE ? (int) l : 0;
        }
        return 0;
    }
}
