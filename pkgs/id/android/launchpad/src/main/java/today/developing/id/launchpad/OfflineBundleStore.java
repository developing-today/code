package today.developing.id.launchpad;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** App-private, independently removable first-party WebAssembly modules. */
final class OfflineBundleStore {
    static final long MAX_MODULE_BYTES = 64L * 1024 * 1024;
    static final long MAX_MANIFEST_BYTES = 256L * 1024;
    private static final Pattern MODULE_FILE = Pattern.compile("([a-z0-9][a-z0-9-]{0,79})-web\\.wasm");
    private static final byte[] WASM_V1 = {0, 0x61, 0x73, 0x6d, 1, 0, 0, 0};

    /** Supplies the raw module stream for one app ID during differential refresh. */
    interface ModuleFetcher {
        InputStream open(String id) throws IOException;
    }

    static final class Inventory {
        final Map<String, Long> appBytes;
        final long totalBytes;
        final long usableBytes;

        Inventory(Map<String, Long> appBytes, long usableBytes) {
            Map<String, Long> copy = new TreeMap<String, Long>();
            long total = 0;
            if (appBytes != null) {
                for (Map.Entry<String, Long> entry : appBytes.entrySet()) {
                    Long value = entry.getValue();
                    if (entry.getKey() != null && value != null && value >= 0L) {
                        copy.put(entry.getKey(), value);
                        total += value;
                    }
                }
            }
            this.appBytes = Collections.unmodifiableMap(copy);
            this.totalBytes = total;
            this.usableBytes = Math.max(0L, usableBytes);
        }

        boolean isEmpty() { return appBytes.isEmpty(); }

        int count() { return appBytes.size(); }

        boolean contains(String id) { return id != null && appBytes.containsKey(id); }

        long sizeOf(String id) {
            Long value = id == null ? null : appBytes.get(id);
            return value == null ? 0L : value;
        }

        boolean hasSufficientSpace(long requiredBytes) {
            return requiredBytes <= 0L || usableBytes >= requiredBytes;
        }
    }

    private final File directory;

    OfflineBundleStore(File filesDirectory) {
        directory = new File(filesDirectory, "offline-modules");
    }

    static boolean validId(String id) {
        return id != null && id.matches("[a-z0-9][a-z0-9-]{0,79}");
    }

    static String moduleFileName(String id) {
        if (!validId(id)) throw new IllegalArgumentException("Invalid offline module ID");
        return id + "-web.wasm";
    }

    static boolean hasWasmHeader(byte[] bytes) {
        if (bytes == null || bytes.length < WASM_V1.length) return false;
        for (int i = 0; i < WASM_V1.length; i++) {
            if (bytes[i] != WASM_V1[i]) return false;
        }
        return true;
    }

    static String extractModuleIdFromAssetPath(String path) {
        String prefix = OfflineAssets.PATH + "apps/";
        if (path == null || !path.startsWith(prefix) || !path.endsWith("-web.wasm")) return null;
        String id = path.substring(prefix.length(), path.length() - "-web.wasm".length());
        return validId(id) ? id : null;
    }

    static URL downloadUrl(String id) throws IOException {
        return new URL(CatalogRouting.ORIGIN + "/" + OfflineAssets.PATH + "apps/" + moduleFileName(id));
    }

    private File module(String id) {
        return new File(directory, moduleFileName(id));
    }

    private File manifestFile() {
        return new File(directory, OfflineBundleDiff.MANIFEST_FILE);
    }

    private static void moveAtomically(File temporary, File destination) throws IOException {
        try {
            Files.move(temporary.toPath(), destination.toPath(), StandardCopyOption.ATOMIC_MOVE,
                    StandardCopyOption.REPLACE_EXISTING);
        } catch (AtomicMoveNotSupportedException unsupported) {
            Files.move(temporary.toPath(), destination.toPath(), StandardCopyOption.REPLACE_EXISTING);
        }
    }

    private Map<String, String> readManifestRaw() {
        File file = manifestFile();
        if (!file.isFile()) return new TreeMap<String, String>();
        long length = file.length();
        if (length <= 0 || length > MAX_MANIFEST_BYTES) return new TreeMap<String, String>();
        try {
            byte[] bytes = Files.readAllBytes(file.toPath());
            if (bytes.length > MAX_MANIFEST_BYTES) return new TreeMap<String, String>();
            return new TreeMap<String, String>(
                    OfflineBundleDiff.parseManifest(new String(bytes, StandardCharsets.UTF_8)));
        } catch (IOException unreadable) {
            return new TreeMap<String, String>();
        }
    }

