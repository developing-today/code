package today.developing.id.launchpad;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class Edges2049zTest {

    @Test
    public void clampingNormalizationAndZeroChecksHandleNegativesAndMalformedArrays() {
        assertEquals(0, Edges.clampInset(-42));
        assertEquals(18, Edges.clampInset(18));

        assertFalse(Edges.hasAnyInset(-1, 0, -5, 0));
        assertTrue(Edges.hasAnyInset(0, 0, 0, 12));
        assertFalse(Edges.hasNonZeroInsets(-1, 0, 0, 0));
        assertTrue(Edges.hasNonZeroInsets(0, 24, 0, 0));

        assertTrue(Edges.isZeroInsets(null));
        assertTrue(Edges.isZeroInsets(new int[]{1, 2}));
        assertTrue(Edges.isZeroInsets(new int[]{-4, 0, -2, 0}));
        assertFalse(Edges.isZeroInsets(new int[]{0, 1, 0, 0}));

        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.zeroInsets());
        assertArrayEquals(new int[]{0, 10, 0, 20}, Edges.normalizeInsets(new int[]{-3, 10, -1, 20}));
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.normalizeInsets(new int[]{5, 5}));
    }

    @Test
    public void combineAddSubtractAndPaddingPreserveOrderAndSaturateSafely() {
        assertArrayEquals(
                new int[]{10, 24, 8, 48},
                Edges.combineInsets(new int[]{10, 12, -5, 48}, new int[]{4, 24, 8, 16}));
        assertArrayEquals(
                new int[]{12, 20, 0, 30},
                Edges.maxInsets(12, -1, -4, 10, 5, 20, -2, 30));
        assertArrayEquals(
                new int[]{15, 34, 16, 56},
                Edges.insetPadding(5, 10, 8, 8, 10, 24, 8, 48));

        assertArrayEquals(
                new int[]{Integer.MAX_VALUE, 30, 0, 100},
                Edges.addInsets(new int[]{Integer.MAX_VALUE, 10, -5, 60}, new int[]{50, 20, -1, 40}));
        assertArrayEquals(
                new int[]{6, 0, 0, 12},
                Edges.subtractInsets(new int[]{10, 8, 4, 20}, new int[]{4, 12, 10, 8}));

        assertTrue(Edges.samePadding(new int[]{1, 2, 3, 4}, new int[]{1, 2, 3, 4}));
        assertFalse(Edges.samePadding(new int[]{1, 2, 3, 4}, new int[]{1, 2, 3, 5}));
        assertFalse(Edges.samePadding(new int[]{1, 2, 3, 4}, null));
    }

    @Test
    public void safeBoundsAndFitsWithinSafeAreaEnforceExactBoundaries() {
        assertEquals(30, Edges.horizontalInsetTotal(12, 18));
        assertEquals(64, Edges.verticalInsetTotal(24, 40));
        assertEquals(370, Edges.safeWidth(400, 12, 18));
        assertEquals(0, Edges.safeWidth(20, 12, 18));
        assertEquals(736, Edges.safeHeight(800, 24, 40));

        int[] insets = new int[]{12, 24, 18, 40};
        assertArrayEquals(new int[]{370, 736}, Edges.safeBounds(400, 800, insets));
        assertTrue(Edges.fitsWithinSafeArea(370, 736, 400, 800, insets));
        assertFalse(Edges.fitsWithinSafeArea(371, 736, 400, 800, insets));
        assertFalse(Edges.fitsWithinSafeArea(370, 737, 400, 800, insets));
        assertFalse(Edges.fitsWithinSafeArea(-1, 100, 400, 800, insets));
    }
}
