package today.developing.id.launchpad;

import android.os.StatFs;
import java.io.File;
import java.util.Collections;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.TreeMap;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;


/**
 * Pure Java 8 storage accounting and explicit per-app eviction helper for offline Wasm bundles.
 * Reports usage and device free space without enforcing silent quotas.
 */
final class StorageQuota {
    private static final long KB = 1_000L;
    private static final long MB = 1_000_000L;
    private static final long GB = 1_000_000_000L;
    /** Immutable snapshot of installed offline bundle sizes and device usable space. */
    static final class Snapshot {
        final long totalBundleBytes;
        final long usableDeviceBytes;
        final Map<String, Long> appBytes;

        Snapshot(Map<String, Long> appBytes, long usableDeviceBytes) {
            Map<String, Long> sorted = new TreeMap<String, Long>();
            long total = 0L;
            if (appBytes != null) {
                for (Map.Entry<String, Long> entry : appBytes.entrySet()) {
                    String id = entry.getKey();
                    Long bytes = entry.getValue();
                    if (id == null || bytes == null) continue;
                    long safe = Math.max(0L, bytes.longValue());
                    sorted.put(id, safe);
                    total = total > Long.MAX_VALUE - safe ? Long.MAX_VALUE : total + safe;
                }
            }
            this.appBytes = Collections.unmodifiableMap(sorted);
            this.totalBundleBytes = total;
            this.usableDeviceBytes = Math.max(0L, usableDeviceBytes);
        }

        int appCount() {
            return appBytes.size();
        }

        long bytesFor(String id) {
            if (id == null) return 0L;
            Long bytes = appBytes.get(id);
            return bytes == null ? 0L : bytes.longValue();
        }

        boolean isEmpty() {
            return appBytes.isEmpty();
        }

        boolean containsApp(String id) {
            return id != null && appBytes.containsKey(id);
        }

        /** Returns the installed app ID occupying the most bytes (ties break alphabetically), or null if empty. */
        String largestAppId() {
            String bestId = null;
            long bestBytes = -1L;
            for (Map.Entry<String, Long> entry : appBytes.entrySet()) {
                long size = entry.getValue().longValue();
                if (bestId == null || size > bestBytes) {
                    bestId = entry.getKey();
                    bestBytes = size;
                }
            }
            return bestId;
        }

        /** Returns true when {@code additionalBytes} fits within {@link #usableDeviceBytes}. */
        boolean canFit(long additionalBytes) {
            return additionalBytes <= 0L || additionalBytes <= usableDeviceBytes;
        }

        @Override public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof Snapshot)) return false;
            Snapshot that = (Snapshot) other;
            return totalBundleBytes == that.totalBundleBytes
                    && usableDeviceBytes == that.usableDeviceBytes
                    && appBytes.equals(that.appBytes);
        }

        @Override public int hashCode() {
            return Objects.hash(totalBundleBytes, usableDeviceBytes, appBytes);
        }

        @Override public String toString() {
            return "Snapshot{totalBundleBytes=" + totalBundleBytes
                    + ", usableDeviceBytes=" + usableDeviceBytes
                    + ", appBytes=" + appBytes + "}";
        }
    }
    private StorageQuota() {}
    /** Computes an immutable storage snapshot from the store inventory and caller-supplied free space. */
    static Snapshot inspect(OfflineBundleStore store, long usableBytes) {
        if (store == null) {
            return new Snapshot(Collections.<String, Long>emptyMap(), usableBytes);
        }
        OfflineBundleStore.Inventory inventory = store.inventory();
        return new Snapshot(inventory.appBytes, usableBytes);
    }
    /**
     * Queries available device bytes via {@link StatFs} for {@code dir}, walking up to the nearest
     * existing ancestor if needed and falling back to {@link File#getUsableSpace()} when
     * {@link StatFs} throws or is unavailable (such as under plain JVM unit tests).
     */
    static long usableBytesFor(File dir) {
        File target = dir;
        while (target != null && !target.exists()) {
            target = target.getParentFile();
        }
        if (target == null) return 0L;
        try {
            StatFs stats = new StatFs(target.getPath());
            long available = stats.getAvailableBytes();
            if (available >= 0L) return available;
        } catch (RuntimeException | LinkageError unavailable) {
            // Plain JVM tests link against stub android.jar; fall back to File.getUsableSpace().
        }
        return Math.max(0L, target.getUsableSpace());
    }
    /**
     * Explicitly removes one app's offline module and its digest manifest entry.
     * Rejects null or invalid IDs without modifying any files on disk.
     */
    static boolean evictApp(OfflineBundleStore store, String id) {
        if (store == null || !OfflineBundleStore.validId(id)) return false;
        return store.remove(id);
    }
    /** Formats a byte count deterministically in {@link Locale#US} using SI decimal units. */
    static String formatBytes(long bytes) {
        if (bytes <= 0L) return "0 B";
        if (bytes < KB) return bytes + " B";
        if (bytes < MB) return String.format(Locale.US, "%.1f KB", bytes / (double) KB);
        if (bytes < GB) return String.format(Locale.US, "%.1f MB", bytes / (double) MB);
        return String.format(Locale.US, "%.1f GB", bytes / (double) GB);
    }
    /** Formats the compact catalog header line summarizing offline usage and free device space. */
    static String formatHeaderSummary(Snapshot snapshot) {
        Snapshot effective = snapshot == null
                ? new Snapshot(Collections.<String, Long>emptyMap(), 0L)
                : snapshot;
        int count = effective.appCount();
        String appWord = count == 1 ? "app" : "apps";
        return "Offline: " + formatBytes(effective.totalBundleBytes)
                + " (" + count + " " + appWord + ")  \u00b7  "
                + formatBytes(effective.usableDeviceBytes) + " free";
    }
    /**
     * Explicitly removes each valid app ID in {@code ids} and returns the number of installed
     * modules evicted. Fails closed on null or invalid entries without throwing.
     */
    static int evictAll(OfflineBundleStore store, Iterable<String> ids) {
        if (store == null || ids == null) return 0;
        int evicted = 0;
        for (String id : ids) {
            if (OfflineBundleStore.validId(id) && store.isInstalled(id) && store.remove(id)) {
                evicted++;
            }
        }
        return evicted;
    }
    /**
     * Explicitly removes each valid, unique app ID in {@code ids} and returns the count removed.
     * Ignores null, invalid, or duplicate IDs without throwing.
     */
    static int evictApps(OfflineBundleStore store, Collection<String> ids) {
        if (store == null || ids == null || ids.isEmpty()) return 0;
        HashSet<String> seen = new HashSet<String>();
        int removed = 0;
        for (String id : ids) {
            if (id != null && seen.add(id) && evictApp(store, id)) {
                removed++;
            }
        }
        return removed;
    }
}
