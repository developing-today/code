package today.developing.id.launchpad;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.Collections;
import java.util.Objects;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** App-private, independently removable first-party WebAssembly modules. */
final class OfflineBundleStore {
    static final long MAX_MODULE_BYTES = 64L * 1024 * 1024;
    private static final Pattern VALID_ID = Pattern.compile("[a-z0-9][a-z0-9-]{0,79}");
    private static final Pattern MODULE_FILE = Pattern.compile("([a-z0-9][a-z0-9-]{0,79})-web\\.wasm");
    private static final byte[] WASM_V1 = {0, 0x61, 0x73, 0x6d, 1, 0, 0, 0};

    static final class Inventory {
        final Map<String, Long> appBytes;
        final long totalBytes;
        final long usableBytes;

        Inventory(Map<String, Long> appBytes, long usableBytes) {
            Map<String, Long> copy = appBytes == null ? Collections.emptyMap() : new TreeMap<>(appBytes);
            this.appBytes = Collections.unmodifiableMap(copy);
            long total = 0;
            for (long bytes : this.appBytes.values()) total += bytes;
            this.totalBytes = total;
            this.usableBytes = Math.max(0L, usableBytes);
        }

        boolean isEmpty() { return appBytes.isEmpty(); }

        int appCount() { return appBytes.size(); }

        long bytesFor(String id) {
            if (id == null) return 0L;
            Long value = appBytes.get(id);
            return value == null ? 0L : value;
        }
    }

    private final File directory;

    OfflineBundleStore(File filesDirectory) {
        directory = new File(Objects.requireNonNull(filesDirectory, "filesDirectory"), "offline-modules");
    }

    static boolean validId(String id) {
        return id != null && VALID_ID.matcher(id).matches();
    }

    static URL downloadUrl(String id) throws IOException {
        if (!validId(id)) throw new IllegalArgumentException("Invalid offline module ID");
        return new URL(Catalog.ORIGIN + "/" + OfflineAssets.PATH + "apps/" + id + "-web.wasm");
    }

    private File module(String id) {
        if (!validId(id)) throw new IllegalArgumentException("Invalid offline module ID");
        return new File(directory, id + "-web.wasm");
    }

    synchronized boolean isInstalled(String id) {
        if (!validId(id)) return false;
        File file = module(id);
        return file.isFile() && file.length() >= WASM_V1.length;
    }

    synchronized Set<String> installedIds() {
        File[] files = directory.listFiles();
        if (files == null) return Collections.emptySet();
        Set<String> ids = new TreeSet<>();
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
        String prefix = OfflineAssets.PATH + "apps/";
        if (path == null || !path.startsWith(prefix) || !path.endsWith("-web.wasm")) return null;
        String id = path.substring(prefix.length(), path.length() - "-web.wasm".length());
        return open(id);
    }

    synchronized void install(String id, InputStream source) throws IOException {
        File destination = module(id);
        if (source == null) throw new IOException("Offline module response was empty");
        if (!directory.isDirectory() && !directory.mkdirs() && !directory.isDirectory()) {
            throw new IOException("Cannot create private offline module store");
        }
        File temporary = File.createTempFile(id + "--", ".wasm.part", directory);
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
                    output.write(buffer, 0, read);
                }
                output.getFD().sync();
            }
            if (headerBytes != WASM_V1.length) throw new IOException("Incomplete WebAssembly module");
            try {
                Files.move(temporary.toPath(), destination.toPath(), StandardCopyOption.ATOMIC_MOVE,
                        StandardCopyOption.REPLACE_EXISTING);
            } catch (AtomicMoveNotSupportedException unsupported) {
                Files.move(temporary.toPath(), destination.toPath(), StandardCopyOption.REPLACE_EXISTING);
            }
        } finally {
            if (temporary.exists() && !temporary.delete()) temporary.deleteOnExit();
        }
    }

    synchronized long installedBytes(String id) {
        if (!isInstalled(id)) return 0L;
        return module(id).length();
    }

    synchronized boolean remove(String id) {
        if (!validId(id)) return false;
        File file = module(id);
        return !file.exists() || file.delete();
    }

    synchronized int removeAll() {
        File[] files = directory.listFiles();
        if (files == null) return 0;
        int removed = 0;
        for (File file : files) {
            if (file.isFile() && MODULE_FILE.matcher(file.getName()).matches() && file.delete()) {
                removed++;
            }
        }
        return removed;
    }

    synchronized Inventory inventory() {
        Map<String, Long> bytes = new TreeMap<>();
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
}
