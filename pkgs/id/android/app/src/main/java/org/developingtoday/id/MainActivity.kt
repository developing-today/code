package org.developingtoday.id

import android.app.Activity
import android.app.PendingIntent
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.Typeface
import android.nfc.NdefMessage
import android.nfc.NfcAdapter
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.SystemClock
import android.os.Looper
import android.text.InputType
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.util.Log
import android.view.GestureDetector
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject

private sealed interface NdefReadOutcome {
    data class Candidate(val uriText: String) : NdefReadOutcome
    data class Validated(val canonicalUri: String) : NdefReadOutcome
    data object Malformed : NdefReadOutcome
    data object ParserUnavailable : NdefReadOutcome
    data class UnsupportedPayload(val reason: NdefUriDecoder.Rejection) : NdefReadOutcome
    data object ReaderUnavailable : NdefReadOutcome
    data object Denied : NdefReadOutcome
    data object Canceled : NdefReadOutcome
    data object Offline : NdefReadOutcome
    data object Ready : NdefReadOutcome
}

/** Native shell for an explicit, foreground-only remote-drive session. */
class MainActivity : Activity() {
    private lateinit var addressInput: EditText
    private lateinit var worldInput: EditText
    private lateinit var capabilityInput: EditText
    private var capabilityNeedsReentry = false
    private val mainHandler = Handler(Looper.getMainLooper())
    private var bridge: NativeBridge? = null
    private var activeSession: Long? = null
    private var poller: Runnable? = null
    private var statusView: TextView? = null
    private var surfaceView: TextView? = null
    // The session and pixel size the host last heard as a grid (#29615).
    private var sentGrid: Triple<Long, Int, Int>? = null
    // The styled rows now on the surface, as their JSON text (#29663).
    private var shownStyled: String? = null
    private var ndefStatusView: TextView? = null
    private var ndefPreviewView: TextView? = null
    private var ndefDetailsButton: Button? = null
    private var nfcAdapter: NfcAdapter? = null
    private var foregroundDispatchEnabled = false
    private var ndefOutcome: NdefReadOutcome = NdefReadOutcome.ReaderUnavailable

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        capabilityNeedsReentry = savedInstanceState?.getBoolean(STATE_CAPABILITY_REQUIRED) == true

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
        ndefStatusView = TextView(this).apply {
            text = "NFC reader unavailable"
            contentDescription = "NDEF reader status"
        }
        ndefPreviewView = TextView(this).apply {
            visibility = View.GONE
            setPadding(12, 8, 12, 8)
            setBackgroundColor(0xffeeeeee.toInt())
            setTextColor(0xff222222.toInt())
        }
        ndefDetailsButton = Button(this).apply {
            text = "Show validated ID"
            visibility = View.GONE
        }
        nfcAdapter = NfcAdapter.getDefaultAdapter(this)
        // Touch relay (#1831 slices S3c and S3d): every raw touch
        // sample on the live surface is mapped from device pixels to
        // the surface cell under the finger (the text layout's line is
        // the row, the character offset within the line is the
        // column) and queued to the native session, whose gesture
        // translator turns the samples into the design's tap, drag,
        // long press and cancel frames. A second finger is queued too,
        // so the translator refuses it by name instead of the shell
        // dropping it.
        var downAtMs = 0L
        var hadMultipleContacts = false
        var flingVelocity: Pair<Float, Float>? = null
        val flingDetector = GestureDetector(this, object : GestureDetector.SimpleOnGestureListener() {
            override fun onDown(event: MotionEvent): Boolean = true

            override fun onFling(first: MotionEvent?, last: MotionEvent, vx: Float, vy: Float): Boolean {
                if (!hadMultipleContacts) flingVelocity = Pair(vx, vy)
                return true
            }
        })
        // Long-press classification remains exclusively in AndroidGestures.
        flingDetector.setIsLongpressEnabled(false)
        surface.setOnTouchListener { view, event ->
            val sessionId = activeSession
            val native = bridge
            val layout = (view as TextView).layout
            if (sessionId == null || native == null || layout == null) {
                return@setOnTouchListener false
            }
            fun cellOf(index: Int): Pair<Int, Int> {
                val lineCount = layout.lineCount
                if (lineCount <= 0) return Pair(0, 0)
                val line = layout.getLineForVertical(event.getY(index).toInt()).coerceIn(0, lineCount - 1)
                val offset = layout.getOffsetForHorizontal(line, event.getX(index))
                return Pair((offset - layout.getLineStart(line)).coerceAtLeast(0), line)
            }
            fun send(action: Int, index: Int) {
                val (col, line) = cellOf(index)
                native.nativeTouch(sessionId, action, event.getPointerId(index), col, line)
            }
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    // Keep the enclosing ScrollView from taking the
                    // gesture over, so a drag reaches the app.
                    view.parent?.requestDisallowInterceptTouchEvent(true)
                    hadMultipleContacts = false
                    flingVelocity = null
                    downAtMs = SystemClock.uptimeMillis()
                    send(NativeBridge.TOUCH_DOWN, 0)
                }
                MotionEvent.ACTION_POINTER_DOWN -> {
                    hadMultipleContacts = true
                    send(NativeBridge.TOUCH_DOWN, event.actionIndex)
                }
                MotionEvent.ACTION_MOVE -> {
                    for (index in 0 until event.pointerCount) {
                        send(NativeBridge.TOUCH_MOVE, index)
                    }
                }
                MotionEvent.ACTION_POINTER_UP -> send(NativeBridge.TOUCH_UP, event.actionIndex)
                MotionEvent.ACTION_UP -> {
                    view.parent?.requestDisallowInterceptTouchEvent(false)
                    send(NativeBridge.TOUCH_UP, 0)
                    val (col, line) = cellOf(0)
                    val heldMs = (SystemClock.uptimeMillis() - downAtMs).coerceAtLeast(0)
                    // The relay time and the time a new view is first
                    // shown (below) give the tap-to-view latency.
                    Log.i(LOG_TAG, "tap relayed col=$col line=$line heldMs=$heldMs uptimeMs=${SystemClock.uptimeMillis()}")
                }
                MotionEvent.ACTION_CANCEL -> {
                    view.parent?.requestDisallowInterceptTouchEvent(false)
                    for (index in 0 until event.pointerCount) {
                        native.nativeTouch(sessionId, NativeBridge.TOUCH_CANCEL, event.getPointerId(index), 0, 0)
                    }
                }
                else -> return@setOnTouchListener false
            }
            // Feed the detector AFTER raw Up: no scroll duplicates a down
            // contact's drag. Android velocity is pixels/sec; convert to
            // signed cell deltas (scroll direction opposes finger travel).
            flingDetector.onTouchEvent(event)
            if (event.actionMasked == MotionEvent.ACTION_UP && !hadMultipleContacts) {
                flingVelocity?.let { (vx, vy) ->
                    val (col, line) = cellOf(0)
                    val cellWidth = surface.paint.measureText("M").coerceAtLeast(1f)
                    val cellHeight = surface.lineHeight.coerceAtLeast(1)
                    val vxCells = pixelsPerSecondToCells(vx, cellWidth)
                    val vyCells = pixelsPerSecondToCells(vy, cellHeight.toFloat())
                    if (shouldRelayFling(vxCells, vyCells)) {
                        native.nativeFling(sessionId, col, line, vxCells!!, vyCells!!)
                    }
                }
            }
            flingVelocity = null
            true
        }
        val address = EditText(this).apply {
            hint = "Node ID, node-ID@IP:port, or Iroh EndpointAddr JSON"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            setSingleLine(true)
            contentDescription = "World host address"
            setText(savedInstanceState?.getString(STATE_ADDRESS).orEmpty())
        }.also { addressInput = it }
        val world = EditText(this).apply {
            hint = "World name (optional)"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            setSingleLine(true)
            contentDescription = "World name"
            setText(savedInstanceState?.getString(STATE_WORLD).orEmpty())
        }.also { worldInput = it }
        val capability = EditText(this).apply {
            hint = capabilityHintText(capabilityNeedsReentry)
            setSingleLine(true)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            isSaveEnabled = false
            contentDescription = "World join capability"
        }.also { capabilityInput = it }
        val connect = Button(this).apply {
            text = "Connect"
            setOnClickListener {
                startConnection(address.text.toString(), world.text.toString(), capability.text.toString(), status, surface)
                capability.text.clear()
                capabilityNeedsReentry = false
                capability.hint = CAPABILITY_HINT
            }
        }
        val disconnect = Button(this).apply {
            text = "Disconnect"
            setOnClickListener { disconnect(status, surface) }
        }
        // #29615: type into the live app. Send pastes the text as one
        // frame and then presses Enter, the way a terminal line is sent.
        val typed = EditText(this).apply {
            hint = "Type to the live app"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            setSingleLine(true)
            contentDescription = "Text for the live app"
        }
        val send = Button(this).apply {
            text = "Send"
            contentDescription = "Send text to the live app"
            setOnClickListener { sendTyped(typed, status) }
        }
        surface.addOnLayoutChangeListener { view, _, _, _, _, _, _, _, _ -> sendGrid(view as TextView) }
        // #29615 follow-up: the keys a terminal app reads that a phone
        // keyboard lacks, plus a paste of the clipboard's text.
        val keys = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            for ((label, spoken, key) in REMOTE_KEYS) {
                addView(
                    Button(this@MainActivity).apply {
                        text = label
                        isAllCaps = false
                        // Eight buttons share one row: drop the theme's
                        // minimum width so each takes its weighted share.
                        minWidth = 0
                        minimumWidth = 0
                        setPadding(0, paddingTop, 0, paddingBottom)
                        contentDescription = spoken
                        setOnClickListener { sendKey(key, status) }
                    },
                    LinearLayout.LayoutParams(0, -2, 1f),
                )
            }
            addView(
                Button(this@MainActivity).apply {
                    text = "Paste"
                    isAllCaps = false
                    minWidth = 0
                    minimumWidth = 0
                    contentDescription = "Paste the clipboard into the live app"
                    setOnClickListener { pasteClipboard(status) }
                },
                LinearLayout.LayoutParams(0, -2, 1.6f),
            )
        }

        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(24, 24, 24, 24)
            addView(status, LinearLayout.LayoutParams(-1, 0, 1f))
            addView(ndefStatusView, LinearLayout.LayoutParams(-1, -2))
            addView(ndefPreviewView, LinearLayout.LayoutParams(-1, -2))
            addView(ndefDetailsButton, LinearLayout.LayoutParams(-1, -2))
            addView(address, LinearLayout.LayoutParams(-1, -2))
            addView(world, LinearLayout.LayoutParams(-1, -2))
            addView(capability, LinearLayout.LayoutParams(-1, -2))
            addView(connect, LinearLayout.LayoutParams(-1, -2))
            addView(disconnect, LinearLayout.LayoutParams(-1, -2))
            addView(surface, LinearLayout.LayoutParams(-1, 0, 3f))
            addView(typed, LinearLayout.LayoutParams(-1, -2))
            addView(send, LinearLayout.LayoutParams(-1, -2))
            addView(keys, LinearLayout.LayoutParams(-1, -2))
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

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleNdefIntent(intent)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(STATE_ADDRESS, addressInput.text.toString())
        outState.putString(STATE_WORLD, worldInput.text.toString())
        // Preserve only the re-entry hint, never the raw capability or a fake token.
        outState.putBoolean(STATE_CAPABILITY_REQUIRED, capabilityNeedsReentry || capabilityInput.text.isNotBlank())
    }

    override fun onResume() {
        super.onResume()
        val adapter = nfcAdapter
        when {
            adapter == null -> showNdefOutcome(NdefReadOutcome.ReaderUnavailable)
            !adapter.isEnabled -> showNdefOutcome(NdefReadOutcome.Offline)
            else -> {
                try {
                    adapter.enableForegroundDispatch(this, ndefDispatchPendingIntent(), ndefIntentFilters(), null)
                    foregroundDispatchEnabled = true
                    showNdefOutcome(NdefReadOutcome.Ready)
                } catch (_: SecurityException) {
                    showNdefOutcome(NdefReadOutcome.Denied)
                } catch (_: IllegalStateException) {
                    showNdefOutcome(NdefReadOutcome.Canceled)
                } catch (_: UnsupportedOperationException) {
                    showNdefOutcome(NdefReadOutcome.ReaderUnavailable)
                }
            }
        }
        // Process an NFC launch only after reader state has been initialized,
        // so the ready state cannot overwrite its typed result.
        handleNdefIntent(intent)
    }

    override fun onPause() {
        if (foregroundDispatchEnabled) {
            try {
                nfcAdapter?.disableForegroundDispatch(this)
            } catch (_: IllegalStateException) {
                // Activity already paused or NFC service detached.
            }
            foregroundDispatchEnabled = false
            if (ndefOutcome == NdefReadOutcome.Ready) showNdefOutcome(NdefReadOutcome.Canceled)
        }
        super.onPause()
    }

    private fun ndefDispatchPendingIntent(): PendingIntent {
        val dispatch = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
        val mutabilityFlag = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            PendingIntent.FLAG_MUTABLE
        } else {
            0
        }
        return PendingIntent.getActivity(
            this,
            0,
            dispatch,
            PendingIntent.FLAG_UPDATE_CURRENT or mutabilityFlag,
        )
    }

    private fun ndefIntentFilters(): Array<android.content.IntentFilter> = arrayOf(
        android.content.IntentFilter(NfcAdapter.ACTION_NDEF_DISCOVERED).apply {
            addDataScheme("id")
        },
    )

    private fun handleNdefIntent(scanIntent: Intent) {
        if (scanIntent.action != NfcAdapter.ACTION_NDEF_DISCOVERED) return
        val messages = ndefMessages(scanIntent)
        if (messages == null) {
            showNdefOutcome(NdefReadOutcome.UnsupportedPayload(NdefUriDecoder.Rejection.NO_RECORD))
            setIntent(Intent(this, MainActivity::class.java))
            return
        }
        val records = messages.records.map { record ->
            NdefUriDecoder.Record(record.tnf, record.type, record.payload)
        }
        when (val decoded = NdefUriDecoder.decode(records)) {
            is NdefUriDecoder.Candidate -> {
                showNdefOutcome(validateNdefCandidate(decoded.uriText()), decoded.uriText())
            }
            is NdefUriDecoder.Rejected -> showNdefOutcome(NdefReadOutcome.UnsupportedPayload(decoded.reason()))
        }
        setIntent(Intent(this, MainActivity::class.java))
    }

    private fun validateNdefCandidate(candidate: String): NdefReadOutcome {
        val native = bridge ?: return NdefReadOutcome.ParserUnavailable
        return try {
            native.nativeValidateIdUri(candidate)?.let(NdefReadOutcome::Validated)
                ?: NdefReadOutcome.Malformed
        } catch (_: UnsatisfiedLinkError) {
            NdefReadOutcome.ParserUnavailable
        }
    }

    @Suppress("DEPRECATION")
    private fun ndefMessages(scanIntent: Intent): NdefMessage? {
        val rawMessages = scanIntent.getParcelableArrayExtra(NfcAdapter.EXTRA_NDEF_MESSAGES) ?: return null
        if (rawMessages.size != 1) return null
        return rawMessages.single() as? NdefMessage
    }

    private fun showNdefOutcome(outcome: NdefReadOutcome, candidate: String? = null) {
        ndefOutcome = outcome
        ndefStatusView?.text = when (outcome) {
            is NdefReadOutcome.Candidate -> "NDEF ID candidate ready (not opened)"
            is NdefReadOutcome.Validated -> "Valid ID URI candidate (not opened)"
            NdefReadOutcome.Malformed -> "Malformed ID URI candidate"
            NdefReadOutcome.ParserUnavailable -> "ID URI parser unavailable; candidate not opened"
            is NdefReadOutcome.UnsupportedPayload -> "Unsupported NDEF payload: ${outcome.reason.name}"
            NdefReadOutcome.ReaderUnavailable -> "NFC reader unavailable"
            NdefReadOutcome.Denied -> "NFC reader access denied"
            NdefReadOutcome.Canceled -> "NFC scan canceled"
            NdefReadOutcome.Offline -> "NFC reader offline"
            NdefReadOutcome.Ready -> "Ready to scan one NDEF ID record"
        }
        ndefPreviewView?.apply {
            val preview = formatNdefPreview(candidate)
            text = preview.orEmpty()
            visibility = if (preview == null) View.GONE else View.VISIBLE
        }
        ndefDetailsButton?.apply {
            visibility = if (outcome is NdefReadOutcome.Validated) View.VISIBLE else View.GONE
            setOnClickListener(null)
            if (outcome is NdefReadOutcome.Validated) {
                setOnClickListener {
                    ndefPreviewView?.text = "Validated ID: ${NdefUriDecoder.previewText(outcome.canonicalUri)}"
                    visibility = View.GONE
                }
            }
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
        if (!canStartConnection(address, capability)) {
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
        shownStyled = null
        poll(sessionId, status, surface)
    }

    private fun poll(sessionId: Long, status: TextView, surface: TextView) {
        val native = bridge ?: return
        val task = object : Runnable {
            override fun run() {
                if (activeSession != sessionId) return
                val snapshotText = native.nativeSnapshot(sessionId)
                if (snapshotText == null) {
                    stopSession()
                    status.text = "Could not read session status."
                    return
                }
                try {
                    val snapshot = JSONObject(snapshotText)
                    val state = snapshot.optString("status", "error")
                    when (state) {
                        "connected" -> {
                            val notice = if (snapshot.isNull("notice")) null else snapshot.optString("notice", "")
                            status.text = formatConnectedStatus(notice)
                            val view = snapshot.optJSONObject("view")
                            // #29663: a screen surface arrives as rows of
                            // styled runs; draw its colors and bold. Any
                            // other view shows its text projection.
                            val styled = snapshot.optJSONArray("styled")
                            val styledKey = styled?.toString()
                            val shown: CharSequence = if (styled != null && styled.length() > 0) {
                                if (styledKey == shownStyled) surface.text else styledText(styled)
                            } else {
                                formatSurfaceViewText(view?.optString("data"))
                            }
                            if (styledKey != shownStyled || shown.toString() != surface.text.toString()) {
                                surface.text = shown
                                shownStyled = styledKey
                                Log.i(LOG_TAG, "view shown uptimeMs=${SystemClock.uptimeMillis()} text=$shown")
                            }
                            sendGrid(surface)
                        }
                        "connecting" -> status.text = "Connecting to world host…"
                        // #26044: the native session lost its relay and is
                        // joining again with backoff; keep the last view.
                        "resuming" -> {
                            val notice = if (snapshot.isNull("notice")) null else snapshot.optString("notice", "")
                            status.text = formatResumingStatus(notice)
                        }
                        "error" -> {
                            stopSession()
                            status.text = formatErrorStatus(snapshot.optString("error", ""))
                            return
                        }
                        else -> {
                            stopSession()
                            status.text = "Not connected"
                            return
                        }
                    }
                } catch (error: Exception) {
                    stopSession()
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
        shownStyled = null
    }

    /** Rows of `{text, fg?, bg?, bold?}` runs as one spanned text, a line per row. */
    private fun styledText(rows: JSONArray): CharSequence {
        val out = SpannableStringBuilder()
        for (r in 0 until rows.length()) {
            if (r > 0) out.append('\n')
            val runs = rows.optJSONArray(r) ?: continue
            for (i in 0 until runs.length()) {
                val run = runs.optJSONObject(i) ?: continue
                val start = out.length
                out.append(run.optString("text", ""))
                val end = out.length
                if (end == start) continue
                if (run.has("fg")) {
                    out.setSpan(ForegroundColorSpan(OPAQUE or run.optInt("fg")), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                if (run.has("bg")) {
                    out.setSpan(BackgroundColorSpan(OPAQUE or run.optInt("bg")), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                if (run.optBoolean("bold", false)) {
                    out.setSpan(StyleSpan(Typeface.BOLD), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
            }
        }
        return out
    }

    private fun sendTyped(field: EditText, status: TextView) {
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            status.text = "Connect to a live app before typing."
            return
        }
        val text = field.text.toString()
        val sent = (text.isEmpty() || native.nativeText(sessionId, text)) &&
            native.nativeKey(sessionId, NativeBridge.KEY_ENTER)
        // A refused send keeps the text; the next poll shows why.
        if (sent) field.text.clear()
    }

    private fun sendKey(key: Int, status: TextView) {
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            status.text = "Connect to a live app before typing."
            return
        }
        // A refused key shows its reason as the session notice.
        native.nativeKey(sessionId, key)
    }

    private fun pasteClipboard(status: TextView) {
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            status.text = "Connect to a live app before pasting."
            return
        }
        val clipboard = getSystemService(ClipboardManager::class.java)
        val text = clipboard?.primaryClip
            ?.takeIf { it.itemCount > 0 }
            ?.getItemAt(0)
            ?.coerceToText(this)
            ?.toString()
            .orEmpty()
        if (text.isEmpty()) {
            status.text = "The clipboard has no text to paste."
            return
        }
        // Over 4096 bytes is refused as one frame; the notice says so.
        native.nativeText(sessionId, text)
    }

    /** Tell the host the surface's cell grid once per session and size. */
    private fun sendGrid(surface: TextView) {
        val native = bridge ?: return
        val sessionId = activeSession ?: return
        val width = surface.width - surface.paddingLeft - surface.paddingRight
        val height = surface.height - surface.paddingTop - surface.paddingBottom
        val grid = Triple(sessionId, width, height)
        if (width <= 0 || height <= 0 || grid == sentGrid) return
        val cellWidth = surface.paint.measureText("M").toDouble()
        val cellHeight = surface.lineHeight.toDouble()
        if (native.nativeResize(sessionId, width.toDouble(), height.toDouble(), cellWidth, cellHeight)) {
            sentGrid = grid
        }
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
        shownStyled = null
        super.onStop()
    }

    override fun onDestroy() {
        stopSession()
        super.onDestroy()
    }

    internal companion object {
        private const val LOG_TAG = "IdRemote"
        // Label, spoken label and `NativeBridge.KEY_*` code for each key button.
        private val REMOTE_KEYS = listOf(
            Triple("←", "Left arrow", NativeBridge.KEY_LEFT),
            Triple("↑", "Up arrow", NativeBridge.KEY_UP),
            Triple("↓", "Down arrow", NativeBridge.KEY_DOWN),
            Triple("→", "Right arrow", NativeBridge.KEY_RIGHT),
            Triple("⌫", "Backspace", NativeBridge.KEY_BACKSPACE),
            Triple("Tab", "Tab", NativeBridge.KEY_TAB),
            Triple("Esc", "Escape", NativeBridge.KEY_ESCAPE),
        )
        // Alpha for a host 0xRRGGBB color.
        private const val OPAQUE: Int = -0x1000000
        private const val STATE_ADDRESS = "remoteDraftAddress"
        private const val STATE_WORLD = "remoteDraftWorld"
        private const val STATE_CAPABILITY_REQUIRED = "remoteDraftCapabilityRequired"
        private const val CAPABILITY_HINT = "Join capability"

        internal fun canStartConnection(address: String, capability: String): Boolean =
            address.isNotBlank() && capability.isNotBlank()

        internal fun formatConnectedStatus(notice: String?): String =
            if (notice.isNullOrBlank()) {
                "Connected to live app"
            } else {
                "Connected to live app ($notice)"
            }

        internal fun formatResumingStatus(notice: String?): String =
            if (notice.isNullOrBlank()) {
                "Relay dropped, reconnecting…"
            } else {
                "Relay dropped, $notice"
            }

        internal fun formatSurfaceViewText(rawText: String?): String =
            if (rawText.isNullOrBlank()) {
                "Remote app returned an empty view."
            } else {
                rawText
            }

        internal fun pixelsPerSecondToCells(velocityPx: Float, cellSizePx: Float): Double? {
            if (!velocityPx.isFinite() || !cellSizePx.isFinite() || cellSizePx <= 0f) {
                return null
            }
            val cells = -velocityPx.toDouble() / cellSizePx.toDouble()
            return cells.takeIf { it.isFinite() }
        }

        internal fun shouldRelayFling(vxCells: Double?, vyCells: Double?): Boolean =
            vxCells != null &&
                vyCells != null &&
                NativeBridge.isFiniteFlingVelocity(vxCells, vyCells) &&
                (vxCells != 0.0 || vyCells != 0.0)

        internal fun capabilityHintText(needsReentry: Boolean): String =
            if (needsReentry) "Re-enter join capability" else CAPABILITY_HINT

        internal fun formatErrorStatus(rawError: String?): String {
            val detail = rawError?.trim().orEmpty()
            return if (detail.isEmpty()) {
                "Connection failed: unknown error"
            } else {
                "Connection failed: $detail"
            }
        }

        internal fun formatNdefPreview(candidate: String?): String? =
            candidate?.let { "Tag text: ${NdefUriDecoder.previewText(it)}" }
    }
}
