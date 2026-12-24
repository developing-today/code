package today.developing.pm

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

/**
 * PM unified search (#30595).
 *
 * One search box, one backend door. The app holds no fleet
 * credentials: it calls pm-search-door with the low-value app token
 * baked in at build time (BuildConfig.APP_TOKEN), and the Worker fans
 * out to Atlas, Drive, and GitHub with its own credentials. Results
 * render grouped by source, with each group's note (including the
 * Atlas snapshot date) shown under the source label — freshness is
 * part of the result, not a footnote.
 */
class MainActivity : Activity() {

    private lateinit var queryField: EditText
    private lateinit var progress: ProgressBar
    private lateinit var statusLine: TextView
    private lateinit var resultsBox: LinearLayout

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(16), dp(16), dp(16))
        }

        val title = TextView(this).apply {
            text = "PM Search"
            textSize = 22f
            setTypeface(typeface, Typeface.BOLD)
        }
        root.addView(title)

        val subtitle = TextView(this).apply {
            text = "Atlas (live) · Atlas Ledger · Drive patch exchange · GitHub — one query, grouped results."
            textSize = 13f
            setPadding(0, dp(2), 0, dp(10))
        }
        root.addView(subtitle)

        queryField = EditText(this).apply {
            hint = "Search Atlas, Drive, GitHub…"
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            setSingleLine(true)
            setOnEditorActionListener { _, actionId, _ ->
                if (actionId == EditorInfo.IME_ACTION_SEARCH) {
                    runSearch()
                    true
                } else {
                    false
                }
            }
        }
        root.addView(queryField)

        val button = Button(this).apply {
            text = "Search"
            setOnClickListener { runSearch() }
        }
        root.addView(button)

        progress = ProgressBar(this).apply {
            visibility = View.GONE
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { gravity = Gravity.CENTER_HORIZONTAL }
        }
        root.addView(progress)

        statusLine = TextView(this).apply {
            textSize = 13f
            setPadding(0, dp(6), 0, dp(6))
        }
        root.addView(statusLine)

        resultsBox = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val scroll = ScrollView(this).apply { addView(resultsBox) }
        root.addView(
            scroll,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                0,
                1f,
            ),
        )

        setContentView(root)
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()

    private fun runSearch() {
        val query = queryField.text.toString().trim()
        if (query.isEmpty()) {
            statusLine.text = "Type a query first."
            return
        }
        progress.visibility = View.VISIBLE
        statusLine.text = "Searching…"
        resultsBox.removeAllViews()

        thread(name = "pm-search") {
            val outcome = try {
                Result.success(fetchSearch(query))
            } catch (e: Exception) {
                Result.failure(e)
            }
            runOnUiThread {
                progress.visibility = View.GONE
                outcome.fold(
                    onSuccess = { render(it) },
                    onFailure = { statusLine.text = "Search failed: ${it.message}" },
                )
            }
        }
    }

    private fun fetchSearch(query: String): JSONObject {
        val url = URL(BuildConfig.BACKEND_URL.trimEnd('/') + "/search")
        val conn = url.openConnection() as HttpURLConnection
        conn.requestMethod = "POST"
        conn.connectTimeout = 15_000
        // 60 s: the door answers in ~4 s warm, but a first-ever cold
        // snapshot build on the Drive source can take ~30 s (#30686).
        conn.readTimeout = 60_000
        conn.doOutput = true
        conn.setRequestProperty("Content-Type", "application/json")
        conn.setRequestProperty("Authorization", "Bearer ${BuildConfig.APP_TOKEN}")
        val payload = JSONObject().put("query", query).put("perSource", 8).toString()
        conn.outputStream.use { it.write(payload.toByteArray(Charsets.UTF_8)) }
        val code = conn.responseCode
        val stream = if (code in 200..299) conn.inputStream else conn.errorStream
        val body = stream?.readBytes()?.toString(Charsets.UTF_8) ?: ""
        if (code !in 200..299) {
            throw IllegalStateException("backend answered $code: ${body.take(160)}")
        }
        return JSONObject(body)
    }

    private fun render(response: JSONObject) {
        val groups = response.optJSONArray("groups") ?: JSONArray()
        var total = 0
        for (i in 0 until groups.length()) {
            val group = groups.getJSONObject(i)
            val results = group.optJSONArray("results") ?: JSONArray()
            total += results.length()
            addGroup(group, results)
        }
        statusLine.text = if (total == 0) {
            "No results in any wired source."
        } else {
            "$total result(s) across ${groups.length()} sources."
        }
    }

    private fun addGroup(group: JSONObject, results: JSONArray) {
        val label = group.optString("label", group.optString("source", "Source"))
        val status = group.optString("status", "ok")
        val header = TextView(this).apply {
            text = when (status) {
                "ok" -> label
                "not_wired" -> "$label — not wired yet"
                else -> "$label — unavailable"
            }
            textSize = 17f
            setTypeface(typeface, Typeface.BOLD)
            setPadding(0, dp(14), 0, dp(2))
        }
        resultsBox.addView(header)

        val note = group.optString("note", "")
        if (note.isNotEmpty()) {
            resultsBox.addView(TextView(this).apply {
                text = note
                textSize = 12f
                setPadding(0, 0, 0, dp(4))
            })
        }

        if (status == "ok" && results.length() == 0) {
            resultsBox.addView(TextView(this).apply {
                text = "No matches."
                textSize = 13f
            })
        }

        for (j in 0 until results.length()) {
            val item = results.getJSONObject(j)
            resultsBox.addView(resultView(item))
        }
    }

    private fun resultView(item: JSONObject): View {
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(6), 0, dp(6))
            isClickable = true
        }
        val title = item.optString("title", "(untitled)")
        val score = if (item.has("score") && !item.isNull("score")) item.optDouble("score") else null
        box.addView(TextView(this).apply {
            text = if (score != null) "$title  ·  ${"%.2f".format(score)}" else title
            textSize = 15f
            setTypeface(typeface, Typeface.BOLD)
        })
        val snippet = item.optString("snippet", "")
        if (snippet.isNotEmpty()) {
            box.addView(TextView(this).apply {
                text = snippet
                textSize = 13f
            })
        }
        val updated = item.optString("updatedAt", "")
        if (updated.isNotEmpty()) {
            box.addView(TextView(this).apply {
                text = updated
                textSize = 11f
            })
        }
        val url = if (item.has("url") && !item.isNull("url")) item.optString("url") else ""
        val fullText = item.optString("text", "")
        box.setOnClickListener {
            when {
                url.isNotEmpty() -> startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                fullText.isNotEmpty() -> showFullText(title, fullText)
            }
        }
        return box
    }

    private fun showFullText(title: String, fullText: String) {
        val body = TextView(this).apply {
            text = fullText
            textSize = 13f
            setPadding(dp(16), dp(8), dp(16), dp(8))
        }
        val scroll = ScrollView(this).apply { addView(body) }
        AlertDialog.Builder(this)
            .setTitle(title)
            .setView(scroll)
            .setPositiveButton("Close", null)
            .show()
    }
}
