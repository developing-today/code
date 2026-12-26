package today.developing.id.launchpad;

import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;

/** Pure Java 8 remote catalog digest parsing and differential refresh orchestration. */
final class OfflineBundleRefresh {
    static final String CATALOG_URL = CatalogRouting.ORIGIN + "/" + OfflineAssets.PATH + "catalog.json";
    static final int MAX_CATALOG_BYTES = 4 * 1024 * 1024;
    static final int MAX_JSON_DEPTH = 64;

    private OfflineBundleRefresh() {}

    /**
     * Parse a JSON array of catalog objects and return an unmodifiable sorted map of
     * {@code id -> sha256}. Uses {@code wasmSha256} and falls back to {@code sha256} only
     * when {@code wasmSha256} is absent on that object. Fails closed to an empty map on
     * null, empty, oversized, or malformed JSON without throwing unchecked exceptions.
     */
    static Map<String, String> parseCatalogDigests(String json) {
        if (json == null || json.isEmpty() || json.length() > MAX_CATALOG_BYTES) {
            return Collections.emptyMap();
        }
        try {
            return new CatalogJsonParser(json).parse();
        } catch (ParseFailure malformed) {
            return Collections.emptyMap();
        }
    }

    /**
     * Return an unmodifiable sorted map containing only entries whose ID is valid and present
     * in {@code remoteDigests}, {@code installedIds}, and {@code allowedIds}, with a valid
     * lowercase SHA-256 digest. Never schedules uninstalled or non-allowlisted apps.
     */
    static Map<String, String> filterInstalledDigests(
            Map<String, String> remoteDigests,
            Set<String> installedIds,
            Set<String> allowedIds) {
        if (remoteDigests == null || remoteDigests.isEmpty()
                || installedIds == null || installedIds.isEmpty()
                || allowedIds == null || allowedIds.isEmpty()) {
            return Collections.emptyMap();
        }
        TreeMap<String, String> filtered = new TreeMap<String, String>();
        for (Map.Entry<String, String> entry : remoteDigests.entrySet()) {
            String id = entry.getKey();
            String digest = entry.getValue();
            if (OfflineBundleStore.validId(id)
                    && OfflineBundleDiff.isValidDigest(digest)
                    && installedIds.contains(id)
                    && allowedIds.contains(id)) {
                filtered.put(id, digest);
            }
        }
        if (filtered.isEmpty()) {
            return Collections.emptyMap();
        }
        return Collections.unmodifiableMap(filtered);
    }

    /**
     * Differentially refresh only installed, allowlisted offline modules whose IDs appear in
     * {@code remoteDigests}. Returns an empty list safely when any argument is null or no
     * installed allowlisted module matches.
     */
    static List<OfflineBundleDiff.RefreshOutcome> refreshInstalled(
            OfflineBundleStore store,
            Map<String, String> remoteDigests,
            Set<String> allowedIds,
            OfflineBundleStore.ModuleFetcher fetcher) {
        if (store == null || remoteDigests == null || allowedIds == null || fetcher == null) {
            return Collections.emptyList();
        }
        Set<String> installedIds = store.installedIds();
        if (installedIds.isEmpty()) {
            return Collections.emptyList();
        }
        Map<String, String> filtered = filterInstalledDigests(remoteDigests, installedIds, allowedIds);
        if (filtered.isEmpty()) {
            return Collections.emptyList();
        }
        return store.refresh(filtered, fetcher);
    }

