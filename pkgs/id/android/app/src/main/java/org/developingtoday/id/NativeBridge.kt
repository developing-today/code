package org.developingtoday.id

/** JNI entry points for the Iroh remote-drive session bridge. */
class NativeBridge {
    companion object {
        init {
            System.loadLibrary("id_android_remote")
        }
    }

    external fun nativeStart(address: String, world: String, capability: String): Long

    external fun nativeSnapshot(sessionId: Long): String?

    external fun nativeStop(sessionId: Long)

    /**
     * Queue one tap for relay through the live session. [x] and [y]
     * are surface cells (the shell maps device pixels to cells at
     * its edge); [heldDurationMs] is the measured hold time the
     * release frame's click classification derives from. Returns
     * true when the tap was queued for a live session.
     */
    external fun nativeTap(sessionId: Long, x: Int, y: Int, heldDurationMs: Long): Boolean
}
