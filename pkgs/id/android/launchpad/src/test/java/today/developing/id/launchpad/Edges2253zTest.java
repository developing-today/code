package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public class Edges2253zTest {
    @Test public void normalizeAndZeroInsetChecksHandleNullShortAndNegativeArrays() {
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.zeroInsets());
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.normalizeInsets(null));
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.normalizeInsets(new int[]{1, 2}));
        assertArrayEquals(new int[]{0, 12, 0, 24}, Edges.normalizeInsets(new int[]{-5, 12, -1, 24}));

        assertTrue(Edges.isZeroInsets(null));
        assertTrue(Edges.isZeroInsets(new int[]{5, 5}));
        assertTrue(Edges.isZeroInsets(new int[]{-1, 0, -9, 0}));
        assertFalse(Edges.isZeroInsets(new int[]{0, 0, 1, 0}));
        assertFalse(Edges.hasAnyInset(-1, 0, -2, 0));
        assertTrue(Edges.hasAnyInset(0, 0, 0, 1));
    }

    @Test public void addInsetsSaturatesAtMaxIntAndSubtractInsetsFloorsAtZero() {
        int[] added = Edges.addInsets(
                new int[]{Integer.MAX_VALUE - 5, -10, 100, Integer.MAX_VALUE},
                new int[]{20, 15, -4, Integer.MAX_VALUE});
        assertArrayEquals(new int[]{Integer.MAX_VALUE, 15, 100, Integer.MAX_VALUE}, added);

        int[] sub = Edges.subtractInsets(new int[]{10, 20, -5, 30}, new int[]{15, 8, 2, 30});
        assertArrayEquals(new int[]{0, 12, 0, 0}, sub);
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.subtractInsets(null, new int[]{5, 5, 5, 5}));
    }

    @Test public void combineAndMaxInsetsSelectComponentwiseMaxima() {
        assertArrayEquals(
                new int[]{8, 24, 16, 48},
                Edges.combineInsets(new int[]{8, -4, 16, 12}, new int[]{2, 24, -1, 48}));
        assertArrayEquals(
                new int[]{0, 10, 0, 20},
                Edges.maxInsets(-3, 10, -1, 5, -2, 4, -5, 20));
    }

    @Test public void safeBoundsAndFitsWithinSafeAreaEnforceBoundaries() {
        int[] insets = new int[]{20, 48, 30, 64};
        assertEquals(50, Edges.horizontalInsetTotal(20, 30));
        assertEquals(112, Edges.verticalInsetTotal(48, 64));
        assertArrayEquals(new int[]{950, 1888}, Edges.safeBounds(1000, 2000, insets));

        assertTrue(Edges.fitsWithinSafeArea(950, 1888, 1000, 2000, insets));
        assertFalse(Edges.fitsWithinSafeArea(951, 1888, 1000, 2000, insets));
        assertFalse(Edges.fitsWithinSafeArea(950, 1889, 1000, 2000, insets));
        assertFalse(Edges.fitsWithinSafeArea(-1, 10, 1000, 2000, insets));
        assertFalse(Edges.fitsWithinSafeArea(10, -1, 1000, 2000, insets));

        // Insets exceeding total dimensions clamp safe bounds to zero.
        assertArrayEquals(new int[]{0, 0}, Edges.safeBounds(40, 80, insets));
        assertTrue(Edges.fitsWithinSafeArea(0, 0, 40, 80, insets));
        assertFalse(Edges.fitsWithinSafeArea(1, 0, 40, 80, insets));
    }

    @Test public void samePaddingAndInsetPaddingPreserveBasePadding() {
        int[] base = new int[]{4, 8, 12, 16};
        assertTrue(Edges.samePadding(base, base));
        assertTrue(Edges.samePadding(base, new int[]{4, 8, 12, 16}));
        assertFalse(Edges.samePadding(base, new int[]{4, 8, 12, 17}));
        assertFalse(Edges.samePadding(base, null));
        assertFalse(Edges.samePadding(base, new int[]{4, 8}));

        assertArrayEquals(
                new int[]{14, 8, 22, 46},
                Edges.insetPadding(4, 8, 12, 16, 10, -5, 10, 30));
    }
}
