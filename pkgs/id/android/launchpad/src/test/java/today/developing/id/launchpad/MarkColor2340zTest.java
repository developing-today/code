package today.developing.id.launchpad;

import java.util.HashSet;
import java.util.Set;
import org.junit.Test;
import static org.junit.Assert.*;

/**
 * Edge-case and boundary regression tests for MarkColor persistence,
 * validation, label fallback, equality contracts, and null-safe Context helpers.
 */
public class MarkColor2340zTest {
    @Test
    public void constantsAndIsValidEnforceExactLowercaseAllowlist() {
        assertEquals("id_launchpad_mark_color", MarkColor.STORE_NAME);
        assertEquals("id.launchpad.mark-color.v1", MarkColor.KEY_JSON);
        assertEquals(512, MarkColor.LIMIT);

        for (String key : MarkColor.ALL) {
            assertTrue(MarkColor.isValid(key));
            assertFalse(MarkColor.isValid(key.toUpperCase()));
            assertFalse(MarkColor.isValid(" " + key));
            assertFalse(MarkColor.isValid(key + " "));
        }
        assertFalse(MarkColor.isValid(null));
        assertFalse(MarkColor.isValid(""));
        assertFalse(MarkColor.isValid("blue"));
        assertNull(MarkColor.of(null));
        assertNull(MarkColor.of("GREEN"));
        assertNull(MarkColor.of(""));
    }

    @Test
    public void decodeRespectsExactLimitWhitespaceAndExtraFields() {
        String base = "{\"mark\":\"cyan\"}";
        int padExact = MarkColor.LIMIT - base.length();
        String atLimit = base + " ".repeat(padExact);
        assertEquals(MarkColor.LIMIT, atLimit.length());
        assertEquals(MarkColor.of(MarkColor.CYAN), MarkColor.decode(atLimit));

        String overLimit = "{\"mark\":\"cyan\",\"pad\":\"" + "a".repeat(MarkColor.LIMIT) + "\"}";
        assertTrue(overLimit.trim().length() > MarkColor.LIMIT);
        assertNull(MarkColor.decode(overLimit));
        assertEquals(MarkColor.DEFAULT, MarkColor.decodeOrDefault(overLimit));

        assertEquals(MarkColor.of(MarkColor.ORANGE), MarkColor.decode("  \n{\"mark\":\"orange\",\"v\":2}\t "));
        assertNull(MarkColor.decode("   "));
        assertNull(MarkColor.decode("  null  "));
        assertNull(MarkColor.decode("[]"));
        assertNull(MarkColor.decode("{\"mark\":null}"));
        assertNull(MarkColor.decode("{\"mark\":true}"));
        assertNull(MarkColor.decode("{\"mark\":[\"green\"]}"));
        assertNull(MarkColor.decode("{\"mark\":{\"color\":\"green\"}}"));
    }

    @Test
    public void encodeRoundTripIsCanonicalAndIdempotent() {
        for (String key : MarkColor.ALL) {
            MarkColor first = MarkColor.of(key);
            assertNotNull(first);
            String encoded = first.encode();
            assertEquals("{\"mark\":\"" + key + "\"}", encoded);
            MarkColor decoded = MarkColor.decode(encoded);
            assertEquals(first, decoded);
            assertEquals(encoded, decoded.encode());
        }
    }

    @Test
    public void labelReturnsKnownLabelsAndEchoesUnknownKeys() {
        assertEquals("Green (default)", MarkColor.label(MarkColor.GREEN));
        assertEquals("Cyan", MarkColor.label(MarkColor.CYAN));
        assertEquals("Orange", MarkColor.label(MarkColor.ORANGE));
        assertEquals("Purple", MarkColor.label(MarkColor.PURPLE));
        assertEquals("Red", MarkColor.label(MarkColor.RED));
        assertEquals("Yellow", MarkColor.label(MarkColor.YELLOW));
        assertEquals("Pink", MarkColor.label(MarkColor.PINK));
        assertEquals("White", MarkColor.label(MarkColor.WHITE));
        assertEquals("indigo", MarkColor.label("indigo"));
        assertEquals("", MarkColor.label(""));
    }

    @Test
    public void equalityHashCodeToStringAndNullContextGuards() {
        Set<MarkColor> distinct = new HashSet<>();
        for (String key : MarkColor.ALL) {
            MarkColor a = MarkColor.of(key);
            MarkColor b = MarkColor.of(key);
            assertNotNull(a);
            assertEquals(a, a);
            assertEquals(a, b);
            assertEquals(b, a);
            assertEquals(a.hashCode(), b.hashCode());
            assertEquals("MarkColor{" + key + "}", a.toString());
            assertNotEquals(a, null);
            assertNotEquals(a, key);
            assertTrue(distinct.add(a));
        }
        assertEquals(8, distinct.size());
        assertEquals(MarkColor.DEFAULT, MarkColor.of(MarkColor.GREEN));
        assertNotEquals(MarkColor.of(MarkColor.GREEN), MarkColor.of(MarkColor.CYAN));

        assertEquals(MarkColor.DEFAULT, MarkColor.load(null));
        MarkColor.save(null, MarkColor.of(MarkColor.PINK));
        MarkColor.save(null, null);
    }
}
