package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;

public final class EdgesTest {
    @Test public void zeroInsetsKeepOriginalPadding() {
        assertArrayEquals(new int[]{2, 3, 5, 7},
                Edges.insetPadding(2, 3, 5, 7, 0, 0, 0, 0));
    }

    @Test public void systemBarsAddTopAndBottom() {
        assertArrayEquals(new int[]{2, 27, 5, 31},
                Edges.insetPadding(2, 3, 5, 7, 0, 24, 0, 24));
    }

    @Test public void cutoutUnionPreservesAsymmetricSplitWindowInsets() {
        assertArrayEquals(new int[]{18, 35, 13, 19},
                Edges.insetPadding(2, 3, 5, 7, 16, 32, 8, 12));
    }

    @Test public void imeUnionIsAppliedOnceFromBasePadding() {
        // Framework already combines the navigation bar and IME bottom insets.
        // Applying the next layout from the same base must remove the IME padding.
        assertArrayEquals(new int[]{2, 27, 5, 247},
                Edges.insetPadding(2, 3, 5, 7, 0, 24, 0, 240));
        assertArrayEquals(new int[]{2, 27, 5, 31},
                Edges.insetPadding(2, 3, 5, 7, 0, 24, 0, 24));
    }

    @Test public void negativeInsetsClampToZeroWithoutShrinkingBasePadding() {
        assertArrayEquals(new int[]{2, 3, 5, 7},
                Edges.insetPadding(2, 3, 5, 7, -8, -16, -4, -12));
        assertArrayEquals(new int[]{12, 3, 5, 27},
                Edges.insetPadding(2, 3, 5, 7, 10, -5, -1, 20));
    }

    @Test public void insetTotalsAndMaxMergeClampNegativesToZero() {
        assertEquals(false, Edges.hasNonZeroInsets(0, 0, 0, 0));
        assertEquals(false, Edges.hasNonZeroInsets(-2, -4, 0, -1));
        assertEquals(true, Edges.hasNonZeroInsets(0, 24, 0, 0));
        assertEquals(24, Edges.horizontalInsetTotal(16, 8));
        assertEquals(16, Edges.horizontalInsetTotal(16, -5));
        assertEquals(264, Edges.verticalInsetTotal(24, 240));
        assertEquals(0, Edges.verticalInsetTotal(-3, -7));
        assertArrayEquals(new int[]{16, 32, 8, 240},
                Edges.maxInsets(16, 24, -4, 24, 0, 32, 8, 240));
        assertArrayEquals(new int[]{0, 0, 0, 0},
                Edges.maxInsets(-1, -2, -3, -4, -5, -6, -7, -8));
    }
}
