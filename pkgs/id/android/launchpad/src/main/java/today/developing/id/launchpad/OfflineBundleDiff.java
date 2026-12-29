package today.developing.id.launchpad;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Collections;
import java.util.HashSet;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.regex.Pattern;
import java.util.Locale;
import java.util.Collection;

/** Pure Java 8 SHA-256 digest manifest and differential refresh planner for offline Wasm modules. */
final class OfflineBundleDiff {
    static final String MANIFEST_FILE = "digests.tsv";
    private static final Pattern SHA256_HEX = Pattern.compile("[0-9a-f]{64}");
    /** Per-module status reported by a differential refresh plan or outcome. */
    enum ModuleState {
        UNCHANGED,
        STALE,
        MISSING,
        REMOVED
    }
    /** Immutable, deterministically sorted partition of remote and local module IDs. */
    static final class RefreshPlan {
        final Set<String> toDownload;
        final Set<String> unchanged;
        final Set<String> removed;
        final Set<String> stale;

        RefreshPlan(Set<String> toDownload, Set<String> unchanged, Set<String> removed, Set<String> stale) {
            this.toDownload = copySorted(toDownload);
            this.unchanged = copySorted(unchanged);
            this.removed = copySorted(removed);
            this.stale = copySorted(stale);
        }

        private static Set<String> copySorted(Set<String> source) {
            if (source == null || source.isEmpty()) return Collections.emptySet();
            return Collections.unmodifiableSet(new TreeSet<String>(source));
        }

        boolean hasDownloads() {
            return !toDownload.isEmpty();
        }

        boolean hasChanges() {
            return !toDownload.isEmpty() || !removed.isEmpty();
        }

        boolean isUpToDate() {
            return toDownload.isEmpty() && removed.isEmpty();
        }

        int downloadCount() {
            return toDownload.size();
        }

        int totalRemoteCount() {
            return toDownload.size() + unchanged.size();
        }

        int staleCount() {
            return stale.size();
        }

        int missingCount() {
            return toDownload.size() - stale.size();
        }

        int removedCount() {
            return removed.size();
        }

        int unchangedCount() {
            return unchanged.size();
        }

        /** Returns the sorted set of remote module IDs not yet installed locally. */
        Set<String> missing() {
            if (toDownload.isEmpty()) return Collections.emptySet();
            TreeSet<String> result = new TreeSet<String>(toDownload);
            result.removeAll(stale);
            return result.isEmpty() ? Collections.<String>emptySet() : Collections.unmodifiableSet(result);
        }

        /** Deterministic single-line summary for logs and refresh status banners. */
        String formatSummary() {
            if (isUpToDate()) {
                int count = unchanged.size();
                return "up to date (" + count + (count == 1 ? " module)" : " modules)");
            }
            return "download " + downloadCount()
                    + " (" + missingCount() + " new, " + staleCount() + " stale), remove "
                    + removedCount() + ", keep " + unchangedCount();
        }

        ModuleState stateOf(String id) {
            if (id == null) return null;
            if (unchanged.contains(id)) return ModuleState.UNCHANGED;
            if (stale.contains(id)) return ModuleState.STALE;
            if (toDownload.contains(id)) return ModuleState.MISSING;
            if (removed.contains(id)) return ModuleState.REMOVED;
            return null;
        }

