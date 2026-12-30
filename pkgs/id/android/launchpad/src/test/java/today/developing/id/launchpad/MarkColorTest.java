package today.developing.id.launchpad;

import org.junit.Test;

import java.util.HashSet;
import java.util.Set;

import static org.junit.Assert.*;

public class MarkColorTest {
    @Test public void defaultsToGreenWithNoStoredPreference() {
        // Oracle (default): no stored preference decodes to green.
        assertEquals(MarkColor.GREEN, MarkColor.DEFAULT.color);
        assertEquals(MarkColor.DEFAULT, MarkColor.decodeOrDefault(null));
        assertEquals(MarkColor.DEFAULT, MarkColor.decodeOrDefault(""));
        assertEquals(MarkColor.DEFAULT, MarkColor.decodeOrDefault("null"));
    }

    @Test public void everyOptionResolvesToItsOwnAssetSet() {
        // Oracle (resolution): the eight options are exactly the shipped
        // colorways, and each resolves to a distinct composite, foreground,
        // background and launcher-icon resource.
        assertEquals(8, MarkColor.ALL.size());
        assertEquals(
                java.util.List.of("green", "cyan", "orange", "purple", "red", "yellow", "pink", "white"),
                MarkColor.ALL);
        Set<Integer> composites = new HashSet<>();
        Set<Integer> foregrounds = new HashSet<>();
        Set<Integer> backgrounds = new HashSet<>();
        Set<Integer> icons = new HashSet<>();
        for (String key : MarkColor.ALL) {
            MarkColor mark = MarkColor.of(key);
            assertNotNull(mark);
            assertTrue(composites.add(mark.compositeResource()));
            assertTrue(foregrounds.add(mark.foregroundResource()));
            assertTrue(backgrounds.add(mark.backgroundResource()));
            assertTrue(icons.add(mark.iconResource()));
        }
        assertEquals(8, composites.size());
        assertEquals(8, foregrounds.size());
        assertEquals(8, backgrounds.size());
        assertEquals(8, icons.size());
    }

    @Test public void storedChoiceSurvivesRestart() {
        // Oracle (restart): the persisted form is exactly what encode()
        // writes to SharedPreferences; decoding it after a restart (a fresh
        // decode of the stored string) restores the same colorway.
        for (String key : MarkColor.ALL) {
            MarkColor chosen = MarkColor.of(key);
            assertNotNull(chosen);
            String stored = chosen.encode();
            assertEquals(chosen, MarkColor.decode(stored));
            assertEquals(chosen, MarkColor.decodeOrDefault(stored));
        }
    }

    @Test public void rejectsUnknownOrMalformedValues() {
        // Oracle (rejection): unknown colorways and malformed payloads fall
        // back to the green default instead of resolving to an asset.
        assertNull(MarkColor.of("chartreuse"));
        assertNull(MarkColor.decode("{\"mark\":\"chartreuse\"}"));
        assertNull(MarkColor.decode("{\"mark\":7}"));
        assertNull(MarkColor.decode("{}"));
        assertNull(MarkColor.decode("{bad"));
        assertNull(MarkColor.decode("{\"mark\":\"" + "x".repeat(600) + "\"}"));
        assertEquals(MarkColor.DEFAULT, MarkColor.decodeOrDefault("{\"mark\":\"chartreuse\"}"));
    }

    @Test public void labelsNameEveryColorwayAndMarkTheDefault() {
        assertEquals("Green (default)", MarkColor.label(MarkColor.GREEN));
        for (String key : MarkColor.ALL) {
            assertFalse(MarkColor.label(key).isEmpty());
            if (!MarkColor.GREEN.equals(key)) {
                assertFalse(MarkColor.label(key).contains("default"));
            }
        }
    }
}
