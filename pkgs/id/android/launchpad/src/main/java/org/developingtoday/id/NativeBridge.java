package org.developingtoday.id;

/**
 * JNI entry points for the Rust {@code id-android-remote} Iroh client library.
 * Package and method signatures match {@code pkgs/id/crates/id-android-remote/src/android_jni.rs}.
 * Loading is guarded so Launchpad falls back cleanly to the relay transport when the native
 * library is not bundled in a build.
 */
public final class NativeBridge {
    /** Touch action codes mirrored from {@code android_jni.rs}. */
    public static final int TOUCH_DOWN = 0;
    public static final int TOUCH_MOVE = 1;
    public static final int TOUCH_UP = 2;
    public static final int TOUCH_CANCEL = 3;

    /** Key codes mirrored from {@code RemoteKey::from_code} (#29615). */
    public static final int KEY_ENTER = 0;
    public static final int KEY_BACKSPACE = 1;
    public static final int KEY_TAB = 2;
    public static final int KEY_ESCAPE = 3;
    public static final int KEY_UP = 4;
    public static final int KEY_DOWN = 5;
    public static final int KEY_RIGHT = 6;
    public static final int KEY_LEFT = 7;

    private static final boolean LOADED;

    static {
        boolean loaded = false;
        try {
            System.loadLibrary("id_android_remote");
            loaded = true;
        } catch (UnsatisfiedLinkError | SecurityException ignored) {
            loaded = false;
        }
        LOADED = loaded;
    }

    public static boolean isAvailable() {
        return LOADED;
    }

    public native long nativeStart(String address, String world, String capability);

    public native String nativeSnapshot(long sessionId);

    public native void nativeStop(long sessionId);

    public native String nativeValidateIdUri(String candidate);

    public native boolean nativeTouch(long sessionId, int action, int pointerId, int x, int y);

    public native boolean nativeFling(long sessionId, int x, int y, double vx, double vy);

    public native boolean nativeText(long sessionId, String text);

    public native boolean nativeKey(long sessionId, int key);

    public native boolean nativeResize(
            long sessionId,
            double widthPx,
            double heightPx,
            double cellWidthPx,
            double cellHeightPx);
}
