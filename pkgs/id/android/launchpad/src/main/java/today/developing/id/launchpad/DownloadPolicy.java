package today.developing.id.launchpad;

import java.io.ByteArrayOutputStream;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.text.Normalizer;
import java.util.Base64;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Pure-JDK validation, sanitization, and bounded parsing rules for in-app downloads.
 * Zero Android or org.json dependencies so every invariant runs in fast JVM unit tests.
 */
final class DownloadPolicy {
    static final String BRIDGE_PROTOCOL = "id.downloads/v1";
    static final int MAX_STREAM_BYTES = 64 * 1024 * 1024;
    static final int MAX_SINGLE_SHOT_BYTES = 16 * 1024 * 1024;
    static final int MAX_FILENAME_LENGTH = 120;
    static final int MAX_FILENAME_BYTES = 255;
    static final int MAX_HEADER_LENGTH = 1024;
    static final int MAX_REDIRECTS = 3;
    static final int MAX_BRIDGE_CHUNK_BASE64_CHARS = 512 * 1024;
    static final int MAX_BRIDGE_MESSAGE_CHARS = 600 * 1024;

    private static final Pattern STRIP_CHARS = Pattern.compile(
            "[\\p{Cc}\\p{Cs}\\p{Zl}\\p{Zp}\\u00AD\\u034F\\u061C\\u180E\\u200B-\\u200F\\u202A-\\u202E\\u2060-\\u2064\\u2066-\\u2069\\u3164\\uFEFF\\uFFA0\\uFFFD]");
    private static final Pattern UNSAFE_FILENAME_CHARS = Pattern.compile("[:*?\"<>|]");
    private static final Pattern WHITESPACE = Pattern.compile("\\s+");
    private static final Pattern SAFE_EXTENSION = Pattern.compile("(\\.[A-Za-z0-9]{1,12})$");
    private static final Pattern WINDOWS_RESERVED = Pattern.compile(
            "^(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$", Pattern.CASE_INSENSITIVE);
    private static final Pattern SAFE_MIME = Pattern.compile("[a-z0-9!#$&^_.+-]+/[a-z0-9!#$&^_.+-]+");
    private static final Pattern HEADER_BAD = Pattern.compile("[\\p{Cc}\\r\\n\\u2028\\u2029]");
    private static final Pattern URL_CONTROL_OR_BACKSLASH = Pattern.compile("[\\p{Cc}\\p{Cs}\\p{Zl}\\p{Zp}\\\\\\uFFFD]");

    private DownloadPolicy() {}

    static final class ParsedDataUrl {
        final String mime;
        final byte[] bytes;

        ParsedDataUrl(String mime, byte[] bytes) {
            this.mime = mime;
            this.bytes = bytes;
        }
    }

    static String sanitizeFilename(String raw, String fallback) {
        String safeFallback = cleanFilenameCore(fallback);
        if (safeFallback.isEmpty()) safeFallback = "download";
        String cleaned = cleanFilenameCore(raw);
        if (cleaned.isEmpty()) return capFilename(safeFallback);
        return capFilename(cleaned);
    }

    private static String cleanFilenameCore(String raw) {
        if (raw == null) return "";
        String value = Normalizer.normalize(raw, Normalizer.Form.NFC);
        value = STRIP_CHARS.matcher(value).replaceAll("");
        value = value.replace('\\', '/');
        while (value.endsWith("/")) {
            value = value.substring(0, value.length() - 1);
        }
        int lastSlash = value.lastIndexOf('/');
        if (lastSlash >= 0) {
            value = value.substring(lastSlash + 1);
        }
        value = value.replace("/", "");
        value = UNSAFE_FILENAME_CHARS.matcher(value).replaceAll("");
        while (value.contains("..")) {
            value = value.replace("..", ".");
        }
        value = WHITESPACE.matcher(value).replaceAll(" ");
        value = stripLeadingTrailingDotsAndSpaces(value);
        if (value.isEmpty() || ".".equals(value)) return "";
        return prefixWindowsReserved(value);
    }

