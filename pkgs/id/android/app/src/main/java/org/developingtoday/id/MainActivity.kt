package org.developingtoday.id

import android.app.Activity
import android.graphics.Typeface
import android.os.Bundle
import android.os.Handler
import android.os.SystemClock
import android.os.Looper
import android.text.InputType
import android.util.Log
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONObject

/** Native shell for an explicit, foreground-only remote-drive session. */
class MainActivity : Activity() {
    private val mainHandler = Handler(Looper.getMainLooper())
    private var bridge: NativeBridge? = null
    private var activeSession: Long? = null
    private var poller: Runnable? = null
    private var statusView: TextView? = null
    private var surfaceView: TextView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val status = TextView(this).apply {
            text = "Not connected"
            textSize = 18f
            gravity = Gravity.CENTER
        }
        val surface = TextView(this).apply {
            text = "Remote app surface\n\nConnect to a live app to view its screen."
            textSize = 16f
            // A host view is a grid of cells: a monospace face anchored
            // at the top-left keeps each column and row at a fixed
            // place, so the cell under a finger is the cell the app drew.
            typeface = Typeface.MONOSPACE
            gravity = Gravity.TOP or Gravity.START
            setBackgroundColor(0xffeeeeee.toInt())
        }
        statusView = status
        surfaceView = surface
        // Tap relay (#1831 slice S3c): a tap on the live surface is
        // mapped from device pixels to the surface cell under the
        // finger — the text layout's line is the row and the
        // character offset within the line is the column — and
        // queued to the native session with its measured hold time.
        var downAtMs = 0L
        surface.setOnTouchListener { view, event ->
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downAtMs = SystemClock.uptimeMillis()
                    true
                }
                MotionEvent.ACTION_UP -> {
                    val sessionId = activeSession
                    val native = bridge
                    val layout = (view as TextView).layout
                    if (sessionId != null && native != null && layout != null) {
                        val line = layout.getLineForVertical(event.y.toInt())
                        val offset = layout.getOffsetForHorizontal(line, event.x)
                        val col = offset - layout.getLineStart(line)
                        val heldMs = (SystemClock.uptimeMillis() - downAtMs).coerceAtLeast(0)
                        native.nativeTap(sessionId, col, line, heldMs)
                        // The relay time and the time a new view is first
                        // shown (below) give the tap-to-view latency.
                        Log.i(LOG_TAG, "tap relayed col=$col line=$line heldMs=$heldMs uptimeMs=${SystemClock.uptimeMillis()}")
                    }
                    true
                }
                else -> false
            }
        }
        val address = EditText(this).apply {
            hint = "Node ID, node-ID@IP:port, or Iroh EndpointAddr JSON"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            setSingleLine(true)
            contentDescription = "World host address"
        }
        val world = EditText(this).apply {
            hint = "World name (optional)"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            setSingleLine(true)
            contentDescription = "World name"
        }
        val capability = EditText(this).apply {
            hint = "Join capability"
            setSingleLine(true)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            isSaveEnabled = false
            contentDescription = "World join capability"
        }
        val connect = Button(this).apply {
            text = "Connect"
            setOnClickListener {
                startConnection(address.text.toString(), world.text.toString(), capability.text.toString(), status, surface)
                capability.text.clear()
            }
        }
        val disconnect = Button(this).apply {
            text = "Disconnect"
            setOnClickListener { disconnect(status, surface) }
        }

        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(24, 24, 24, 24)
            addView(status, LinearLayout.LayoutParams(-1, 0, 1f))
            addView(address, LinearLayout.LayoutParams(-1, -2))
            addView(world, LinearLayout.LayoutParams(-1, -2))
            addView(capability, LinearLayout.LayoutParams(-1, -2))
            addView(connect, LinearLayout.LayoutParams(-1, -2))
            addView(disconnect, LinearLayout.LayoutParams(-1, -2))
            addView(surface, LinearLayout.LayoutParams(-1, 0, 3f))
        }
        content.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
        // Fill the viewport: inside a ScrollView a weighted child is
        // measured with no height to share, so without this the status
        // line and the live surface would both be zero pixels tall.
        setContentView(
            ScrollView(this).apply {
                isFillViewport = true
                addView(content)
            },
        )

        try {
            bridge = NativeBridge()
        } catch (error: UnsatisfiedLinkError) {
            status.text = "Native transport unavailable: ${error.message.orEmpty()}"
        }
    }

    private fun startConnection(
        address: String,
        world: String,
        capability: String,
        status: TextView,
        surface: TextView,
    ) {
        val native = bridge
        if (native == null) {
            status.text = "Native transport is not loaded."
            return
        }
        if (address.isBlank() || capability.isBlank()) {
            status.text = "Enter a host address and join capability."
            return
        }

        disconnect(status, surface)
        val sessionId = native.nativeStart(address.trim(), world.trim(), capability)
        if (sessionId == 0L) {
            status.text = "Could not start the Iroh session."
            return
        }
        activeSession = sessionId
        status.text = "Connecting to world host…"
        surface.text = "Remote app surface\n\nWaiting for a contract-valid host view."
        poll(sessionId, status, surface)
    }

    private fun poll(sessionId: Long, status: TextView, surface: TextView) {
        val native = bridge ?: return
        val task = object : Runnable {
            override fun run() {
                if (activeSession != sessionId) return
                val snapshotText = native.nativeSnapshot(sessionId)
                if (snapshotText == null) {
                    status.text = "Could not read session status."
                    return
                }
                try {
                    val snapshot = JSONObject(snapshotText)
                    val state = snapshot.optString("status", "error")
                    when (state) {
                        "connected" -> {
                            status.text = "Connected to live app"
                            val view = snapshot.optJSONObject("view")
                            val text = view?.optString("data").orEmpty()
                            val shown = if (text.isBlank()) "Remote app returned an empty view." else text
                            if (shown != surface.text.toString()) {
                                surface.text = shown
                                Log.i(LOG_TAG, "view shown uptimeMs=${SystemClock.uptimeMillis()} text=$shown")
                            }
                        }
                        "connecting" -> status.text = "Connecting to world host…"
                        "error" -> {
                            status.text = "Connection failed: ${snapshot.optString("error", "unknown error")}"
                            return
                        }
                        else -> {
                            status.text = "Not connected"
                            return
                        }
                    }
                } catch (error: Exception) {
                    status.text = "Invalid native session status: ${error.message.orEmpty()}"
                    return
                }
                mainHandler.postDelayed(this, 500)
            }
        }
        poller = task
        mainHandler.post(task)
    }

    private fun disconnect(status: TextView, surface: TextView) {
        stopSession()
        status.text = "Not connected"
        surface.text = "Remote app surface\n\nConnect to a live app to view its screen."
    }

    private fun stopSession() {
        poller?.let(mainHandler::removeCallbacks)
        poller = null
        activeSession?.let { bridge?.nativeStop(it) }
        activeSession = null
    }

    override fun onStop() {
        stopSession()
        statusView?.text = "Not connected"
        surfaceView?.text = "Remote app surface\n\nConnect to a live app to view its screen."
        super.onStop()
    }

    override fun onDestroy() {
        stopSession()
        super.onDestroy()
    }

    private companion object {
        const val LOG_TAG = "IdRemote"
    }
}