    synchronized Map<String, String> readDigests() {
        Map<String, String> raw = readManifestRaw();
        if (raw.isEmpty()) return Collections.emptyMap();
        Map<String, String> installed = new TreeMap<String, String>();
        for (Map.Entry<String, String> entry : raw.entrySet()) {
            String id = entry.getKey();
            if (isInstalled(id)) installed.put(id, entry.getValue());
        }
        return Collections.unmodifiableMap(installed);
    }

    synchronized void writeDigests(Map<String, String> digests) throws IOException {
        String formatted = OfflineBundleDiff.formatManifest(digests);
        File destination = manifestFile();
        if (formatted.isEmpty()) {
            if (destination.exists() && !destination.delete()) {
                throw new IOException("Cannot clear offline module digest manifest");
            }
            return;
        }
        byte[] payload = formatted.getBytes(StandardCharsets.UTF_8);
        if (payload.length > MAX_MANIFEST_BYTES) {
            throw new IOException("Offline module digest manifest exceeds size limit");
        }
        if (!directory.isDirectory() && !directory.mkdirs() && !directory.isDirectory()) {
            throw new IOException("Cannot create private offline module store");
        }
        File temporary = File.createTempFile("digests--", ".tsv.part", directory);
        try {
            try (FileOutputStream output = new FileOutputStream(temporary, false)) {
                output.write(payload);
                output.getFD().sync();
            }
            moveAtomically(temporary, destination);
        } finally {
            if (temporary.exists() && !temporary.delete()) temporary.deleteOnExit();
        }
    }

    synchronized boolean isInstalled(String id) {
        if (!validId(id)) return false;
        File file = module(id);
        return file.isFile() && file.length() >= WASM_V1.length;
    }

    synchronized Set<String> installedIds() {
        File[] files = directory.listFiles();
        if (files == null) return Collections.emptySet();
        Set<String> ids = new TreeSet<String>();
        for (File file : files) {
            if (!file.isFile() || file.length() < WASM_V1.length) continue;
            Matcher match = MODULE_FILE.matcher(file.getName());
            if (match.matches()) ids.add(match.group(1));
        }
        return Collections.unmodifiableSet(ids);
    }

    synchronized InputStream open(String id) throws IOException {
        if (!isInstalled(id)) return null;
        return new FileInputStream(module(id));
    }

    synchronized InputStream openAssetPath(String path) throws IOException {
        String id = extractModuleIdFromAssetPath(path);
        return id == null ? null : open(id);
    }

    synchronized void install(String id, InputStream source) throws IOException {
        installStream(id, source, null);
    }

    synchronized void installWithDigest(String id, InputStream source, String expectedDigest) throws IOException {
        if (!OfflineBundleDiff.isValidDigest(expectedDigest)) {
            throw new IllegalArgumentException("Invalid SHA-256 digest for offline module " + id);
        }
        installStream(id, source, expectedDigest);
    }

    private void installStream(String id, InputStream source, String expectedDigest) throws IOException {
        File destination = module(id);
        if (source == null) throw new IOException("Offline module response was empty");
        if (!directory.isDirectory() && !directory.mkdirs() && !directory.isDirectory()) {
            throw new IOException("Cannot create private offline module store");
        }
        File temporary = File.createTempFile(id + "--", ".wasm.part", directory);
        MessageDigest sha256 = expectedDigest == null ? null : OfflineBundleDiff.newSha256();
        long count = 0;
        int headerBytes = 0;
        try {
            byte[] buffer = new byte[16 * 1024];
            try (FileOutputStream output = new FileOutputStream(temporary, false)) {
                int read;
                while ((read = source.read(buffer)) != -1) {
                    count += read;
                    if (count > MAX_MODULE_BYTES) throw new IOException("Offline module exceeds size limit");
                    for (int i = 0; i < read && headerBytes < WASM_V1.length; i++, headerBytes++) {
                        if (buffer[i] != WASM_V1[headerBytes]) throw new IOException("Invalid WebAssembly module");
                    }
                    if (sha256 != null) sha256.update(buffer, 0, read);
                    output.write(buffer, 0, read);
                }
                if (headerBytes != WASM_V1.length) throw new IOException("Incomplete WebAssembly module");
                if (sha256 != null) {
                    String actualDigest = OfflineBundleDiff.hex(sha256.digest());
                    if (!OfflineBundleDiff.digestsEqual(actualDigest, expectedDigest)) {
                        throw new IOException("Offline module checksum mismatch");
                    }
                }
                output.getFD().sync();
            }
            moveAtomically(temporary, destination);
        } finally {
            if (temporary.exists() && !temporary.delete()) temporary.deleteOnExit();
        }
        if (expectedDigest != null) {
            Map<String, String> updated = readManifestRaw();
            updated.put(id, expectedDigest.toLowerCase(Locale.ROOT));
            writeDigests(updated);
        } else if (manifestFile().isFile()) {
            Map<String, String> updated = readManifestRaw();
            if (updated.remove(id) != null) writeDigests(updated);
        }
    }

