package org.developingtoday.id

/**
 * Pure, JNI-free input validation for [NativeBridge] calls.
 *
 * Kept in its own top-level object so JVM unit tests can exercise every
 * boundary check without triggering [NativeBridge]'s `System.loadLibrary`.
 */
object NativeBridgeInput {
    /** [NativeBridge.nativeTouch] action codes, mirrored in android_jni.rs. */
    const val TOUCH_DOWN = 0
    const val TOUCH_MOVE = 1
    const val TOUCH_UP = 2
    const val TOUCH_CANCEL = 3

    fun isValidSessionId(sessionId: Long): Boolean = sessionId > 0L

    fun isValidTouchAction(action: Int): Boolean = action in TOUCH_DOWN..TOUCH_CANCEL

    fun isValidTouchCoordinates(x: Int, y: Int): Boolean = x >= 0 && y >= 0

    fun isValidTouchSample(
        sessionId: Long,
        action: Int,
        pointerId: Int,
        x: Int,
        y: Int,
    ): Boolean =
        isValidSessionId(sessionId) &&
            isValidTouchAction(action) &&
            pointerId >= 0 &&
            isValidTouchCoordinates(x, y)

    fun isFiniteVelocity(vx: Double, vy: Double): Boolean = vx.isFinite() && vy.isFinite()

    fun isValidFlingSample(
        sessionId: Long,
        x: Int,
        y: Int,
        vx: Double,
        vy: Double,
    ): Boolean =
        isValidSessionId(sessionId) &&
            isValidTouchCoordinates(x, y) &&
            isFiniteVelocity(vx, vy)

    /**
     * Trim outer whitespace and reject null, blank, or control-character
     * inputs before crossing the JNI boundary.
     */
    fun normalizeIdUriCandidate(candidate: String?): String? {
        if (candidate == null) return null
        val trimmed = candidate.trim()
        if (trimmed.isEmpty()) return null
        for (ch in trimmed) {
            val code = ch.code
            if (code < 0x20 || code == 0x7F) return null
        }
        return trimmed
    }
}

