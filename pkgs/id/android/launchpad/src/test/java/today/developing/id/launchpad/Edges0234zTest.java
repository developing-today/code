package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

/** Edge-case tests for {@link Edges} inset arithmetic and normalization (Refs #25105). */
public final class Edges0234zTest {

    @Test public void combineSubtractAndNormalizeHandleNullMalformedAndNegativeArrays() {
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.zeroInsets());
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.normalizeInsets(null));
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.normalizeInsets(new int[]{1, 2}));
        assertArrayEquals(new int[]{0, 12, 0, 24}, Edges.normalizeInsets(new int[]{-5, 12, -1, 24}));

        assertTrue(Edges.isZeroInsets(null));
        assertTrue(Edges.isZeroInsets(new int[]{1, 2}));
        assertTrue(Edges.isZeroInsets(new int[]{-3, 0, -1, 0}));
        assertFalse(Edges.isZeroInsets(new int[]{0, 0, 1, 0}));

        assertArrayEquals(
                new int[]{10, 24, 8, 30},
                Edges.combineInsets(new int[]{10, -4, 8, 12}, new int[]{-2, 24, 4, 30})
        );
        assertArrayEquals(
                new int[]{6, 0, 0, 14},
                Edges.subtractInsets(new int[]{10, 8, -1, 20}, new int[]{4, 15, 2, 6})
        );
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.subtractInsets(null, new int[]{5, 5, 5, 5}));
    }

    @Test public void safeDimensionsAndSamePaddingRespectClampingAndBounds() {
        assertEquals(360, Edges.safeWidth(400, 16, 24));
        assertEquals(0, Edges.safeWidth(20, 16, 24));
        assertEquals(400, Edges.safeWidth(400, -10, -20));

        assertEquals(700, Edges.safeHeight(800, 40, 60));
        assertEquals(0, Edges.safeHeight(50, 40, 60));
        assertEquals(800, Edges.safeHeight(800, -10, -5));

        int[] p = new int[]{1, 2, 3, 4};
        assertTrue(Edges.samePadding(p, p));
        assertTrue(Edges.samePadding(p, new int[]{1, 2, 3, 4}));
        assertFalse(Edges.samePadding(p, new int[]{1, 2, 3, 5}));
        assertFalse(Edges.samePadding(p, null));
        assertFalse(Edges.samePadding(new int[]{1, 2}, new int[]{1, 2}));
    }
}