    synchronized OfflineBundleDiff.RefreshPlan planRefresh(Map<String, String> remoteDigests) {
        return OfflineBundleDiff.plan(readDigests(), remoteDigests);
    }

    /**
     * Differentially refresh offline modules against remote SHA-256 digests.
     * Unchanged modules are never passed to {@code fetcher}. Failed fetches leave the
     * previous valid module and digest intact and report a typed stale or missing outcome.
     * Removed modules are reported without being silently deleted.
     */
    /** Removes orphaned staging files left behind by interrupted downloads or manifest writes. */
    synchronized int pruneTemporaryFiles() {
        File[] files = directory.listFiles();
        if (files == null) return 0;
        int removed = 0;
        for (File file : files) {
            if (!file.isFile()) continue;
            String name = file.getName();
            if ((name.endsWith(".wasm.part") || name.endsWith(".tsv.part")) && file.delete()) {
                removed++;
            }
        }
        return removed;
    }

    synchronized List<OfflineBundleDiff.RefreshOutcome> refresh(
            Map<String, String> remoteDigests, ModuleFetcher fetcher) {
        if (remoteDigests == null) throw new IllegalArgumentException("Remote digests must not be null");
        if (fetcher == null) throw new IllegalArgumentException("Module fetcher must not be null");
        pruneTemporaryFiles();
        Map<String, String> installed = readDigests();
        OfflineBundleDiff.RefreshPlan plan = OfflineBundleDiff.plan(installed, remoteDigests);
        Map<String, OfflineBundleDiff.RefreshOutcome> outcomes =
                new TreeMap<String, OfflineBundleDiff.RefreshOutcome>();
        for (String id : plan.unchanged) {
            String digest = installed.get(id);
            outcomes.put(id, new OfflineBundleDiff.RefreshOutcome(
                    id, OfflineBundleDiff.ModuleState.UNCHANGED, digest, digest, null));
        }
        for (String id : plan.toDownload) {
            String expected = remoteDigests.get(id);
            String prior = installed.get(id);
            try (InputStream stream = fetcher.open(id)) {
                installWithDigest(id, stream, expected);
                outcomes.put(id, new OfflineBundleDiff.RefreshOutcome(
                        id, OfflineBundleDiff.ModuleState.UNCHANGED, expected, expected, null));
            } catch (IOException | RuntimeException failure) {
                OfflineBundleDiff.ModuleState state = prior != null
                        ? OfflineBundleDiff.ModuleState.STALE
                        : OfflineBundleDiff.ModuleState.MISSING;
                outcomes.put(id, new OfflineBundleDiff.RefreshOutcome(
                        id, state, prior, expected, failure.getMessage()));
            }
        }
        for (String id : plan.removed) {
            outcomes.put(id, new OfflineBundleDiff.RefreshOutcome(
                    id, OfflineBundleDiff.ModuleState.REMOVED, installed.get(id), null, null));
        }
        return Collections.unmodifiableList(new ArrayList<OfflineBundleDiff.RefreshOutcome>(outcomes.values()));
    }

    synchronized boolean remove(String id) {
        if (!validId(id)) return false;
        File file = module(id);
        if (file.exists() && !file.delete()) return false;
        if (manifestFile().isFile()) {
            Map<String, String> updated = readManifestRaw();
            if (updated.remove(id) != null) {
                try {
                    writeDigests(updated);
                } catch (IOException failure) {
                    return false;
                }
            }
        }
        return true;
    }

    synchronized Inventory inventory() {
        Map<String, Long> bytes = new TreeMap<String, Long>();
        File[] files = directory.listFiles();
        if (files != null) {
            for (File file : files) {
                Matcher match = MODULE_FILE.matcher(file.getName());
                if (file.isFile() && file.length() >= WASM_V1.length && match.matches()) {
                    bytes.put(match.group(1), file.length());
                }
            }
        }
        File volume = directory.exists() ? directory : directory.getParentFile();
        return new Inventory(bytes, volume == null ? 0L : volume.getUsableSpace());
    }

    synchronized int cleanupStaleTempFiles() {
        File[] files = directory.listFiles();
        if (files == null) return 0;
        int removed = 0;
        for (File file : files) {
            if (!file.isFile()) continue;
            String name = file.getName();
            if ((name.endsWith(".wasm.part") || name.endsWith(".tsv.part")) && file.delete()) {
                removed++;
            }
        }
        return removed;
    }
}
