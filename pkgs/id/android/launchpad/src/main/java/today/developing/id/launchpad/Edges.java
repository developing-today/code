package today.developing.id.launchpad;

import android.graphics.Insets;
import android.os.Build;
import android.view.View;
import android.view.WindowInsets;

final class Edges {
    private Edges() {}

    // Insets supplied by WindowInsets are already the union of the requested types.
    // Keep left/top/right/bottom order, clamp negative insets to zero, and always
    // start from the original padding.
    static int[] insetPadding(int left, int top, int right, int bottom,
            int insetLeft, int insetTop, int insetRight, int insetBottom) {
        return new int[]{
            left + Math.max(0, insetLeft),
            top + Math.max(0, insetTop),
            right + Math.max(0, insetRight),
            bottom + Math.max(0, insetBottom),
        };
    }

    static boolean hasInsets(int insetLeft, int insetTop, int insetRight, int insetBottom) {
        return insetLeft > 0 || insetTop > 0 || insetRight > 0 || insetBottom > 0;
    }

    static void apply(View root) {
        if (root == null || Build.VERSION.SDK_INT < 35) return;
        int left = root.getPaddingLeft(), top = root.getPaddingTop();
        int right = root.getPaddingRight(), bottom = root.getPaddingBottom();
        root.setOnApplyWindowInsetsListener((v, window) -> {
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