    /**
     * Computes the differential {@link OfflineBundleDiff.RefreshPlan} for installed, allowlisted
     * offline modules without performing any network fetches. Fails closed to an empty plan on
     * null or empty inputs.
     */
    static OfflineBundleDiff.RefreshPlan planInstalledRefresh(
            OfflineBundleStore store,
            Map<String, String> remoteDigests,
            Set<String> allowedIds) {
        if (store == null || remoteDigests == null || allowedIds == null) {
            return OfflineBundleDiff.plan(
                    Collections.<String, String>emptyMap(),
                    Collections.<String, String>emptyMap());
        }
        Set<String> installedIds = store.installedIds();
        if (installedIds.isEmpty()) {
            return OfflineBundleDiff.plan(
                    Collections.<String, String>emptyMap(),
                    Collections.<String, String>emptyMap());
        }
        Map<String, String> filtered = filterInstalledDigests(remoteDigests, installedIds, allowedIds);
        if (filtered.isEmpty()) {
            return OfflineBundleDiff.plan(
                    Collections.<String, String>emptyMap(),
                    Collections.<String, String>emptyMap());
        }
        return store.planRefresh(filtered);
    }

    /** Returns true if any outcome failed to refresh ({@code STALE} or {@code MISSING}). */
    static boolean hasFailures(List<OfflineBundleDiff.RefreshOutcome> outcomes) {
        if (outcomes == null || outcomes.isEmpty()) return false;
        for (OfflineBundleDiff.RefreshOutcome outcome : outcomes) {
            if (outcome != null
                    && (outcome.state == OfflineBundleDiff.ModuleState.STALE
                            || outcome.state == OfflineBundleDiff.ModuleState.MISSING)) {
                return true;
            }
        }
        return false;
    }

    /** Counts non-null refresh outcomes matching {@code state}. */
    static int countByState(
            List<OfflineBundleDiff.RefreshOutcome> outcomes,
            OfflineBundleDiff.ModuleState state) {
        if (outcomes == null || outcomes.isEmpty() || state == null) return 0;
        int count = 0;
        for (OfflineBundleDiff.RefreshOutcome outcome : outcomes) {
            if (outcome != null && outcome.state == state) {
                count++;
            }
        }
        return count;
    }

    /** Returns an unmodifiable sorted set of module IDs whose refresh outcome matches {@code state}. */
    static Set<String> idsByState(
            List<OfflineBundleDiff.RefreshOutcome> outcomes,
            OfflineBundleDiff.ModuleState state) {
        if (outcomes == null || outcomes.isEmpty() || state == null) {
            return Collections.emptySet();
        }
        Set<String> ids = new TreeSet<String>();
        for (OfflineBundleDiff.RefreshOutcome outcome : outcomes) {
            if (outcome != null && outcome.state == state && outcome.id != null) {
                ids.add(outcome.id);
            }
        }
        return ids.isEmpty() ? Collections.<String>emptySet() : Collections.unmodifiableSet(ids);
    }

    private static final class ParseFailure extends Exception {
        private static final long serialVersionUID = 1L;
    }

    private static final class CatalogJsonParser {
        private final String input;
        private final int length;
        private int pos;

        CatalogJsonParser(String input) {
            this.input = input;
            this.length = input.length();
        }

        Map<String, String> parse() throws ParseFailure {
            TreeMap<String, String> entries = new TreeMap<String, String>();
            Set<String> poisoned = new HashSet<String>();
            skipWhitespace();
            expect('[');
            skipWhitespace();
            if (peek() == ']') {
                pos++;
            } else {
                while (true) {
                    skipWhitespace();
                    parseCatalogEntry(entries, poisoned);
                    skipWhitespace();
                    char ch = nextChar();
                    if (ch == ']') {
                        break;
                    }
                    if (ch != ',') {
                        throw new ParseFailure();
                    }
                }
            }
            skipWhitespace();
            if (pos != length) {
                throw new ParseFailure();
            }
            if (entries.isEmpty()) {
                return Collections.emptyMap();
            }
            return Collections.unmodifiableMap(entries);
        }

