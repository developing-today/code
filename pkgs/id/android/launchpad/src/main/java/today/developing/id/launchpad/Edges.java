package today.developing.id.launchpad;

import android.graphics.Insets;
import android.os.Build;
import android.view.View;
import android.view.WindowInsets;

final class Edges {
    private Edges() {}

    static int clampInset(int inset) {
        return Math.max(0, inset);
    }

    static boolean hasAnyInset(int insetLeft, int insetTop, int insetRight, int insetBottom) {
        return clampInset(insetLeft) > 0
                || clampInset(insetTop) > 0
                || clampInset(insetRight) > 0
                || clampInset(insetBottom) > 0;
    }

    static int[] combineInsets(int[] first, int[] second) {
        int[] a = (first != null && first.length == 4) ? first : new int[4];
        int[] b = (second != null && second.length == 4) ? second : new int[4];
        return new int[]{
                Math.max(clampInset(a[0]), clampInset(b[0])),
                Math.max(clampInset(a[1]), clampInset(b[1])),
                Math.max(clampInset(a[2]), clampInset(b[2])),
                Math.max(clampInset(a[3]), clampInset(b[3]))
        };
    }

    static boolean samePadding(int[] a, int[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != 4 || b.length != 4) return false;
        return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3];
    }

    // Insets supplied by WindowInsets are already the union of the requested types.
    // Keep left/top/right/bottom order and always start from the original padding.
    static int[] insetPadding(int left, int top, int right, int bottom,
            int insetLeft, int insetTop, int insetRight, int insetBottom) {
        return new int[]{
                left + clampInset(insetLeft),
                top + clampInset(insetTop),
                right + clampInset(insetRight),
                bottom + clampInset(insetBottom)
        };
    }

    static boolean hasNonZeroInsets(int insetLeft, int insetTop, int insetRight, int insetBottom) {
        return insetLeft > 0 || insetTop > 0 || insetRight > 0 || insetBottom > 0;
    }

    static int horizontalInsetTotal(int insetLeft, int insetRight) {
        return Math.max(0, insetLeft) + Math.max(0, insetRight);
    }

    static int verticalInsetTotal(int insetTop, int insetBottom) {
        return Math.max(0, insetTop) + Math.max(0, insetBottom);
    }

    static int[] maxInsets(int leftA, int topA, int rightA, int bottomA,
            int leftB, int topB, int rightB, int bottomB) {
        return new int[]{
                Math.max(0, Math.max(leftA, leftB)),
                Math.max(0, Math.max(topA, topB)),
                Math.max(0, Math.max(rightA, rightB)),
                Math.max(0, Math.max(bottomA, bottomB))
        };
    }

    static int safeWidth(int totalWidth, int insetLeft, int insetRight) {
        return Math.max(0, totalWidth - horizontalInsetTotal(insetLeft, insetRight));
    }

    static int safeHeight(int totalHeight, int insetTop, int insetBottom) {
        return Math.max(0, totalHeight - verticalInsetTotal(insetTop, insetBottom));
    }

    static int[] subtractInsets(int[] outer, int[] consumed) {
        int[] a = (outer != null && outer.length == 4) ? outer : new int[4];
        int[] b = (consumed != null && consumed.length == 4) ? consumed : new int[4];
        return new int[]{
                Math.max(0, clampInset(a[0]) - clampInset(b[0])),
                Math.max(0, clampInset(a[1]) - clampInset(b[1])),
                Math.max(0, clampInset(a[2]) - clampInset(b[2])),
                Math.max(0, clampInset(a[3]) - clampInset(b[3]))
        };
    }

    static boolean isZeroInsets(int[] insets) {
        if (insets == null || insets.length != 4) return true;
        return !hasAnyInset(insets[0], insets[1], insets[2], insets[3]);
    }

    static int[] zeroInsets() {
        return new int[]{0, 0, 0, 0};
    }

    static int[] normalizeInsets(int[] insets) {
        if (insets == null || insets.length != 4) return zeroInsets();
        return new int[]{
                clampInset(insets[0]),
                clampInset(insets[1]),
                clampInset(insets[2]),
                clampInset(insets[3])
        };
    }

    static int[] addInsets(int[] first, int[] second) {
        int[] a = normalizeInsets(first);
        int[] b = normalizeInsets(second);
        return new int[]{
                (int) Math.min(Integer.MAX_VALUE, (long) a[0] + b[0]),
                (int) Math.min(Integer.MAX_VALUE, (long) a[1] + b[1]),
                (int) Math.min(Integer.MAX_VALUE, (long) a[2] + b[2]),
                (int) Math.min(Integer.MAX_VALUE, (long) a[3] + b[3])
        };
    }

    static int[] safeBounds(int totalWidth, int totalHeight, int[] insets) {
        int[] n = normalizeInsets(insets);
        return new int[]{
                safeWidth(totalWidth, n[0], n[2]),
                safeHeight(totalHeight, n[1], n[3])
        };
    }

    static boolean fitsWithinSafeArea(int contentWidth, int contentHeight,
            int totalWidth, int totalHeight, int[] insets) {
        if (contentWidth < 0 || contentHeight < 0) return false;
        int[] bounds = safeBounds(totalWidth, totalHeight, insets);
        return contentWidth <= bounds[0] && contentHeight <= bounds[1];
    }

    static void apply(View root) {
        if (root == null || Build.VERSION.SDK_INT < 35) return;
        int left = root.getPaddingLeft(), top = root.getPaddingTop();
        int right = root.getPaddingRight(), bottom = root.getPaddingBottom();
        root.setOnApplyWindowInsetsListener((v, window) -> {
            if (window == null) return null;
            Insets bars = window.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            int[] padding = insetPadding(left, top, right, bottom,
                    bars.left, bars.top, bars.right, bars.bottom);
            int[] current = new int[]{
                    v.getPaddingLeft(), v.getPaddingTop(),
                    v.getPaddingRight(), v.getPaddingBottom()
            };
            if (!samePadding(current, padding)) {
                v.setPadding(padding[0], padding[1], padding[2], padding[3]);
            }
            return window;
        });
        root.requestApplyInsets();
    }
}
