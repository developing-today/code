package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertArrayEquals;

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
}
