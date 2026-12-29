package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class Edges0544zTest {
    @Test
    public void clampNormalizeAndZeroInsetPredicatesHandleMalformedInputs() {
        assertEquals(0, Edges.clampInset(-15));
        assertEquals(0, Edges.clampInset(0));
        assertEquals(24, Edges.clampInset(24));

        assertFalse(Edges.hasAnyInset(-1, 0, -4, 0));
        assertTrue(Edges.hasAnyInset(0, 0, 1, 0));
        assertFalse(Edges.hasNonZeroInsets(-2, 0, 0, -5));
        assertTrue(Edges.hasNonZeroInsets(0, 3, 0, 0));

        assertTrue(Edges.isZeroInsets(null));
        assertTrue(Edges.isZeroInsets(new int[]{1, 2, 3}));
        assertTrue(Edges.isZeroInsets(new int[]{-1, 0, -2, 0}));
        assertFalse(Edges.isZeroInsets(new int[]{0, 0, 0, 1}));

        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.zeroInsets());
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.normalizeInsets(null));
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.normalizeInsets(new int[]{5, 5}));
        assertArrayEquals(new int[]{0, 12, 0, 34}, Edges.normalizeInsets(new int[]{-3, 12, -8, 34}));
    }

    @Test
    public void combineMaxSubtractAndSaturatingAddPreserveNonNegativeBounds() {
        assertArrayEquals(new int[]{10, 20, 15, 30},
                Edges.combineInsets(new int[]{10, -5, 15, 0}, new int[]{4, 20, 8, 30}));
        assertArrayEquals(new int[]{5, 6, 7, 8},
                Edges.combineInsets(null, new int[]{5, 6, 7, 8}));

        assertArrayEquals(new int[]{0, 9, 4, 12},
                Edges.maxInsets(-2, 9, 4, 1, -5, 3, -1, 12));

        assertArrayEquals(new int[]{6, 0, 10, 0},
                Edges.subtractInsets(new int[]{10, 5, 12, -3}, new int[]{4, 9, 2, 1}));
        assertArrayEquals(new int[]{0, 0, 0, 0},
                Edges.subtractInsets(null, new int[]{1, 2, 3, 4}));

        assertArrayEquals(new int[]{Integer.MAX_VALUE, 15, 0, Integer.MAX_VALUE},
                Edges.addInsets(
                        new int[]{Integer.MAX_VALUE - 5, 10, -2, Integer.MAX_VALUE},
                        new int[]{20, 5, -4, 1}));
    }

    @Test
    public void paddingComparisonAndInsetPaddingKeepBaseValuesIntact() {
        int[] pad = new int[]{4, 8, 12, 16};
        assertTrue(Edges.samePadding(pad, pad));
        assertTrue(Edges.samePadding(pad, new int[]{4, 8, 12, 16}));
        assertFalse(Edges.samePadding(pad, new int[]{4, 8, 12, 17}));
        assertFalse(Edges.samePadding(pad, null));
        assertFalse(Edges.samePadding(pad, new int[]{4, 8}));

        assertArrayEquals(new int[]{14, 8, 22, 16},
                Edges.insetPadding(4, 8, 12, 16, 10, -5, 10, 0));
    }

    @Test
    public void safeBoundsAndFitsWithinSafeAreaEnforceExactLimits() {
        assertEquals(30, Edges.horizontalInsetTotal(12, 18));
        assertEquals(18, Edges.horizontalInsetTotal(-5, 18));
        assertEquals(44, Edges.verticalInsetTotal(20, 24));
        assertEquals(0, Edges.safeWidth(20, 12, 18));
        assertEquals(70, Edges.safeWidth(100, 12, 18));
        assertEquals(56, Edges.safeHeight(100, 20, 24));

        int[] insets = new int[]{10, 20, 30, 40};
        assertArrayEquals(new int[]{360, 740}, Edges.safeBounds(400, 800, insets));
        assertTrue(Edges.fitsWithinSafeArea(360, 740, 400, 800, insets));
        assertFalse(Edges.fitsWithinSafeArea(361, 740, 400, 800, insets));
        assertFalse(Edges.fitsWithinSafeArea(360, 741, 400, 800, insets));
        assertFalse(Edges.fitsWithinSafeArea(-1, 10, 400, 800, insets));
        assertFalse(Edges.fitsWithinSafeArea(10, -1, 400, 800, insets));
    }
}