        private void parseCatalogEntry(Map<String, String> entries, Set<String> poisoned) throws ParseFailure {
            expect('{');
            skipWhitespace();
            boolean hasId = false;
            boolean idValid = false;
            String id = null;

            boolean hasWasmSha256 = false;
            boolean wasmSha256Conflict = false;
            String wasmSha256 = null;

            boolean hasSha256 = false;
            boolean sha256Conflict = false;
            String sha256 = null;

            if (peek() == '}') {
                pos++;
            } else {
                while (true) {
                    skipWhitespace();
                    String key = readString();
                    skipWhitespace();
                    expect(':');
                    skipWhitespace();
                    if ("id".equals(key)) {
                        String value = readStringOrSkip();
                        if (!hasId) {
                            hasId = true;
                            id = value;
                            idValid = value != null;
                        } else if (value == null || !value.equals(id)) {
                            idValid = false;
                            id = null;
                        }
                    } else if ("wasmSha256".equals(key)) {
                        String value = readStringOrSkip();
                        if (!hasWasmSha256) {
                            hasWasmSha256 = true;
                            wasmSha256 = value;
                        } else if (value == null || !value.equals(wasmSha256)) {
                            wasmSha256Conflict = true;
                            wasmSha256 = null;
                        }
                    } else if ("sha256".equals(key)) {
                        String value = readStringOrSkip();
                        if (!hasSha256) {
                            hasSha256 = true;
                            sha256 = value;
                        } else if (value == null || !value.equals(sha256)) {
                            sha256Conflict = true;
                            sha256 = null;
                        }
                    } else {
                        skipValue(1);
                    }
                    skipWhitespace();
                    char ch = nextChar();
                    if (ch == '}') {
                        break;
                    }
                    if (ch != ',') {
                        throw new ParseFailure();
                    }
                }
            }

            if (idValid && OfflineBundleStore.validId(id)) {
                String digest = hasWasmSha256
                        ? (wasmSha256Conflict ? null : wasmSha256)
                        : (sha256Conflict ? null : sha256);
                if (OfflineBundleDiff.isValidDigest(digest) && !poisoned.contains(id)) {
                    String existing = entries.get(id);
                    if (existing == null) {
                        entries.put(id, digest);
                    } else if (!OfflineBundleDiff.digestsEqual(existing, digest)) {
                        entries.remove(id);
                        poisoned.add(id);
                    }
                }
            }
        }

        private String readStringOrSkip() throws ParseFailure {
            if (peek() == '"') {
                return readString();
            }
            skipValue(1);
            return null;
        }

        private String readString() throws ParseFailure {
            expect('"');
            StringBuilder out = new StringBuilder();
            while (pos < length) {
                char ch = input.charAt(pos++);
                if (ch == '"') {
                    return out.toString();
                }
                if (ch < 0x20) {
                    throw new ParseFailure();
                }
                if (ch == '\\') {
                    if (pos >= length) {
                        throw new ParseFailure();
                    }
                    char esc = input.charAt(pos++);
                    switch (esc) {
                        case '"':
                        case '\\':
                        case '/':
                            out.append(esc);
                            break;
                        case 'b':
                            out.append('\b');
                            break;
                        case 'f':
                            out.append('\f');
                            break;
                        case 'n':
                            out.append('\n');
                            break;
                        case 'r':
                            out.append('\r');
                            break;
                        case 't':
                            out.append('\t');
                            break;
                        case 'u':
                            out.append(readUnicodeEscape());
                            break;
                        default:
                            throw new ParseFailure();
                    }
                } else {
                    out.append(ch);
                }
            }
            throw new ParseFailure();
        }

        private char readUnicodeEscape() throws ParseFailure {
            if (pos + 4 > length) {
                throw new ParseFailure();
            }
            int value = 0;
            for (int i = 0; i < 4; i++) {
                int digit = hexDigit(input.charAt(pos++));
                if (digit < 0) {
                    throw new ParseFailure();
                }
                value = (value << 4) | digit;
            }
            return (char) value;
        }

