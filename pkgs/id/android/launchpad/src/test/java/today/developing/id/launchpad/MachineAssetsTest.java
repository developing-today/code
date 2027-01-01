package today.developing.id.launchpad;

import org.junit.Test;

import java.io.File;
import java.io.FileInputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

import static org.junit.Assert.*;

public class MachineAssetsTest {
    private final File assets = new File(System.getProperty("launchpad.assets"));

    @Test public void everyRegistryMachineHasAnOfflineRouteAndAnAdapter() throws Exception {
        // Oracle: all shipped registry system IDs, including the three shared profiles.
        MachineAssets local = new MachineAssets(new FileInputStream(new File(assets, "cartridge-assets.txt")));
        String registry = new String(Files.readAllBytes(
                new File(assets, "try/platforms/system-registry.mjs").toPath()), StandardCharsets.UTF_8);
        Matcher ids = Pattern.compile("(?m)^\\s+systemId: \"([a-z0-9-]+)\",").matcher(registry);
        Set<String> expected = new HashSet<>();
        while (ids.find()) expected.add(ids.group(1));
        assertEquals(25, expected.size());
        assertEquals(expected, CatalogRouting.MACHINES);
        for (String id : expected) {
            String route = "/try/system/" + id + "/";
            String hosted = Catalog.ORIGIN + route;
            String url = MachineAssets.ORIGIN + route;
            assertEquals(hosted, CatalogRouting.resolveDestination(id, "id", 1, route, null));
            assertEquals(hosted, HostedLinks.canonical(hosted.substring(0, hosted.length() - 1)));
            assertEquals(hosted, HostedLinks.share(hosted));
            assertEquals(url, MachineAssets.fromHosted(hosted));
            assertEquals("try/system/index.html", local.resolve(url, true));
            assertEquals("try/system/index.html", local.resolve(url + "cart/beacon/?sha256=abcd0123", true));
            String family = id.equals("gbc") ? "gb"
                    : id.equals("superchip") || id.equals("xochip") ? "chip8" : id;
            String adapter = "try/platforms/adapters/" + family + ".mjs";
            assertEquals(adapter, local.resolve(MachineAssets.ORIGIN + "/" + adapter, false));
            assertTrue(new File(assets, adapter).length() > 0);
            String notice = "try/platforms/notices/" + (family.equals("chip8") ? "chip8-archive" : family) + ".json";
            assertEquals(notice, local.resolve(MachineAssets.ORIGIN + "/" + notice, false));
            assertTrue(new File(assets, notice).length() > 0);
            assertEquals(notice, OfflineAssets.resolve("https://appassets.androidplatform.net/" + notice,
                    false, Collections.emptySet()));
        }
        assertEquals(MachineAssets.NOTICES, local.resolve(MachineAssets.ORIGIN + "/" + MachineAssets.NOTICES, true));
        assertEquals("text/plain", OfflineAssets.mime(MachineAssets.NOTICES));
        assertEquals("application/octet-stream", OfflineAssets.mime("try/platforms/fixtures/genesis/homebrew.md"));
    }

    @Test public void versionedRuntimePreviewsAndExistingLinksKeepTheirListingId() {
        // Oracle: both directory aliases preserve the approved id in shared links.
        for (String base : new String[]{"/try/platforms/", "/try/runtimes/v1/"}) {
            String path = base + "?id=roc-stdio";
            String full = Catalog.ORIGIN + path;
            assertEquals(full, HostedLinks.canonical(Catalog.ORIGIN + base.substring(0, base.length() - 1)
                    + "?id=roc-stdio"));
            assertEquals(full, HostedLinks.share(full + "&room=private"));
            assertEquals(full, CatalogRouting.resolveDestination("roc-stdio", "id", 1, path, null));
            assertEquals(CatalogRouting.listingUrl("roc-web-wasm"),
                    CatalogRouting.resolveDestination("roc-web-wasm", "id", 1, path, null));
            assertEquals(CatalogRouting.listingUrl("roc-stdio"),
                    CatalogRouting.resolveDestination("roc-stdio", "other", 1, path, null));
        }
    }

    @Test public void onlyIndexedSubresourcesAndFirstPartyMachinePagesOpenLocally() throws Exception {
        // Oracle: publisher releases require review, private modules and network APIs are absent.
        MachineAssets local = new MachineAssets(new FileInputStream(new File(assets, "cartridge-assets.txt")));
        String review = CatalogRouting.listingUrl("gb");
        assertEquals(review, CatalogRouting.resolveDestination("gb", "publisher", 1, "/try/system/gb/", null));
        assertEquals(review, CatalogRouting.resolveDestination("gb", "id", 2, "/try/system/gb/", null));
        assertEquals(review, CatalogRouting.resolveDestination("gb", "id", 1, "/try/system/gbc/", null));
        assertEquals(Catalog.ORIGIN + "/try/system/chip8/",
                CatalogRouting.resolveDestination("chip-8", "id", 1, "/try/system/chip8/", null));
        assertNull(MachineAssets.fromHosted(Catalog.ORIGIN + "/try/system/gb/?app=published"));
        assertNull(MachineAssets.fromHosted("https://other.invalid/try/system/gb/"));
        for (String path : new String[]{"system/unknown/", "system/gb/%2e%2e/", "system/gb/cart/a%2fb/",
                "system/gb/cart/test/?sha256=123", "system/../store/", "platforms/notices/a.json",
                "player/apps/checklist-web.wasm", "store/api", "system/system.mjs?different"}) {
            String url = MachineAssets.ORIGIN + "/try/" + path;
            assertNull(path, local.resolve(url, true));
            assertNull(path, local.resolve(url, false));
        }
        assertNull(local.resolve(MachineAssets.ORIGIN + "/try/system/system.mjs", true));
        assertNull(local.resolve(MachineAssets.ORIGIN + "/try/system/index.html", false));
        assertNull(local.resolve(Catalog.ORIGIN + "/try/system/gb/", true));
    }
}
