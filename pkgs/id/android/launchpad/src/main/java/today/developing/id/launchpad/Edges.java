package today.developing.id.launchpad;

import android.graphics.Insets;
import android.os.Build;
import android.view.View;
import android.view.WindowInsets;

final class Edges {
    private Edges() {}

    // Insets supplied by WindowInsets are already the union of the requested types.
    // Keep left/top/right/bottom order and always start from the original padding.
    static int[] insetPadding(int left, int top, int right, int bottom,
            int insetLeft, int insetTop, int insetRight, int insetBottom) {
        return new int[]{
                left + Math.max(0, insetLeft),
                top + Math.max(0, insetTop),
                right + Math.max(0, insetRight),
                bottom + Math.max(0, insetBottom)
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
            v.setPadding(padding[0], padding[1], padding[2], padding[3]);
            return window;
        });
        root.requestApplyInsets();
    }
}