    private static String prefixWindowsReserved(String value) {
        int dot = value.indexOf('.');
        String stem = (dot >= 0 ? value.substring(0, dot) : value).trim();
        return WINDOWS_RESERVED.matcher(stem).matches() ? "_" + value : value;
    }

    private static String stripLeadingTrailingDotsAndSpaces(String input) {
        int start = 0;
        int end = input.length();
        while (start < end && (input.charAt(start) == '.' || input.charAt(start) == ' ')) start++;
        while (end > start && (input.charAt(end - 1) == '.' || input.charAt(end - 1) == ' ')) end--;
        return input.substring(start, end);
    }

    private static String capFilename(String name) {
        if (name.codePointCount(0, name.length()) <= MAX_FILENAME_LENGTH
                && utf8ByteLength(name) <= MAX_FILENAME_BYTES) {
            return name;
        }
        Matcher extMatcher = SAFE_EXTENSION.matcher(name);
        if (extMatcher.find()) {
            String ext = extMatcher.group(1);
            int extCp = ext.codePointCount(0, ext.length());
            int extBytes = utf8ByteLength(ext);
            int maxBaseCp = MAX_FILENAME_LENGTH - extCp;
            int maxBaseBytes = MAX_FILENAME_BYTES - extBytes;
            if (maxBaseCp >= 1 && maxBaseBytes >= 1) {
                String rawBase = name.substring(0, extMatcher.start());
                String base = truncateCodePointsAndBytes(rawBase, maxBaseCp, maxBaseBytes);
                base = stripLeadingTrailingDotsAndSpaces(base);
                if (!base.isEmpty()) return base + ext;
            }
        }
        String truncated = stripLeadingTrailingDotsAndSpaces(
                truncateCodePointsAndBytes(name, MAX_FILENAME_LENGTH, MAX_FILENAME_BYTES));
        return truncated.isEmpty() ? "download" : truncated;
    }

    private static int utf8ByteLength(String value) {
        return value.getBytes(StandardCharsets.UTF_8).length;
    }

    private static int codePointUtf8Bytes(int cp) {
        if (cp <= 0x7F) return 1;
        if (cp <= 0x7FF) return 2;
        if (cp <= 0xFFFF) return 3;
        return 4;
    }

    private static String truncateCodePointsAndBytes(String value, int maxCodePoints, int maxBytes) {
        int len = value.length();
        int index = 0;
        int cps = 0;
        int bytes = 0;
        while (index < len && cps < maxCodePoints) {
            int cp = value.codePointAt(index);
            int cpBytes = codePointUtf8Bytes(cp);
            if (bytes + cpBytes > maxBytes) break;
            bytes += cpBytes;
            cps++;
            index += Character.charCount(cp);
        }
        return value.substring(0, index);
    }

    static String sanitizeHeaderValue(String raw) {
        if (raw == null) return "";
        String cleaned = HEADER_BAD.matcher(raw).replaceAll("").trim();
        return cleaned.length() > MAX_HEADER_LENGTH ? cleaned.substring(0, MAX_HEADER_LENGTH) : cleaned;
    }

    static String sanitizeMimeType(String raw) {
        if (raw == null) return "application/octet-stream";
        String candidate = raw.trim().toLowerCase(Locale.ROOT);
        int semi = candidate.indexOf(';');
        if (semi >= 0) candidate = candidate.substring(0, semi).trim();
        return SAFE_MIME.matcher(candidate).matches() ? candidate : "application/octet-stream";
    }

    static boolean isAllowedHttpDownload(String url) {
        if (url == null || url.isEmpty() || URL_CONTROL_OR_BACKSLASH.matcher(url).find()) return false;
        if (HostedLinks.handoff(url) || HostedLinks.hasApproveLinkParam(url)
                || HostedLinks.hasStoreAuthParam(url)) return false;
        return HostedLinks.isSameOrigin(url);
    }

    static String resolveSameOriginRedirect(String currentUrl, String location) {
        if (!isAllowedHttpDownload(currentUrl) || location == null) return null;
        String trimmed = location.trim();
        if (trimmed.isEmpty() || URL_CONTROL_OR_BACKSLASH.matcher(trimmed).find()) return null;
        try {
            URI base = URI.create(currentUrl);
            URI resolved = base.resolve(trimmed);
            String candidate = resolved.toASCIIString();
            return isAllowedHttpDownload(candidate) ? candidate : null;
        } catch (IllegalArgumentException invalid) {
            return null;
        }
    }

