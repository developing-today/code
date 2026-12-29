package today.developing.id.launchpad;

import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Set;

/** Test inventory for the private Chromium exercise. No socket, bridge or app entry point. */
public final class OrderedReadAssets {
    private static final String APP = "ordered-probe";
    private static final String ORIGIN = "https://appassets.androidplatform.net/";

    // Contract: extracted APK assets, test directory with probe.wasm, expected SHA-256.
    public static void main(String[] args) throws Exception {
        if (args.length != 3 || !args[2].matches("[0-9a-f]{64}")) throw new IllegalArgumentException();
        Path assets = Path.of(args[0]);
        Path work = Path.of(args[1]);
        OfflineBundleStore store = new OfflineBundleStore(work.toFile());
        try (InputStream bytes = Files.newInputStream(work.resolve("probe.wasm"))) {
            store.installWithDigest(APP, bytes, args[2]);
        }
        Set<String> ids = store.installedIds();
        if (!ids.equals(Set.of(APP))) throw new AssertionError("Expected a clean private module store");
        String page = OfflineAssets.page(APP);
        String index = OfflineAssets.resolve(page, true, ids);
        emit(page, index, assets.resolve(index));
        String module = OfflineAssets.moduleUrl(APP);
        String path = OfflineAssets.resolve(module, false, ids);
        Path served = work.resolve("served.wasm");
        try (InputStream bytes = store.openAssetPath(path)) { Files.copy(bytes, served); }
        emit(module, path, served);
        try (var paths = Files.walk(assets.resolve("try"))) {
            for (Path file : paths.filter(Files::isRegularFile).toList()) {
                String asset = assets.relativize(file).toString();
                if (asset.endsWith(".wasm")) throw new AssertionError("Packaged Wasm");
                String url = ORIGIN + asset;
                if (asset.equals(OfflineAssets.resolve(url, false, ids))) emit(url, asset, file);
                if (asset.equals(OfflineAssets.resolve(url + "?v=public1", false, ids)))
                    emit(url + "?v=public1", asset, file);
            }
        }
    }

    private static void emit(String url, String path, Path file) {
        System.out.println(url + "\t" + OfflineAssets.mime(path) + "\t" + file);
    }
}