/** JNI entry points for the Iroh remote-drive session bridge. */
class NativeBridge {
    companion object {
        init {
            System.loadLibrary("id_android_remote")
        }

        /** [nativeShare] kinds, mirrored in share.rs (#32141). */
        const val SHARE_WATCH = 0
        const val SHARE_PLAY = 1
        const val SHARE_PLAY_AND_CHAT = 2

        /** [nativeTouch] action codes, mirrored in android_jni.rs. */
        const val TOUCH_DOWN = NativeBridgeInput.TOUCH_DOWN
        const val TOUCH_MOVE = NativeBridgeInput.TOUCH_MOVE
        const val TOUCH_UP = NativeBridgeInput.TOUCH_UP
        const val TOUCH_CANCEL = NativeBridgeInput.TOUCH_CANCEL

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

        // `nativeKey` codes, mirrored by `RemoteKey::from_code` (#29615).
        const val KEY_ENTER = 0
        const val KEY_BACKSPACE = 1
        const val KEY_TAB = 2
        const val KEY_ESCAPE = 3
        const val KEY_UP = 4
        const val KEY_DOWN = 5
        const val KEY_RIGHT = 6
        const val KEY_LEFT = 7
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

    /** Send typed text as one `paste` frame; false when refused (the snapshot notice says why). */
    external fun nativeText(sessionId: Long, text: String): Boolean

    /** Send one `KEY_*` key as terminal input bytes. */
    external fun nativeKey(sessionId: Long, key: Int): Boolean

    /**
     * Answer the presented form (#29878) with the action [actionId] and
     * [valuesJson], a JSON object of field id to answer. The answer is
     * checked against the form before it is queued; false when refused
     * (the snapshot notice says why).
     */
    external fun nativeFormResult(sessionId: Long, actionId: String, valuesJson: String): Boolean

    /** Send one chat line to the joined world (#30232); false when refused (the snapshot notice says why). */
    external fun nativeChat(sessionId: Long, text: String): Boolean

    /**
     * Ask the joined world for a page of its records (#30665): keys starting
     * with [prefix], after the cursor [after] (blank for none). The reply
     * lands in the snapshot's `records`; false when refused (the notice says why).
     */
    external fun nativeRecords(sessionId: Long, prefix: String, after: String): Boolean

    /**
     * List the joined world's public documents (#30953): names starting with
     * [prefix], after the cursor [after] (blank for none). The reply lands in
     * the snapshot's `documents`; false when refused (the notice says why).
     */
    external fun nativeDocuments(sessionId: Long, prefix: String, after: String): Boolean

    /**
     * Open one of the joined world's documents by [name] (#30953). The reply
     * lands in the snapshot's `document`; a refusal in its `notice`.
     */
    external fun nativeDocument(sessionId: Long, name: String): Boolean

    /**
     * Let the joined world nudge the phone with client.notify re-sync hints, or
     * stop it (#31492). Off until turned on; hints carry no world content and
     * are shown only while the app is open.
     */
    external fun nativeSetNotify(sessionId: Long, allowed: Boolean): Boolean

    /**
     * Let the joined world read files from the folder the user picked, or
     * stop it (#32203). The bridge then offers or withdraws client.file.read;
     * an open read shows in the snapshot's `file_read` as a nonce and names.
     */
    external fun nativeSetFileRead(sessionId: Long, allowed: Boolean): Boolean

    /**
     * Answer the world's open read (#32203): the file's bytes, or null bytes
     * and the refusal met in the folder (file_read_not_found,
     * file_read_not_a_file, file_read_io, result_too_large).
     */
    external fun nativeFileReply(sessionId: Long, nonce: String, bytes: ByteArray?, refusal: String?): Boolean

    /**
     * Put a small file the user picked into the joined world's blob store
     * (#32029): at most 4096 bytes, hashed and sent as one blob_put. The
     * receipt lands in the snapshot's `blob`; false when refused (the notice
     * says why).
     */
    external fun nativePutBlob(sessionId: Long, bytes: ByteArray): Boolean

    /**
     * Share the joined world with a friend (#32141): mint a narrower capability
     * from the session's own, of [kind] ([SHARE_WATCH], [SHARE_PLAY] or
     * [SHARE_PLAY_AND_CHAT]), named [name], lasting [hours]. It lands in the
     * snapshot's `shared`; false when refused (the notice says why).
     */
    external fun nativeShare(sessionId: Long, kind: Int, name: String, hours: Int): Boolean

    /**
     * Read the public world directory of the host at [address] (#32081): world
     * names, open state and presence, with no capability and without opening a
     * world. Returns the read's id for [nativeDirectoryResult], 0 when it could
     * not start.
     */
    external fun nativeDirectory(address: String): Long

    /**
     * Where directory read [readId] stands, as JSON: status `reading`, `done`
     * with its `directory`, or `error` with its `error`. A finished read is
     * returned once.
     */
    external fun nativeDirectoryResult(readId: Long): String

    /** Tell the host the surface's cell grid, measured in pixels. */
    external fun nativeResize(
        sessionId: Long,
        widthPx: Double,
        heightPx: Double,
        cellWidthPx: Double,
        cellHeightPx: Double,
    ): Boolean
    /** Guarded wrapper around [nativeSnapshot] that skips non-positive session IDs. */
    fun safeSnapshot(sessionId: Long): String? =
        if (NativeBridgeInput.isValidSessionId(sessionId)) nativeSnapshot(sessionId) else null

    /** Guarded wrapper around [nativeStop] that skips non-positive session IDs. */
    fun safeStop(sessionId: Long) {
        if (NativeBridgeInput.isValidSessionId(sessionId)) {
            nativeStop(sessionId)
        }
    }

    /** Guarded wrapper around [nativeValidateIdUri] that rejects blank/control inputs. */
    fun safeValidateIdUri(candidate: String?): String? {
        val normalized = NativeBridgeInput.normalizeIdUriCandidate(candidate) ?: return null
        return nativeValidateIdUri(normalized)
    }

    /** Guarded wrapper around [nativeTouch] that validates session, action, pointer, and cells. */
    fun safeTouch(sessionId: Long, action: Int, pointerId: Int, x: Int, y: Int): Boolean {
        if (!NativeBridgeInput.isValidTouchSample(sessionId, action, pointerId, x, y)) {
            return false
        }
        return nativeTouch(sessionId, action, pointerId, x, y)
    }

    /** Guarded wrapper around [nativeFling] that rejects non-finite velocities and bad inputs. */
    fun safeFling(sessionId: Long, x: Int, y: Int, vx: Double, vy: Double): Boolean {
        if (!NativeBridgeInput.isValidFlingSample(sessionId, x, y, vx, vy)) {
            return false
        }
        return nativeFling(sessionId, x, y, vx, vy)
    }
}