    static boolean isDownloadPath(String url) {
        if (!isAllowedHttpDownload(url)) return false;
        try {
            String rawPath = URI.create(url).getRawPath();
            return rawPath != null && rawPath.toLowerCase(Locale.ROOT).endsWith(".download");
        } catch (IllegalArgumentException invalid) {
            return false;
        }
    }

    static boolean isWithinByteLimit(long declaredLength, long actualBytes, long maxBytes) {
        if (maxBytes < 0 || actualBytes < 0 || actualBytes > maxBytes) return false;
        return declaredLength < 0 || declaredLength <= maxBytes;
    }

    static ParsedDataUrl parseDataUrl(String dataUrl, int maxBytes) {
        if (dataUrl == null || maxBytes <= 0 || maxBytes > MAX_SINGLE_SHOT_BYTES) return null;
        if (!dataUrl.regionMatches(true, 0, "data:", 0, 5)) return null;
        int comma = dataUrl.indexOf(',', 5);
        if (comma < 0) return null;
        String header = dataUrl.substring(5, comma);
        if (URL_CONTROL_OR_BACKSLASH.matcher(header).find()) return null;

        String[] tokens = header.split(";", -1);
        boolean isBase64 = false;
        int endMeta = tokens.length;
        if (endMeta > 0 && "base64".equalsIgnoreCase(tokens[endMeta - 1].trim())) {
            isBase64 = true;
            endMeta--;
        }
        String mime = "text/plain";
        if (endMeta > 0) {
            String first = tokens[0].trim();
            if (!first.isEmpty()) mime = sanitizeMimeType(first);
        }

        String payload = dataUrl.substring(comma + 1);
        if (isBase64) {
            byte[] decoded = decodeBoundedBase64(payload, maxBytes);
            return decoded == null ? null : new ParsedDataUrl(mime, decoded);
        }
        byte[] decoded = decodeBoundedPercentEncoded(payload, maxBytes);
        return decoded == null ? null : new ParsedDataUrl(mime, decoded);
    }

    private static byte[] decodeBoundedBase64(String payload, int maxBytes) {
        StringBuilder compact = new StringBuilder(Math.min(payload.length(), 4096));
        int maxEncoded = (int) (((long) maxBytes + 2L) / 3L * 4L) + 4;
        for (int i = 0; i < payload.length(); i++) {
            char c = payload.charAt(i);
            if (c == ' ' || c == '\t' || c == '\r' || c == '\n') continue;
            if (compact.length() >= maxEncoded) return null;
            compact.append(c);
        }
        if (compact.length() == 0) return new byte[0];
        if (compact.length() % 4 != 0) return null;
        try {
            byte[] bytes = Base64.getDecoder().decode(compact.toString());
            return bytes.length <= maxBytes ? bytes : null;
        } catch (IllegalArgumentException invalid) {
            return null;
        }
    }

    private static byte[] decodeBoundedPercentEncoded(String payload, int maxBytes) {
        ByteArrayOutputStream out = new ByteArrayOutputStream(Math.min(payload.length(), 4096));
        int len = payload.length();
        for (int i = 0; i < len; ) {
            char c = payload.charAt(i);
            if (c == '%') {
                if (i + 2 >= len) return null;
                int hi = Character.digit(payload.charAt(i + 1), 16);
                int lo = Character.digit(payload.charAt(i + 2), 16);
                if (hi < 0 || lo < 0) return null;
                if (out.size() + 1 > maxBytes) return null;
                out.write((hi << 4) | lo);
                i += 3;
            } else {
                int cp = payload.codePointAt(i);
                byte[] utf8 = new String(Character.toChars(cp)).getBytes(StandardCharsets.UTF_8);
                if (out.size() + utf8.length > maxBytes) return null;
                out.write(utf8, 0, utf8.length);
                i += Character.charCount(cp);
            }
        }
        return out.toByteArray();
    }
}
