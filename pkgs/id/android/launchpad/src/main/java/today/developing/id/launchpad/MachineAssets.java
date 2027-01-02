package today.developing.id.launchpad;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.HashSet;
import java.util.Set;

/** Separate, local-only WebView origin. No private player modules or native bridge. */
final class MachineAssets {
    static final String ORIGIN = "https://cartridges.invalid";
    static final String NOTICES = "try/platforms/notices/THIRD_PARTY_NOTICES.md";
    private final Set<String> assets = new HashSet<>();

    MachineAssets(InputStream index) throws IOException {
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(index, StandardCharsets.UTF_8))) {
            for (String file; (file = reader.readLine()) != null;) {
                if (!file.matches("(?:[a-z0-9-]+/)+[a-zA-Z0-9_][a-zA-Z0-9_.-]*")
                        || file.startsWith("player/") || !assets.add("try/" + file)) {
                    throw new IOException("Invalid machine asset index");
                }
            }
        }
        if (!assets.contains("try/system/index.html") || !assets.contains(NOTICES)) {
            throw new IOException("Incomplete machine asset index");
        }
    }

    static boolean noticeFile(String file) {
        if (file == null || !file.endsWith(".json")) return false;
        String name = file.substring(0, file.length() - 5);
        if ("chip8-archive".equals(name)) return true;
        return CatalogRouting.MACHINES.contains(name) && !"chip8".equals(name)
                && !"superchip".equals(name) && !"xochip".equals(name) && !"gbc".equals(name);
    }

    // A query may name a hosted publication. Keep those launches online.
    static String fromHosted(String url) {
        if (url == null || !url.startsWith(CatalogRouting.ORIGIN + "/try/system/")) return null;
        String path = url.substring(CatalogRouting.ORIGIN.length());
        return CatalogRouting.machinePath(path) ? ORIGIN + path : null;
    }

    String resolve(String url, boolean page) {
        if (url == null || !url.startsWith(ORIGIN + "/try/")) return null;
        String asset = url.substring(ORIGIN.length() + 1);
        if (page) {
            if (NOTICES.equals(asset)) return asset;
            int query = asset.indexOf('?');
            if (query >= 0) {
                if (!asset.substring(query).matches("\\?sha256=[0-9a-f]{8,64}")) return null;
                asset = asset.substring(0, query);
            }
            return CatalogRouting.machinePath("/" + asset) ? "try/system/index.html" : null;
        }
        return assets.contains(asset) && !asset.endsWith(".html") ? asset : null;
    }
}