        @Override public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof RefreshPlan)) return false;
            RefreshPlan that = (RefreshPlan) other;
            return toDownload.equals(that.toDownload)
                    && unchanged.equals(that.unchanged)
                    && removed.equals(that.removed)
                    && stale.equals(that.stale);
        }

        @Override public int hashCode() {
            return Objects.hash(toDownload, unchanged, removed, stale);
        }

        @Override public String toString() {
            return "RefreshPlan{toDownload=" + toDownload
                    + ", unchanged=" + unchanged
                    + ", removed=" + removed
                    + ", stale=" + stale + "}";
        }
    }
    /** Result of attempting to refresh a single offline module against a remote digest. */
    static final class RefreshOutcome {
        final String id;
        final ModuleState state;
        final String retainedDigest;
        final String expectedDigest;
        final String error;

        RefreshOutcome(String id, ModuleState state, String retainedDigest, String expectedDigest, String error) {
            this.id = id;
            this.state = state;
            this.retainedDigest = retainedDigest;
            this.expectedDigest = expectedDigest;
            this.error = error;
        }

        boolean isUpToDate() {
            return state == ModuleState.UNCHANGED && !hasError();
        }

        boolean hasError() {
            return error != null && !error.isEmpty();
        }

        /** True when a valid retained local module digest remains available for offline launch. */
        boolean hasRetainedModule() {
            return isValidDigest(retainedDigest);
        }

        @Override public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof RefreshOutcome)) return false;
            RefreshOutcome that = (RefreshOutcome) other;
            return Objects.equals(id, that.id)
                    && state == that.state
                    && Objects.equals(retainedDigest, that.retainedDigest)
                    && Objects.equals(expectedDigest, that.expectedDigest)
                    && Objects.equals(error, that.error);
        }

        @Override public int hashCode() {
            return Objects.hash(id, state, retainedDigest, expectedDigest, error);
        }

        @Override public String toString() {
            return "RefreshOutcome{id=" + id + ", state=" + state
                    + ", retainedDigest=" + retainedDigest
                    + ", expectedDigest=" + expectedDigest
                    + (error == null ? "" : ", error=" + error) + "}";
        }
    }
    private OfflineBundleDiff() {}
    static boolean isValidDigest(String digest) {
        return digest != null && SHA256_HEX.matcher(digest).matches();
    }
    static MessageDigest newSha256() {
        try {
            return MessageDigest.getInstance("SHA-256");
        } catch (NoSuchAlgorithmException missing) {
            throw new IllegalStateException("SHA-256 unavailable", missing);
        }
    }
    static String hex(byte[] digest) {
        if (digest == null) throw new IllegalArgumentException("Digest bytes must not be null");
        StringBuilder out = new StringBuilder(digest.length * 2);
        for (int i = 0; i < digest.length; i++) {
            int b = digest[i] & 0xff;
            out.append(Character.forDigit(b >>> 4, 16));
            out.append(Character.forDigit(b & 0x0f, 16));
        }
        return out.toString();
    }
    static String sha256Hex(byte[] data) {
        if (data == null) throw new IllegalArgumentException("Module bytes must not be null");
        return hex(newSha256().digest(data));
    }
    static boolean digestsEqual(String left, String right) {
        if (!isValidDigest(left) || !isValidDigest(right)) return false;
        return MessageDigest.isEqual(
                left.getBytes(StandardCharsets.US_ASCII),
                right.getBytes(StandardCharsets.US_ASCII));
    }
    static boolean matchesDigest(byte[] data, String expectedDigest) {
        if (data == null || !isValidDigest(expectedDigest)) return false;
        return digestsEqual(sha256Hex(data), expectedDigest);
    }
    /**
     * Format a deterministic UTF-8 TSV manifest (`id\tsha256\n`) sorted by app ID.
     * Fails closed with {@link IllegalArgumentException} on any invalid ID or digest.
     */
    static String formatManifest(Map<String, String> digests) {
        if (digests == null || digests.isEmpty()) return "";
        TreeMap<String, String> sorted = new TreeMap<String, String>();
        for (Map.Entry<String, String> entry : digests.entrySet()) {
            String id = entry.getKey();
            String digest = entry.getValue();
            if (!OfflineBundleStore.validId(id)) {
                throw new IllegalArgumentException("Invalid offline module ID in manifest: " + id);
            }
            if (!isValidDigest(digest)) {
                throw new IllegalArgumentException("Invalid SHA-256 digest for module " + id);
            }
            sorted.put(id, digest);
        }
        StringBuilder out = new StringBuilder(sorted.size() * 80);
        for (Map.Entry<String, String> entry : sorted.entrySet()) {
            out.append(entry.getKey()).append('\t').append(entry.getValue()).append('\n');
        }
        return out.toString();
    }
    /**
     * Parse a TSV digest manifest, ignoring malformed or invalid lines without throwing.
     * Duplicate IDs with conflicting digests fail closed by dropping the ID so it is re-fetched.
     */
    static Map<String, String> parseManifest(String text) {
        if (text == null || text.isEmpty()) return Collections.emptyMap();
        TreeMap<String, String> entries = new TreeMap<String, String>();
        Set<String> poisoned = new HashSet<String>();
        int start = 0;
        int len = text.length();
        while (start < len) {
            int end = text.indexOf('\n', start);
            if (end < 0) end = len;
            int lineEnd = end;
            if (lineEnd > start && text.charAt(lineEnd - 1) == '\r') lineEnd--;
            if (lineEnd > start) {
                String line = text.substring(start, lineEnd);
                int tab = line.indexOf('\t');
                if (tab > 0 && line.indexOf('\t', tab + 1) < 0) {
                    String id = line.substring(0, tab);
                    String digest = line.substring(tab + 1);
                    if (OfflineBundleStore.validId(id) && isValidDigest(digest) && !poisoned.contains(id)) {
                        String existing = entries.get(id);
                        if (existing == null) {
                            entries.put(id, digest);
                        } else if (!digestsEqual(existing, digest)) {
                            entries.remove(id);
                            poisoned.add(id);
                        }
                    }
                }
            }
            start = end + 1;
        }
        return Collections.unmodifiableMap(entries);
    }
    /**
     * Compute a differential refresh plan between installed and remote per-module digests.
     * Invalid installed entries are ignored (fail closed so they are re-fetched if still remote).
     * Invalid remote IDs or digests fail closed with {@link IllegalArgumentException}.
     */
    static RefreshPlan plan(Map<String, String> installedDigests, Map<String, String> remoteDigests) {
        TreeMap<String, String> installed = new TreeMap<String, String>();
        if (installedDigests != null) {
            for (Map.Entry<String, String> entry : installedDigests.entrySet()) {
                String id = entry.getKey();
                String digest = entry.getValue();
                if (OfflineBundleStore.validId(id) && isValidDigest(digest)) {
                    installed.put(id, digest);
                }
            }
        }
        TreeMap<String, String> remote = new TreeMap<String, String>();
        if (remoteDigests != null) {
            for (Map.Entry<String, String> entry : remoteDigests.entrySet()) {
                String id = entry.getKey();
                String digest = entry.getValue();
                if (!OfflineBundleStore.validId(id)) {
                    throw new IllegalArgumentException("Invalid remote offline module ID: " + id);
                }
                if (!isValidDigest(digest)) {
                    throw new IllegalArgumentException("Invalid remote SHA-256 digest for module " + id);
                }
                remote.put(id, digest);
            }
        }
        Set<String> toDownload = new TreeSet<String>();
        Set<String> unchanged = new TreeSet<String>();
        Set<String> stale = new TreeSet<String>();
        Set<String> removed = new TreeSet<String>();
        for (Map.Entry<String, String> entry : remote.entrySet()) {
            String id = entry.getKey();
            String expected = entry.getValue();
            String local = installed.get(id);
            if (local == null) {
                toDownload.add(id);
            } else if (digestsEqual(local, expected)) {
                unchanged.add(id);
            } else {
                toDownload.add(id);
                stale.add(id);
            }
        }
        for (String id : installed.keySet()) {
            if (!remote.containsKey(id)) removed.add(id);
        }
        return new RefreshPlan(toDownload, unchanged, removed, stale);
    }
    /** Trims and lowercases a 64-hex SHA-256 digest, or returns {@code null} when invalid. */
    static String normalizeDigest(String digest) {
        if (digest == null) return null;
        String normalized = digest.trim().toLowerCase(Locale.ROOT);
        return isValidDigest(normalized) ? normalized : null;
    }
    /**
     * Computes the next digest manifest map after applying a batch of refresh outcomes and removals.
     * Invalid entries and errored outcomes are ignored (fail closed).
     */
    static Map<String, String> applyOutcomes(
            Map<String, String> currentDigests,
            Collection<RefreshOutcome> outcomes,
            Set<String> removedIds) {
        TreeMap<String, String> next = new TreeMap<String, String>();
        if (currentDigests != null) {
            for (Map.Entry<String, String> entry : currentDigests.entrySet()) {
                String id = entry.getKey();
                String digest = entry.getValue();
                if (OfflineBundleStore.validId(id) && isValidDigest(digest)) {
                    next.put(id, digest);
                }
            }
        }
        if (removedIds != null) {
            for (String id : removedIds) {
                if (id != null) next.remove(id);
            }
        }
        if (outcomes != null) {
            for (RefreshOutcome outcome : outcomes) {
                if (outcome == null || outcome.hasError()) continue;
                if (outcome.state == ModuleState.REMOVED) {
                    if (outcome.id != null) next.remove(outcome.id);
                    continue;
                }
                if (outcome.state == ModuleState.UNCHANGED
                        && OfflineBundleStore.validId(outcome.id)
                        && isValidDigest(outcome.retainedDigest)) {
                    next.put(outcome.id, outcome.retainedDigest);
                }
            }
        }
        return Collections.unmodifiableMap(next);
    }
    private static final RefreshPlan EMPTY_PLAN = new RefreshPlan(
            Collections.<String>emptySet(),
            Collections.<String>emptySet(),
            Collections.<String>emptySet(),
            Collections.<String>emptySet());
    /** Return an immutable empty refresh plan representing an up-to-date empty bundle set. */
    static RefreshPlan emptyPlan() {
        return EMPTY_PLAN;
    }
    /**
     * Produce an immutable sorted manifest by applying incremental updates and removals to a base manifest.
     * Invalid entries in {@code base} are dropped (fail-closed); invalid entries in {@code updates} throw
     * {@link IllegalArgumentException}.
     */
    static Map<String, String> mergeManifest(
            Map<String, String> base,
            Map<String, String> updates,
            Set<String> removals) {
        TreeMap<String, String> merged = new TreeMap<String, String>();
        if (base != null) {
            for (Map.Entry<String, String> entry : base.entrySet()) {
                String id = entry.getKey();
                String digest = entry.getValue();
                if (OfflineBundleStore.validId(id) && isValidDigest(digest)) {
                    merged.put(id, digest);
                }
            }
        }
        if (removals != null) {
            for (String id : removals) {
                if (id != null) merged.remove(id);
            }
        }
        if (updates != null) {
            for (Map.Entry<String, String> entry : updates.entrySet()) {
                String id = entry.getKey();
                String digest = entry.getValue();
                if (!OfflineBundleStore.validId(id)) {
                    throw new IllegalArgumentException("Invalid offline module ID in manifest update: " + id);
                }
                if (!isValidDigest(digest)) {
                    throw new IllegalArgumentException("Invalid SHA-256 digest in manifest update for " + id);
                }
                merged.put(id, digest);
            }
        }
        return merged.isEmpty() ? Collections.<String, String>emptyMap() : Collections.unmodifiableMap(merged);
    }
}