        private void skipValue(int depth) throws ParseFailure {
            if (depth > MAX_JSON_DEPTH) {
                throw new ParseFailure();
            }
            char ch = peek();
            if (ch == '"') {
                readString();
            } else if (ch == '{') {
                pos++;
                skipWhitespace();
                if (peek() == '}') {
                    pos++;
                    return;
                }
                while (true) {
                    skipWhitespace();
                    readString();
                    skipWhitespace();
                    expect(':');
                    skipWhitespace();
                    skipValue(depth + 1);
                    skipWhitespace();
                    char sep = nextChar();
                    if (sep == '}') {
                        return;
                    }
                    if (sep != ',') {
                        throw new ParseFailure();
                    }
                }
            } else if (ch == '[') {
                pos++;
                skipWhitespace();
                if (peek() == ']') {
                    pos++;
                    return;
                }
                while (true) {
                    skipWhitespace();
                    skipValue(depth + 1);
                    skipWhitespace();
                    char sep = nextChar();
                    if (sep == ']') {
                        return;
                    }
                    if (sep != ',') {
                        throw new ParseFailure();
                    }
                }
            } else if (ch == 't') {
                expectLiteral("true");
            } else if (ch == 'f') {
                expectLiteral("false");
            } else if (ch == 'n') {
                expectLiteral("null");
            } else if (ch == '-' || isDigit(ch)) {
                skipNumber();
            } else {
                throw new ParseFailure();
            }
        }

        private void skipNumber() throws ParseFailure {
            if (peek() == '-') {
                pos++;
            }
            char first = nextChar();
            if (first == '0') {
                if (pos < length && isDigit(input.charAt(pos))) {
                    throw new ParseFailure();
                }
            } else if (first >= '1' && first <= '9') {
                while (pos < length && isDigit(input.charAt(pos))) {
                    pos++;
                }
            } else {
                throw new ParseFailure();
            }
            if (pos < length && input.charAt(pos) == '.') {
                pos++;
                if (pos >= length || !isDigit(input.charAt(pos))) {
                    throw new ParseFailure();
                }
                while (pos < length && isDigit(input.charAt(pos))) {
                    pos++;
                }
            }
            if (pos < length && (input.charAt(pos) == 'e' || input.charAt(pos) == 'E')) {
                pos++;
                if (pos < length && (input.charAt(pos) == '+' || input.charAt(pos) == '-')) {
                    pos++;
                }
                if (pos >= length || !isDigit(input.charAt(pos))) {
                    throw new ParseFailure();
                }
                while (pos < length && isDigit(input.charAt(pos))) {
                    pos++;
                }
            }
        }

        private void expectLiteral(String literal) throws ParseFailure {
            int len = literal.length();
            if (pos + len > length || !input.regionMatches(pos, literal, 0, len)) {
                throw new ParseFailure();
            }
            pos += len;
        }

        private void skipWhitespace() {
            while (pos < length) {
                char ch = input.charAt(pos);
                if (ch == ' ' || ch == '\t' || ch == '\r' || ch == '\n') {
                    pos++;
                } else {
                    break;
                }
            }
        }

        private char peek() throws ParseFailure {
            if (pos >= length) {
                throw new ParseFailure();
            }
            return input.charAt(pos);
        }

        private char nextChar() throws ParseFailure {
            if (pos >= length) {
                throw new ParseFailure();
            }
            return input.charAt(pos++);
        }

        private void expect(char expected) throws ParseFailure {
            if (nextChar() != expected) {
                throw new ParseFailure();
            }
        }

        private static boolean isDigit(char ch) {
            return ch >= '0' && ch <= '9';
        }

        private static int hexDigit(char ch) {
            if (ch >= '0' && ch <= '9') return ch - '0';
            if (ch >= 'a' && ch <= 'f') return 10 + (ch - 'a');
            if (ch >= 'A' && ch <= 'F') return 10 + (ch - 'A');
            return -1;
        }
    }
}
