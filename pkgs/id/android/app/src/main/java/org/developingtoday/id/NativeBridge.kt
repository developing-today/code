package org.developingtoday.id

/** JNI entry points for the Iroh remote-drive session bridge. */
class NativeBridge {
    companion object {
        init {
            System.loadLibrary("id_android_remote")
        }

        /** [nativeTouch] action codes, mirrored in android_jni.rs. */
        const val TOUCH_DOWN = 0
        const val TOUCH_MOVE = 1
        const val TOUCH_UP = 2
        const val TOUCH_CANCEL = 3

        /** Returns true when [action] is one of the defined `TOUCH_*` action codes. */
        fun isValidTouchAction(action: Int): Boolean =
            action in TOUCH_DOWN..TOUCH_CANCEL

        /** Stable label for diagnostics and telemetry on [nativeTouch] action codes. */
        fun touchActionName(action: Int): String = when (action) {
            TOUCH_DOWN -> "DOWN"
            TOUCH_MOVE -> "MOVE"
            TOUCH_UP -> "UP"
            TOUCH_CANCEL -> "CANCEL"
            else -> "UNKNOWN($action)"
        }

        /** Guard for [nativeFling] inputs before crossing JNI: rejects NaN and infinities. */
        fun isFiniteFlingVelocity(vx: Double, vy: Double): Boolean =
            vx.isFinite() && vy.isFinite()

        /** Returns true when [sessionId] represents an active native session handle. */
        fun isLiveSession(sessionId: Long): Boolean = sessionId > 0L
    }

    external fun nativeStart(address: String, world: String, capability: String): Long

    external fun nativeSnapshot(sessionId: Long): String?

    external fun nativeStop(sessionId: Long)

    /** Canonically parse an ID URI; null means malformed input. */
    external fun nativeValidateIdUri(candidate: String): String?

    /**
     * Queue one raw touch sample for the live session's gesture
     * translator (#1831 slice S3d). [action] is one of the TOUCH_*
     * codes; [pointerId] is the platform's pointer id; [x] and [y]
     * are surface cells (the shell maps device pixels to cells at its
     * edge). The native side stamps the sample with its own clock.
     * Returns true when the sample was queued for a live session.
     */
    external fun nativeTouch(sessionId: Long, action: Int, pointerId: Int, x: Int, y: Int): Boolean

    /** Release-only fling: signed surface cells/second, not device pixels.
     * Native conversion clamps velocity and emits a finite FIFO pan batch.
     */
    external fun nativeFling(sessionId: Long, x: Int, y: Int, vx: Double, vy: Double): Boolean
}
