package org.developingtoday.id

import android.app.Activity
import android.app.PendingIntent
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.Typeface
import android.nfc.NdefMessage
import android.nfc.NfcAdapter
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.SystemClock
import android.os.Looper
import android.provider.DocumentsContract
import android.text.Editable
import android.text.InputType
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextWatcher
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.util.Log
import android.view.GestureDetector
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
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

/** A local reason a form answer cannot be sent (#29878). */
private class FormInputError(message: String) : Exception(message)

/** One rendered form field: its row, and how to read its answer (null when empty). */
private class FormInput(val id: String, val row: View, val read: () -> Any?)

/** A branch: [fieldId] shows only while the earlier field [dependsOn] equals [equals]. */
private data class FormBranch(val fieldId: String, val dependsOn: String, val equals: Any?)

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
    // The presented form (#29878): its panel, the structure now shown,
    // its rendered fields, branches and action buttons.
    private var formPanel: LinearLayout? = null
    private var formErrorView: TextView? = null
    private var shownFormKey: String? = null
    private var formInputs: List<FormInput> = emptyList()
    private var formBranches: List<FormBranch> = emptyList()
    private var formButtons: List<Button> = emptyList()
    // The world's chat (#30232): the lines now shown, as their JSON text.
    private var chatView: TextView? = null
    private var shownChat: String? = null
    // The world's records (#30665): the page now shown, as its JSON text,
    // and the cursor for the next page.
    private var recordsView: TextView? = null
    private var recordsMore: Button? = null
    private var shownRecords: String? = null
    private var recordsNextAfter: String? = null
    // The world's documents (#30953): the names page and the open
    // document now shown, as their JSON text, and the next page's cursor.
    private var documentsList: LinearLayout? = null
    private var documentsMore: Button? = null
    private var shownDocuments: String? = null
    private var documentsNextAfter: String? = null
    private var documentView: TextView? = null
    private var documentClose: Button? = null
    private var shownDocument: String? = null
    // #31492: whether this session lets the world nudge the phone with
    // client.notify re-sync hints; off for every new session.
    private var notifyToggle: CheckBox? = null
    // #32203: the folder this session lets the world read files from,
    // picked with the system folder picker and kept in memory only.
    private var readToggle: CheckBox? = null
    private var readFolder: Uri? = null
    private var pickingFolder = false
    private var shownFileRead: String? = null
    // #32081: the host's public world directory, listed under the world field.
    private var directoryList: LinearLayout? = null
    private var directoryPoller: Runnable? = null
    // #32141: the last capability shared, so the share sheet opens once.
    private var shownShared: String? = null
    // The share sheet covers this activity; like the file picker, it keeps
    // the session until the user is back.
    private var sharing = false
    // #32029: the receipt of the last small file put into the world.
    private var blobView: TextView? = null
    // The system file picker covers this activity; while it is up the
    // session keeps running, so the picked file has a session to go to.
    private var pickingBlob = false
    private var shownBlob: String? = null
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
        chatView = TextView(this).apply {
            text = NO_CHAT
            maxLines = CHAT_LINES_SHOWN
            setPadding(12, 8, 12, 8)
            contentDescription = "Chat in the live app"
        }
        formPanel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            setPadding(12, 12, 12, 12)
            contentDescription = "Form from the live app"
        }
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
        val findWorlds = Button(this).apply {
            text = "Find worlds"
            isAllCaps = false
            contentDescription = "List the worlds this host offers"
            setOnClickListener { findWorlds(address.text.toString(), status) }
        }
        directoryList = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            contentDescription = "Worlds this host offers"
        }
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
        // #30232: say something in the world's chat, beside the app.
        val chatInput = EditText(this).apply {
            hint = "Chat with the world"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
            setSingleLine(true)
            contentDescription = "Chat message"
        }
        val chatSend = Button(this).apply {
            text = "Chat"
            isAllCaps = false
            contentDescription = "Send the chat message"
            setOnClickListener { sendChat(chatInput, status) }
        }
        // #30665: list the world's records, a page at a time.
        val recordsPrefix = EditText(this).apply {
            hint = "Record key prefix (optional)"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            setSingleLine(true)
            contentDescription = "Record key prefix"
        }
        val recordsAsk = Button(this).apply {
            text = "Records"
            isAllCaps = false
            contentDescription = "List the world's records"
            setOnClickListener { askRecords(recordsPrefix.text.toString(), "", status) }
        }
        val more = Button(this).apply {
            text = "More"
            isAllCaps = false
            visibility = View.GONE
            contentDescription = "List the next page of records"
            setOnClickListener { askRecords(recordsPrefix.text.toString(), recordsNextAfter.orEmpty(), status) }
        }.also { recordsMore = it }
        val recordsRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(recordsPrefix, LinearLayout.LayoutParams(0, -2, 1f))
            addView(recordsAsk, LinearLayout.LayoutParams(-2, -2))
            addView(more, LinearLayout.LayoutParams(-2, -2))
        }
        recordsView = TextView(this).apply {
            visibility = View.GONE
            typeface = Typeface.MONOSPACE
            setPadding(12, 8, 12, 8)
            contentDescription = "Records of the live app"
        }
        // #30953: list the world's documents and open one to read.
        val documentsPrefix = EditText(this).apply {
            hint = "Document name prefix (optional)"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            setSingleLine(true)
            contentDescription = "Document name prefix"
        }
        val documentsAsk = Button(this).apply {
            text = "Documents"
            isAllCaps = false
            contentDescription = "List the world's documents"
            setOnClickListener { askDocuments(documentsPrefix.text.toString(), "", status) }
        }
        val documentsNext = Button(this).apply {
            text = "More"
            isAllCaps = false
            visibility = View.GONE
            contentDescription = "List the next page of documents"
            setOnClickListener {
                askDocuments(documentsPrefix.text.toString(), documentsNextAfter.orEmpty(), status)
            }
        }.also { documentsMore = it }
        val documentsRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(documentsPrefix, LinearLayout.LayoutParams(0, -2, 1f))
            addView(documentsAsk, LinearLayout.LayoutParams(-2, -2))
            addView(documentsNext, LinearLayout.LayoutParams(-2, -2))
        }
        documentsList = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            contentDescription = "Documents of the live app"
        }
        documentView = TextView(this).apply {
            visibility = View.GONE
            typeface = Typeface.MONOSPACE
            setPadding(12, 8, 12, 8)
            setTextIsSelectable(true)
            contentDescription = "The open document"
        }
        documentClose = Button(this).apply {
            text = "Close document"
            isAllCaps = false
            visibility = View.GONE
            contentDescription = "Close the open document"
            setOnClickListener { hideDocument() }
        }
        val shareName = EditText(this).apply {
            hint = "Friend's name"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_WORDS
            setSingleLine(true)
            contentDescription = "Name of the friend to share this world with"
        }
        val shareKinds = RadioGroup(this).apply {
            orientation = RadioGroup.HORIZONTAL
            contentDescription = "What the friend may do"
            listOf(
                "Watch" to NativeBridge.SHARE_WATCH,
                "Play" to NativeBridge.SHARE_PLAY,
                "Play and chat" to NativeBridge.SHARE_PLAY_AND_CHAT,
            ).forEach { (label, kind) ->
                addView(RadioButton(this@MainActivity).apply {
                    text = label
                    id = View.generateViewId()
                    tag = kind
                })
            }
        }
        (shareKinds.getChildAt(1) as RadioButton).isChecked = true
        val shareWorld = Button(this).apply {
            text = "Share this world for a day"
            isAllCaps = false
            contentDescription = "Make a join capability for the friend, lasting a day"
            setOnClickListener {
                val checked = shareKinds.findViewById<RadioButton>(shareKinds.checkedRadioButtonId)
                val kind = (checked?.tag as? Int) ?: NativeBridge.SHARE_PLAY
                shareWorld(shareName.text.toString(), kind, status)
            }
        }
        val putBlob = Button(this).apply {
            text = "Put a small file into this world"
            isAllCaps = false
            contentDescription = "Pick a file of at most 4 KiB and store it in this world"
            setOnClickListener { pickBlob(status) }
        }
        blobView = TextView(this).apply {
            visibility = View.GONE
            setPadding(12, 4, 12, 8)
            setTextIsSelectable(true)
            contentDescription = "The last file stored in this world"
        }
        notifyToggle = CheckBox(this).apply {
            text = "Let this world nudge me while the app is open"
            isChecked = false
            contentDescription = "Let this world send re-sync hints while the app is open"
            setOnCheckedChangeListener { _, checked -> setNotify(checked, status) }
        }
        readToggle = CheckBox(this).apply {
            text = "Let this world read files from a folder I pick"
            isChecked = false
            contentDescription = "Let this world read files from a folder you pick, for this session"
            setOnCheckedChangeListener { _, checked -> setFileRead(checked, status) }
        }
        val readDisclosure = TextView(this).apply {
            text = "What the world reads becomes part of its history, for everyone who can see it."
            setPadding(12, 0, 12, 8)
        }
        val chatRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(chatInput, LinearLayout.LayoutParams(0, -2, 1f))
            addView(chatSend, LinearLayout.LayoutParams(-2, -2))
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
            addView(findWorlds, LinearLayout.LayoutParams(-2, -2))
            addView(directoryList, LinearLayout.LayoutParams(-1, -2))
            addView(capability, LinearLayout.LayoutParams(-1, -2))
            addView(connect, LinearLayout.LayoutParams(-1, -2))
            addView(disconnect, LinearLayout.LayoutParams(-1, -2))
            addView(formPanel, LinearLayout.LayoutParams(-1, -2))
            addView(surface, LinearLayout.LayoutParams(-1, 0, 3f))
            addView(typed, LinearLayout.LayoutParams(-1, -2))
            addView(send, LinearLayout.LayoutParams(-1, -2))
            addView(keys, LinearLayout.LayoutParams(-1, -2))
            addView(chatView, LinearLayout.LayoutParams(-1, -2))
            addView(chatRow, LinearLayout.LayoutParams(-1, -2))
            addView(recordsRow, LinearLayout.LayoutParams(-1, -2))
            addView(recordsView, LinearLayout.LayoutParams(-1, -2))
            addView(documentsRow, LinearLayout.LayoutParams(-1, -2))
            addView(documentsList, LinearLayout.LayoutParams(-1, -2))
            addView(documentClose, LinearLayout.LayoutParams(-2, -2))
            addView(documentView, LinearLayout.LayoutParams(-1, -2))
            addView(shareName, LinearLayout.LayoutParams(-1, -2))
            addView(shareKinds, LinearLayout.LayoutParams(-1, -2))
            addView(shareWorld, LinearLayout.LayoutParams(-2, -2))
            addView(putBlob, LinearLayout.LayoutParams(-2, -2))
            addView(blobView, LinearLayout.LayoutParams(-1, -2))
            addView(notifyToggle, LinearLayout.LayoutParams(-1, -2))
            addView(readToggle, LinearLayout.LayoutParams(-1, -2))
            addView(readDisclosure, LinearLayout.LayoutParams(-1, -2))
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
        adoptKeptSession(savedInstanceState, status, surface)
    }

    /**
     * A rotation or other configuration change recreates the activity; the
     * native session it had is kept (see [onStop]) and taken up here, so the
     * world stays joined and the screen redraws from the session's snapshot.
     */
    private fun adoptKeptSession(saved: Bundle?, status: TextView, surface: TextView) {
        val native = bridge ?: return
        val kept = saved?.getLong(STATE_SESSION, 0L) ?: 0L
        if (kept == 0L) return
        val snapshot = try {
            JSONObject(native.nativeSnapshot(kept) ?: return)
        } catch (error: Exception) {
            return
        }
        if (snapshot.optString("status") == "closed") return
        activeSession = kept
        if (saved?.getBoolean(STATE_NOTIFY, false) == true) {
            notifyToggle?.let { toggle ->
                toggle.setOnCheckedChangeListener(null)
                toggle.isChecked = true
                toggle.setOnCheckedChangeListener { _, checked -> setNotify(checked, status) }
            }
        }
        val folder = saved?.getString(STATE_READ_FOLDER)
        if (folder != null) {
            readFolder = Uri.parse(folder)
            readToggle?.let { toggle ->
                toggle.setOnCheckedChangeListener(null)
                toggle.isChecked = true
                toggle.setOnCheckedChangeListener { _, checked -> setFileRead(checked, status) }
            }
        }
        poll(kept, status, surface)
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
        // A configuration change keeps the native session for the new
        // activity; the id names it in this process only and is no secret.
        if (isChangingConfigurations) {
            activeSession?.let { outState.putLong(STATE_SESSION, it) }
            outState.putBoolean(STATE_NOTIFY, notifyToggle?.isChecked == true)
            readFolder?.let { outState.putString(STATE_READ_FOLDER, it.toString()) }
        }
    }

    override fun onResume() {
        // Back from the share sheet (#32141).
        sharing = false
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
        showForm(null)
        showChat(null)
        showRecords(null)
        showDocuments(null, statusView)
        showDocument(null)
        resetNotifyToggle()
        resetFileReadToggle()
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
                            showForm(snapshot.optJSONObject("form"))
                            showChat(snapshot.optJSONArray("chat"))
                            showRecords(snapshot.optJSONObject("records"))
                            showDocuments(snapshot.optJSONObject("documents"), status)
                            showDocument(snapshot.optJSONObject("document"))
                            showBlob(snapshot.optJSONObject("blob"))
                            answerFileRead(sessionId, snapshot.optJSONObject("file_read"))
                            offerShared(snapshot.optJSONObject("shared"))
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
        showForm(null)
        showChat(null)
        showRecords(null)
        showDocuments(null, statusView)
        showDocument(null)
        resetNotifyToggle()
        resetFileReadToggle()
    }

    /** Show the world's last chat lines, `who: text`, newest last. */
    private fun showChat(lines: JSONArray?) {
        val view = chatView ?: return
        val key = lines?.toString()
        if (key == shownChat) return
        shownChat = key
        view.text = formatChatLines(lines)
    }

    /** Show the last records page as `key = value` lines, and More when another page follows. */
    private fun showRecords(page: JSONObject?) {
        val view = recordsView ?: return
        val key = page?.toString()
        if (key == shownRecords) return
        shownRecords = key
        recordsNextAfter = if (page != null && page.has("next_after") && !page.isNull("next_after")) {
            page.optString("next_after")
        } else {
            null
        }
        recordsMore?.visibility = if (recordsNextAfter == null) View.GONE else View.VISIBLE
        if (page == null) {
            view.visibility = View.GONE
            view.text = ""
            return
        }
        view.visibility = View.VISIBLE
        view.text = formatRecords(page)
    }

    /** Show the last documents page as one button per name, and More when another page follows. */
    private fun showDocuments(page: JSONObject?, status: TextView?) {
        val list = documentsList ?: return
        val key = page?.toString()
        if (key == shownDocuments) return
        shownDocuments = key
        documentsNextAfter = if (page != null && page.has("next_after") && !page.isNull("next_after")) {
            page.optString("next_after")
        } else {
            null
        }
        documentsMore?.visibility = if (documentsNextAfter == null) View.GONE else View.VISIBLE
        list.removeAllViews()
        if (page == null) {
            list.visibility = View.GONE
            return
        }
        list.visibility = View.VISIBLE
        val names = documentNames(page)
        if (names.isEmpty()) {
            list.addView(TextView(this).apply {
                text = formatNoDocuments(page)
                setPadding(12, 8, 12, 8)
            })
            return
        }
        for (name in names) {
            list.addView(Button(this).apply {
                text = name
                isAllCaps = false
                contentDescription = "Open the document $name"
                setOnClickListener { openDocument(name, status) }
            }, LinearLayout.LayoutParams(-1, -2))
        }
        val hidden = page.optInt("hidden", 0)
        if (hidden > 0) {
            list.addView(TextView(this).apply {
                text = "… and $hidden more on this page"
                setPadding(12, 8, 12, 8)
            })
        }
    }

    /** Show the open document: its name and size, then its text. */
    private fun showDocument(document: JSONObject?) {
        val view = documentView ?: return
        val key = document?.toString()
        if (key == shownDocument) return
        shownDocument = key
        if (document == null) {
            view.visibility = View.GONE
            view.text = ""
            documentClose?.visibility = View.GONE
            return
        }
        view.visibility = View.VISIBLE
        view.text = formatDocument(document)
        documentClose?.visibility = View.VISIBLE
    }

    /** Hide the open document until the next one is opened. */
    private fun hideDocument() {
        documentView?.visibility = View.GONE
        documentClose?.visibility = View.GONE
    }

    /** Ask the world for a capability to share with a friend (#32141). */
    private fun shareWorld(name: String, kind: Int, status: TextView) {
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            status.text = "Connect to a live app before sharing it."
            return
        }
        // A refusal (an empty name, or a capability that may not delegate)
        // shows its reason as the session notice.
        native.nativeShare(sessionId, kind, name, SHARE_HOURS)
    }

    /** Open the share sheet once for each capability the world minted (#32141). */
    private fun offerShared(shared: JSONObject?) {
        val capability = shared?.optString("capability").orEmpty()
        if (capability.isEmpty() || capability == shownShared) return
        shownShared = capability
        val name = shared?.optString("display_name").orEmpty()
        val world = worldInput.text.toString().trim().ifEmpty { "the host's default world" }
        val text = buildString {
            append("Join me in $world on id.\n")
            append("Host: ${addressInput.text.toString().trim()}\n")
            append("World: $world\n")
            append("Capability for $name, good for a day: $capability")
        }
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
        try {
            sharing = true
            startActivity(Intent.createChooser(send, "Share this world with $name"))
        } catch (error: android.content.ActivityNotFoundException) {
            sharing = false
            statusView?.text = "This phone has no app to share with."
        }
    }

    /** Read the host's public world directory and list it under the world field (#32081). */
    private fun findWorlds(address: String, status: TextView) {
        val native = bridge
        if (native == null) {
            status.text = "Native transport is not loaded."
            return
        }
        if (address.isBlank()) {
            status.text = "Enter a host address to find its worlds."
            return
        }
        directoryPoller?.let { mainHandler.removeCallbacks(it) }
        val readId = native.nativeDirectory(address.trim())
        if (readId == 0L) {
            status.text = "Could not start reading the host's worlds."
            return
        }
        status.text = "Finding worlds on this host…"
        val poll = object : Runnable {
            override fun run() {
                val result = try {
                    JSONObject(native.nativeDirectoryResult(readId))
                } catch (error: Exception) {
                    status.text = "The host's world list could not be read."
                    directoryPoller = null
                    return
                }
                when (result.optString("status")) {
                    "reading" -> mainHandler.postDelayed(this, DIRECTORY_POLL_MS)
                    "done" -> {
                        directoryPoller = null
                        showDirectory(result.optJSONObject("directory"), status)
                    }
                    else -> {
                        directoryPoller = null
                        status.text = "Worlds not found: ${result.optString("error")}"
                    }
                }
            }
        }
        directoryPoller = poll
        mainHandler.postDelayed(poll, DIRECTORY_POLL_MS)
    }

    /** One button per listed world; a tap fills the world field. */
    private fun showDirectory(directory: JSONObject?, status: TextView) {
        val list = directoryList ?: return
        list.removeAllViews()
        val worlds = directory?.optJSONArray("worlds")
        if (worlds == null || worlds.length() == 0) {
            list.visibility = View.GONE
            status.text = "This host lists no worlds."
            return
        }
        for (index in 0 until worlds.length()) {
            val entry = worlds.optJSONObject(index) ?: continue
            val name = entry.optString("name")
            list.addView(Button(this).apply {
                text = formatListedWorld(entry)
                isAllCaps = false
                contentDescription = "Use world $name"
                setOnClickListener {
                    worldInput.setText(name)
                    status.text = "World set to $name. Enter its join capability and connect."
                }
            }, LinearLayout.LayoutParams(-1, -2))
        }
        list.visibility = View.VISIBLE
        val more = if (directory?.optBoolean("more") == true) " (more not shown)" else ""
        status.text = "Pick a world to join$more."
    }

    /** Open the system file picker for a file to put into the world (#32029). */
    private fun pickBlob(status: TextView) {
        if (bridge == null || activeSession == null) {
            status.text = "Connect to a live app before putting a file into it."
            return
        }
        val pick = Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType("*/*")
        try {
            pickingBlob = true
            @Suppress("DEPRECATION")
            startActivityForResult(pick, REQUEST_PICK_BLOB)
        } catch (error: android.content.ActivityNotFoundException) {
            pickingBlob = false
            status.text = "This phone has no file picker."
        }
    }

    @Deprecated("Activity result API; this activity is a plain Activity")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQUEST_PICK_FOLDER) {
            folderPicked(resultCode, data)
            return
        }
        if (requestCode != REQUEST_PICK_BLOB) return
        pickingBlob = false
        if (resultCode != RESULT_OK) return
        val uri = data?.data ?: return
        val status = statusView
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            status?.text = "Connect to a live app before putting a file into it."
            return
        }
        // Read one byte past the limit, so a larger file is refused here
        // without reading all of it.
        val bytes = try {
            contentResolver.openInputStream(uri)?.use { stream ->
                val buffer = ByteArray(MAX_BLOB_BYTES + 1)
                var read = 0
                while (read < buffer.size) {
                    val count = stream.read(buffer, read, buffer.size - read)
                    if (count < 0) break
                    read += count
                }
                buffer.copyOf(read)
            }
        } catch (error: Exception) {
            null
        }
        when {
            bytes == null -> status?.text = "That file could not be read."
            bytes.size > MAX_BLOB_BYTES -> status?.text = "A file put into a world is at most 4 KiB."
            // A refusal shows its reason as the session notice.
            else -> native.nativePutBlob(sessionId, bytes)
        }
    }

    /** Show the last stored file's size and content hash (#32029). */
    private fun showBlob(receipt: JSONObject?) {
        val view = blobView ?: return
        val key = receipt?.toString()
        if (key == shownBlob) return
        shownBlob = key
        if (receipt == null) {
            view.visibility = View.GONE
            view.text = ""
            return
        }
        view.visibility = View.VISIBLE
        view.text = "Stored ${receipt.optLong("size")} bytes as ${receipt.optString("hash")}"
    }

    /** Turn the world's client.notify hints on or off for this session (#31492). */
    private fun setNotify(allowed: Boolean, status: TextView) {
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            if (allowed) {
                status.text = "Connect to a live app before allowing nudges."
                resetNotifyToggle()
            }
            return
        }
        native.nativeSetNotify(sessionId, allowed)
    }

    /**
     * Let the world read files from a folder the user picks, or stop it
     * (#32203). Turning it on opens the system folder picker; the grant
     * starts only once a folder comes back, and lasts for this session.
     */
    private fun setFileRead(allowed: Boolean, status: TextView) {
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            if (allowed) {
                status.text = "Connect to a live app before letting it read your files."
                resetFileReadToggle()
            }
            return
        }
        if (!allowed) {
            readFolder = null
            shownFileRead = null
            native.nativeSetFileRead(sessionId, false)
            return
        }
        try {
            pickingFolder = true
            @Suppress("DEPRECATION")
            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), REQUEST_PICK_FOLDER)
        } catch (error: android.content.ActivityNotFoundException) {
            pickingFolder = false
            status.text = "This phone has no folder picker."
            resetFileReadToggle()
        }
    }

    private fun folderPicked(resultCode: Int, data: Intent?) {
        pickingFolder = false
        val tree = data?.data
        val native = bridge
        val sessionId = activeSession
        if (resultCode != RESULT_OK || tree == null || native == null || sessionId == null) {
            resetFileReadToggle()
            return
        }
        readFolder = tree
        native.nativeSetFileRead(sessionId, true)
    }

    /**
     * Answer the world's open read from the picked folder (#32203), off the
     * UI thread. Each name is looked up among the children of the one
     * before it, so a path cannot leave the folder.
     */
    private fun answerFileRead(sessionId: Long, read: JSONObject?) {
        val nonce = read?.optString("nonce").orEmpty()
        if (read == null || nonce.isEmpty()) {
            shownFileRead = null
            return
        }
        if (nonce == shownFileRead) return
        shownFileRead = nonce
        val native = bridge ?: return
        val tree = readFolder
        val names = read.optJSONArray("names") ?: JSONArray()
        val path = (0 until names.length()).map { names.optString(it) }
        Thread {
            val (bytes, refusal) = if (tree == null || path.isEmpty()) {
                null to "file_read_not_found"
            } else {
                readFromFolder(tree, path)
            }
            native.nativeFileReply(sessionId, nonce, bytes, refusal)
        }.start()
    }

    private fun readFromFolder(tree: Uri, names: List<String>): Pair<ByteArray?, String?> = try {
        var documentId = DocumentsContract.getTreeDocumentId(tree)
        var mime = DocumentsContract.Document.MIME_TYPE_DIR
        var missing = false
        for (name in names) {
            if (mime != DocumentsContract.Document.MIME_TYPE_DIR) {
                missing = true
                break
            }
            val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, documentId)
            val columns = arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE,
            )
            val match = contentResolver.query(children, columns, null, null, null)?.use { cursor ->
                var found: Pair<String, String>? = null
                while (found == null && cursor.moveToNext()) {
                    if (cursor.getString(1) == name) {
                        found = cursor.getString(0) to (cursor.getString(2) ?: "")
                    }
                }
                found
            }
            if (match == null) {
                missing = true
                break
            }
            documentId = match.first
            mime = match.second
        }
        when {
            missing -> null to "file_read_not_found"
            mime == DocumentsContract.Document.MIME_TYPE_DIR -> null to "file_read_not_a_file"
            else -> {
                val file = DocumentsContract.buildDocumentUriUsingTree(tree, documentId)
                // One byte past the limit, so a larger file is refused whole.
                val bytes = contentResolver.openInputStream(file)?.use { stream ->
                    val buffer = ByteArray(MAX_FILE_READ_BYTES + 1)
                    var read = 0
                    while (read < buffer.size) {
                        val count = stream.read(buffer, read, buffer.size - read)
                        if (count < 0) break
                        read += count
                    }
                    buffer.copyOf(read)
                }
                when {
                    bytes == null -> null to "file_read_io"
                    bytes.size > MAX_FILE_READ_BYTES -> null to "result_too_large"
                    else -> bytes to null
                }
            }
        }
    } catch (error: Exception) {
        null to "file_read_io"
    }

    /** Show file reads off without sending anything: a new session starts with them off. */
    private fun resetFileReadToggle() {
        readFolder = null
        shownFileRead = null
        val toggle = readToggle ?: return
        if (!toggle.isChecked) return
        toggle.setOnCheckedChangeListener(null)
        toggle.isChecked = false
        val status = statusView
        toggle.setOnCheckedChangeListener { _, checked -> if (status != null) setFileRead(checked, status) }
    }

    /** Show the toggle off without sending anything: a new session starts with nudges off. */
    private fun resetNotifyToggle() {
        val toggle = notifyToggle ?: return
        if (!toggle.isChecked) return
        val listener = toggle
        listener.setOnCheckedChangeListener(null)
        toggle.isChecked = false
        val status = statusView
        listener.setOnCheckedChangeListener { _, checked -> if (status != null) setNotify(checked, status) }
    }

    private fun askDocuments(prefix: String, after: String, status: TextView) {
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            status.text = "Connect to a live app before listing documents."
            return
        }
        // A refused listing shows its reason as the session notice.
        native.nativeDocuments(sessionId, prefix, after)
    }

    private fun openDocument(name: String, status: TextView?) {
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            status?.text = "Connect to a live app before opening a document."
            return
        }
        // The same document opened again shows again when it arrives.
        shownDocument = null
        native.nativeDocument(sessionId, name)
    }

    private fun askRecords(prefix: String, after: String, status: TextView) {
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            status.text = "Connect to a live app before listing records."
            return
        }
        // A refused page shows its reason as the session notice.
        native.nativeRecords(sessionId, prefix, after)
    }

    private fun sendChat(field: EditText, status: TextView) {
        val native = bridge
        val sessionId = activeSession
        if (native == null || sessionId == null) {
            status.text = "Connect to a live app before chatting."
            return
        }
        // A refused line keeps its text; the next poll shows why.
        if (native.nativeChat(sessionId, field.text.toString())) field.text.clear()
    }

    /**
     * Show the form in force (#29878), or hide the panel when there is
     * none. The controls are rebuilt only when the form's structure
     * changes, so a re-presented form keeps what was typed; while an
     * answer waits for the host, the action buttons are disabled.
     */
    private fun showForm(form: JSONObject?) {
        val panel = formPanel ?: return
        if (form == null) {
            if (shownFormKey != null) {
                panel.removeAllViews()
                panel.visibility = View.GONE
                shownFormKey = null
                formInputs = emptyList()
                formBranches = emptyList()
                formButtons = emptyList()
                formErrorView = null
            }
            return
        }
        val key = formKey(form)
        if (key != shownFormKey) {
            buildForm(panel, form)
            shownFormKey = key
        }
        val pending = form.optBoolean("pending", false)
        formButtons.forEach { it.isEnabled = !pending }
    }

    private fun buildForm(panel: LinearLayout, form: JSONObject) {
        panel.removeAllViews()
        panel.visibility = View.VISIBLE
        panel.addView(
            TextView(this).apply {
                text = form.optString("title")
                textSize = 18f
                setTypeface(typeface, Typeface.BOLD)
            },
        )
        val inputs = mutableListOf<FormInput>()
        val fields = form.optJSONArray("fields") ?: JSONArray()
        for (i in 0 until fields.length()) {
            val field = fields.optJSONObject(i) ?: continue
            formInput(field)?.let {
                inputs += it
                panel.addView(it.row, LinearLayout.LayoutParams(-1, -2))
            }
        }
        val branches = mutableListOf<FormBranch>()
        val branchList = form.optJSONArray("branches") ?: JSONArray()
        for (i in 0 until branchList.length()) {
            val branch = branchList.optJSONObject(i) ?: continue
            branches += FormBranch(branch.optString("field_id"), branch.optString("depends_on"), branch.opt("equals"))
        }
        val error = TextView(this).apply {
            visibility = View.GONE
            setTextColor(0xffb00020.toInt())
        }
        panel.addView(error, LinearLayout.LayoutParams(-1, -2))
        val buttons = mutableListOf<Button>()
        val actionRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        val actions = form.optJSONArray("actions") ?: JSONArray()
        for (i in 0 until actions.length()) {
            val action = actions.optJSONObject(i) ?: continue
            val id = action.optString("id")
            val cancel = action.optString("kind", "submit") == "cancel"
            val button = Button(this).apply {
                text = action.optString("label", id)
                isAllCaps = false
                setOnClickListener { submitForm(id, cancel) }
            }
            buttons += button
            actionRow.addView(button, LinearLayout.LayoutParams(0, -2, 1f))
        }
        panel.addView(actionRow, LinearLayout.LayoutParams(-1, -2))
        formInputs = inputs
        formBranches = branches
        formButtons = buttons
        formErrorView = error
        refreshFormBranches()
    }

    /** The row and reader for one field of the closed `form/1` kind set. */
    private fun formInput(field: JSONObject): FormInput? {
        val id = field.optString("id")
        val label = field.optString("label", id)
        val caption = if (field.optBoolean("required", false)) "$label *" else label
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, 8, 0, 8)
        }
        fun addCaption() = row.addView(TextView(this).apply { text = caption })
        fun edit(type: Int, hintText: String): EditText = EditText(this).apply {
            inputType = type
            hint = hintText
            setSingleLine(true)
            contentDescription = label
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
                override fun afterTextChanged(s: Editable?) = refreshFormBranches()
            })
        }.also { row.addView(it, LinearLayout.LayoutParams(-1, -2)) }
        val read: () -> Any? = when (field.optString("kind")) {
            "text" -> {
                addCaption()
                val box = edit(InputType.TYPE_CLASS_TEXT, "Up to ${field.optInt("max_length")} characters")
                val reader: () -> Any? = { box.text.toString().takeIf { it.isNotEmpty() } }
                reader
            }
            "number" -> {
                addCaption()
                val min = field.optLong("min")
                val max = field.optLong("max")
                val box = edit(InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_SIGNED, "$min to $max")
                val reader: () -> Any? = {
                    val text = box.text.toString().trim()
                    if (text.isEmpty()) null else text.toLongOrNull() ?: throw FormInputError("$label must be a whole number")
                }
                reader
            }
            "date" -> {
                addCaption()
                val box = edit(
                    InputType.TYPE_CLASS_DATETIME or InputType.TYPE_DATETIME_VARIATION_DATE,
                    formatDateHint(field.optString("min").takeIf { !field.isNull("min") }, field.optString("max").takeIf { !field.isNull("max") }),
                )
                val reader: () -> Any? = { box.text.toString().trim().takeIf { it.isNotEmpty() } }
                reader
            }
            "choice" -> {
                addCaption()
                val group = RadioGroup(this).apply { contentDescription = label }
                val byId = HashMap<Int, String>()
                val options = field.optJSONArray("options") ?: JSONArray()
                for (i in 0 until options.length()) {
                    val option = options.optString(i)
                    val button = RadioButton(this).apply {
                        this.id = View.generateViewId()
                        text = option
                    }
                    byId[button.id] = option
                    group.addView(button)
                }
                group.setOnCheckedChangeListener { _, _ -> refreshFormBranches() }
                row.addView(group, LinearLayout.LayoutParams(-1, -2))
                val reader: () -> Any? = { byId[group.checkedRadioButtonId] }
                reader
            }
            "confirm" -> {
                val box = CheckBox(this).apply {
                    text = caption
                    setOnCheckedChangeListener { _, _ -> refreshFormBranches() }
                }
                row.addView(box, LinearLayout.LayoutParams(-1, -2))
                val reader: () -> Any? = { box.isChecked }
                reader
            }
            else -> return null
        }
        return FormInput(id, row, read)
    }

    /** Show each branched field only while its earlier answer matches. */
    private fun refreshFormBranches() {
        val answers = HashMap<String, Any?>()
        for (input in formInputs) {
            val visible = isFormFieldVisible(formBranches, input.id, answers)
            input.row.visibility = if (visible) View.VISIBLE else View.GONE
            if (!visible) continue
            val answer = try {
                input.read()
            } catch (_: FormInputError) {
                null
            }
            if (answer != null) answers[input.id] = answer
        }
    }

    private fun submitForm(actionId: String, cancel: Boolean) {
        val native = bridge ?: return
        val sessionId = activeSession ?: return
        val values = JSONObject()
        if (!cancel) {
            try {
                for (input in formInputs) {
                    if (!isFormFieldVisible(formBranches, input.id, values.toMap())) continue
                    input.read()?.let { values.put(input.id, it) }
                }
            } catch (error: FormInputError) {
                formErrorView?.apply {
                    text = error.message
                    visibility = View.VISIBLE
                }
                return
            }
        }
        formErrorView?.visibility = View.GONE
        // A refused answer keeps the form; the status line shows why.
        native.nativeFormResult(sessionId, actionId, values.toString())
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
        // A rotation recreates the activity: keep the session for the new
        // one, which takes it up in onCreate.
        if (isChangingConfigurations) {
            poller?.let(mainHandler::removeCallbacks)
            poller = null
            super.onStop()
            return
        }
        // The file picker is in front: keep the session for the file it
        // returns (#32029). Leaving the app any other way still stops it.
        if ((pickingBlob || pickingFolder || sharing) && !isFinishing) {
            super.onStop()
            return
        }
        stopSession()
        statusView?.text = "Not connected"
        surfaceView?.text = "Remote app surface\n\nConnect to a live app to view its screen."
        shownStyled = null
        showForm(null)
        showChat(null)
        showRecords(null)
        showDocuments(null, statusView)
        showDocument(null)
        resetNotifyToggle()
        super.onStop()
    }

    override fun onDestroy() {
        directoryPoller?.let { mainHandler.removeCallbacks(it) }
        directoryPoller = null
        if (isChangingConfigurations) {
            poller?.let(mainHandler::removeCallbacks)
            poller = null
        } else {
            stopSession()
        }
        super.onDestroy()
    }

    internal companion object {
        private const val LOG_TAG = "IdRemote"
        private const val REQUEST_PICK_BLOB = 4201
        private const val REQUEST_PICK_FOLDER = 4202
        // The registry's MAX_CLIENT_FILE_READ_BYTES (#32203).
        private const val MAX_FILE_READ_BYTES = 32_768
        private const val DIRECTORY_POLL_MS = 300L
        // A shared capability lasts a day (#32141).
        private const val SHARE_HOURS = 24

        /** A listed world's button text: its name, default mark and presence (#32081). */
        internal fun formatListedWorld(entry: JSONObject): String {
            val name = entry.optString("name")
            val default = if (entry.optBoolean("default")) " (default)" else ""
            val state = if (entry.optBoolean("open")) {
                when (val present = entry.optLong("presence")) {
                    0L -> "open"
                    1L -> "1 here"
                    else -> "$present here"
                }
            } else {
                "asleep"
            }
            return "$name$default · $state"
        }
        // The shell contract's blob_put limit (#32029).
        private const val MAX_BLOB_BYTES = 4096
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
        private const val NO_CHAT = "No chat yet."
        private const val CHAT_LINES_SHOWN = 6

        /** A records page as `key = value` lines, with how many more the page held. */
        internal fun formatRecords(page: JSONObject): String {
            val rows = page.optJSONArray("rows") ?: JSONArray()
            if (rows.length() == 0) return "No records" + (page.optString("prefix").takeIf { page.has("prefix") }?.let { " under $it" } ?: "") + "."
            val lines = (0 until rows.length()).mapNotNull { i ->
                rows.optJSONObject(i)?.let { "${it.optString("key")} = ${it.optString("value")}" }
            }.toMutableList()
            val hidden = page.optInt("hidden", 0)
            if (hidden > 0) lines += "… and $hidden more on this page"
            return lines.joinToString("\n")
        }

        /** The names of a documents page, in the host's order. */
        internal fun documentNames(page: JSONObject): List<String> {
            val names = page.optJSONArray("names") ?: JSONArray()
            return (0 until names.length()).map { names.optString(it) }.filter { it.isNotBlank() }
        }

        /** What an empty documents page says. */
        internal fun formatNoDocuments(page: JSONObject): String =
            "No documents" + (page.optString("prefix").takeIf { page.has("prefix") }?.let { " under $it" } ?: "") + "."

        /** An open document as a `name (size bytes)` line, then its text. */
        internal fun formatDocument(document: JSONObject): String {
            val head = "${document.optString("name")} (${document.optLong("size")} bytes)"
            val cut = if (document.optBoolean("cut", false)) "\n… cut here; the rest is too long to show" else ""
            return "$head\n\n${document.optString("text")}$cut"
        }

        /** The last [CHAT_LINES_SHOWN] chat lines as `who: text`, or a placeholder. */
        internal fun formatChatLines(lines: JSONArray?): String {
            if (lines == null || lines.length() == 0) return NO_CHAT
            val from = (lines.length() - CHAT_LINES_SHOWN).coerceAtLeast(0)
            return (from until lines.length()).mapNotNull { i ->
                lines.optJSONObject(i)?.let { "${it.optString("who")}: ${it.optString("text")}" }
            }.joinToString("\n")
        }
        private const val STATE_ADDRESS = "remoteDraftAddress"
        private const val STATE_WORLD = "remoteDraftWorld"
        private const val STATE_CAPABILITY_REQUIRED = "remoteDraftCapabilityRequired"
        private const val STATE_SESSION = "remoteKeptSession"
        private const val STATE_NOTIFY = "remoteKeptNotify"
        private const val STATE_READ_FOLDER = "remoteKeptReadFolder"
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

        /** The structure that identifies a shown form, without its presentation token. */
        internal fun formKey(form: JSONObject): String = listOf(
            form.optString("form_id"),
            form.optInt("revision", 1).toString(),
            form.optString("title"),
            form.optJSONArray("fields")?.toString().orEmpty(),
            form.optJSONArray("branches")?.toString().orEmpty(),
            form.optJSONArray("actions")?.toString().orEmpty(),
        ).joinToString("\u0000")

        internal fun formatDateHint(min: String?, max: String?): String = when {
            min != null && max != null -> "YYYY-MM-DD, $min to $max"
            min != null -> "YYYY-MM-DD, from $min"
            max != null -> "YYYY-MM-DD, until $max"
            else -> "YYYY-MM-DD"
        }

        /** Whether a branched field shows, given the answers to the fields before it. */
        private fun isFormFieldVisible(branches: List<FormBranch>, fieldId: String, answers: Map<String, Any?>): Boolean {
            val branch = branches.firstOrNull { it.fieldId == fieldId } ?: return true
            return answers.containsKey(branch.dependsOn) && formValuesEqual(answers[branch.dependsOn], branch.equals)
        }

        /** JSON equality between a collected answer and a branch's `equals` value. */
        internal fun formValuesEqual(answer: Any?, expected: Any?): Boolean = when {
            answer is Number && expected is Number -> answer.toDouble() == expected.toDouble()
            expected == JSONObject.NULL -> answer == null
            else -> answer == expected
        }

        private fun JSONObject.toMap(): Map<String, Any?> = keys().asSequence().associateWith { opt(it) }

        internal fun formatNdefPreview(candidate: String?): String? =
            candidate?.let { "Tag text: ${NdefUriDecoder.previewText(it)}" }
    }
}
