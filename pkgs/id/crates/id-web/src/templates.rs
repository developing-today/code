//! HTML template rendering.
//!
//! Provides functions for generating HTML responses with proper structure
//! and theme support.

// Allow format string lints - HTML templates need dynamic string building
#![allow(clippy::uninlined_format_args)]
#![allow(clippy::write_with_newline)]

use std::fmt::Write;

use super::content_mode::{ContentMode, MediaType};
use super::routes::{FileKind, FileListPage};
use id_events::event_store::{Block, BlockKind};

/// Asset URLs for templates.
///
/// These are resolved from the manifest at startup to support cache busting
/// via content-hashed filenames.
#[derive(Debug, Clone)]
pub struct AssetUrls {
    /// Path to main JavaScript bundle (e.g., `/assets/main.abc123.js`).
    pub main_js: String,
    /// Path to combined CSS styles (e.g., `/assets/styles.def456.css`).
    pub styles_css: String,
}

impl Default for AssetUrls {
    fn default() -> Self {
        Self {
            main_js: "/assets/main.js".to_owned(),
            styles_css: "/assets/styles.css".to_owned(),
        }
    }
}

/// Render a complete HTML page with the standard layout.
///
/// # Arguments
///
/// * `title` - Page title (shown in browser tab)
/// * `content` - HTML content for the main area
/// * `scripts` - Additional script tags to include
/// * `assets` - Asset URLs (use `AssetUrls::default()` if no manifest)
///
/// # Returns
///
/// A complete HTML document as a string.
pub fn render_page(title: &str, content: &str, scripts: &str, assets: &AssetUrls) -> String {
    let title_escaped = html_escape(title);
    let mut html = String::with_capacity(4096);

    html.push_str("<!DOCTYPE html>\n<html lang=\"en\" data-theme=\"sneak\">\n<head>\n");
    html.push_str("    <meta charset=\"UTF-8\">\n");
    html.push_str("    <link rel=\"icon\" type=\"image/png\" href=\"/assets/mark-green.png\">\n");
    html.push_str("    <link rel=\"apple-touch-icon\" href=\"/assets/mark-green.png\">\n");
    html.push_str(
        "    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n",
    );
    let _ = write!(html, "    <title>{} - id</title>\n", title_escaped);
    let _ = write!(
        html,
        "    <link rel=\"stylesheet\" href=\"{}\">\n",
        assets.styles_css
    );
    let _ = write!(
        html,
        "    <script type=\"module\" src=\"{}\"></script>\n",
        assets.main_js
    );
    html.push_str(scripts);
    html.push_str("\n</head>\n<body class=\"crt-scanlines crt-flicker\">\n");

    // Main content - includes header and footer for SPA navigation
    html.push_str("    <main class=\"min-h-screen\" id=\"main\">\n");
    html.push_str(&render_main_page_wrapper(content));
    html.push_str("    </main>\n");

    html.push_str("</body>\n</html>");

    html
}

/// Render the main page wrapper with header and footer.
/// This is used both for full page renders and partial updates.
pub fn render_main_page_wrapper(content: &str) -> String {
    let mut html = String::with_capacity(2048);

    html.push_str("<div class=\"flex flex-col min-h-screen\">\n");

    // Header - same style as editor inline header
    html.push_str("    <header class=\"inline-header flex items-center justify-between px-3 py-1 bg-base-100 border-b border-base-300 text-xs\" id=\"main-header\">\n");
    html.push_str("        <span class=\"font-bold flex items-center gap-2\"><img class=\"id-mark\" data-mark-img src=\"/assets/mark-green.png\" alt=\"\" width=\"28\" height=\"28\"><a href=\"/\" data-nav class=\"crt-bloom\">id</a> <span class=\"text-muted\" id=\"header-subtitle\">// p2p file sharing</span></span>\n");
    html.push_str("        <nav class=\"flex items-center gap-3\">\n");
    html.push_str("            <a href=\"/files\" data-nav class=\"crt-glow\">files</a>\n");
    html.push_str("            <a href=\"/peers\" data-nav class=\"crt-glow\">peers</a>\n");
    html.push_str("            <a href=\"/blocks\" data-nav class=\"crt-glow\">blocks</a>\n");
    html.push_str("            <a href=\"/settings\" data-nav class=\"crt-glow\">settings</a>\n");
    html.push_str("            <span class=\"flex items-center gap-1\">\n");
    html.push_str("                <button class=\"theme-btn\" data-theme=\"sneak\" title=\"Sneak theme\" aria-label=\"Sneak theme\"></button>\n");
    html.push_str("                <button class=\"theme-btn\" data-theme=\"arch\" title=\"Arch theme\" aria-label=\"Arch theme\"></button>\n");
    html.push_str("                <button class=\"theme-btn\" data-theme=\"mech\" title=\"Mech theme\" aria-label=\"Mech theme\"></button>\n");
    html.push_str("            </span>\n");
    html.push_str("        </nav>\n");
    html.push_str("    </header>\n");

    // Content
    html.push_str("    <div class=\"flex-1\">\n");
    html.push_str("        <div class=\"max-w-4xl mx-auto px-4 py-4\">\n");
    html.push_str(content);
    html.push_str("\n        </div>\n");
    html.push_str("    </div>\n");

    // Footer
    html.push_str("    <footer class=\"inline-footer flex items-center gap-2 px-3 py-1 bg-base-100 border-t border-base-300 text-xs\" id=\"main-footer\">\n");
    html.push_str(
        "        <a href=\"#\" onclick=\"history.back()\" id=\"back-link\" class=\"back-link\">&larr; back</a>",
    );
    html.push_str(" <span class=\"text-base-content/30\">|</span> ");
    html.push_str("<a href=\"/\" class=\"hover:text-primary\" data-nav>id v0.1.0</a>");
    html.push_str(" <span class=\"text-base-content/30\">|</span> ");
    html.push_str("<a href=\"#\" class=\"hover:text-primary\" onclick=\"window.cycleTheme?.(); return false;\"><kbd>Alt+T</kbd> <span>theme</span></a>\n");
    html.push_str("    </footer>\n");

    html.push_str("</div>\n");

    html
}

/// Render the file list view.
///
/// # Arguments
///
/// * `files` - List of (name, hash, size) tuples
///
/// # Returns
///
/// HTML fragment for the file list.
pub fn render_file_list(page: &FileListPage) -> String {
    let mut html = String::with_capacity(4096);

    // New file form — above the file list, styled like the filter bar
    html.push_str("<div class=\"card bg-base-200 border border-base-300\">");
    html.push_str(
        "<div class=\"px-3 py-2 border-b border-base-300 text-sm font-bold\">New File</div>",
    );
    html.push_str("<div class=\"flex items-center gap-2 px-3 py-2 border-b border-base-300\">");
    html.push_str("<form id=\"new-file-form\" onsubmit=\"window.idApp?.createFile?.(event); return false;\" class=\"contents\">");
    html.push_str("<input type=\"text\" id=\"new-file-name\" name=\"name\" aria-label=\"New file name\" placeholder=\"filename.md\" required class=\"input input-bordered input-xs flex-1 bg-base-100\" />");
    html.push_str(
        "<button type=\"submit\" disabled class=\"btn btn-ghost btn-xs font-mono\">create</button>",
    );
    html.push_str("</form>");
    html.push_str("</div>");
    html.push_str(
        "<p id=\"new-file-status\" role=\"status\" class=\"px-3 text-xs text-error\"></p>",
    );
    html.push_str("</div>");

    // File list card
    html.push_str("<div class=\"card bg-base-200 border border-base-300 mt-4\"><div class=\"px-3 py-2 border-b border-base-300 text-sm font-bold\">Files</div>");

    // Search/filter bar — server-side search via JS
    let search_value = page.search.as_deref().map(html_escape).unwrap_or_default();
    let show_deleted_checked = if page.show_deleted { " checked" } else { "" };
    html.push_str("<div class=\"flex items-center gap-2 px-3 py-2 border-b border-base-300\" id=\"file-filter\">");
    let _ = write!(
        html,
        "<input type=\"text\" id=\"file-search\" aria-label=\"Search files\" class=\"input input-bordered input-xs flex-1 bg-base-100\" name=\"search\" \
         placeholder=\"search files & tags...\" autocomplete=\"off\" \
         value=\"{}\" />",
        search_value
    );
    html.push_str("<label class=\"flex items-center gap-1 text-xs whitespace-nowrap cursor-pointer\"><input type=\"checkbox\" id=\"show-auto\" class=\"checkbox checkbox-xs\" aria-label=\"Show auto and archive files\" /> show auto/archive</label>");
    // Sort + origin filter (#4973): a plain GET form to /files so sorting
    // and filtering by origin node and upload time work without JS.
    let sort_current = page.sort.as_deref().unwrap_or("");
    let origin_value = page
        .origin_filter
        .as_deref()
        .map(html_escape)
        .unwrap_or_default();
    html.push_str("<form method=\"get\" action=\"/files\" class=\"flex items-center gap-1\">");
    // Preserve the current search + show-deleted state across this GET
    // submit (Codex review, PR #5191): without these hidden fields,
    // applying a sort/origin silently cleared the other constraints.
    if !search_value.is_empty() {
        let _ = write!(
            html,
            "<input type=\"hidden\" name=\"search\" value=\"{}\" />",
            search_value
        );
    }
    if page.show_deleted {
        html.push_str("<input type=\"hidden\" name=\"show_deleted\" value=\"true\" />");
    }
    html.push_str("<select id=\"file-sort\" name=\"sort\" aria-label=\"Sort files\" class=\"select select-bordered select-xs bg-base-100\">");
    for (value, label) in [
        ("", "sort: default"),
        ("uploaded", "sort: upload time"),
        ("origin", "sort: origin node"),
    ] {
        let selected = if value == sort_current {
            " selected"
        } else {
            ""
        };
        let _ = write!(
            html,
            "<option value=\"{}\"{}>{}</option>",
            value, selected, label
        );
    }
    html.push_str("</select>");
    let _ = write!(
        html,
        "<input type=\"text\" id=\"file-origin\" name=\"origin\" aria-label=\"Filter by origin node\" class=\"input input-bordered input-xs w-28 bg-base-100\" placeholder=\"origin / unknown\" value=\"{}\" />",
        origin_value
    );
    html.push_str(
        "<button type=\"submit\" class=\"btn btn-ghost btn-xs font-mono\">apply</button>",
    );
    html.push_str("</form>");
    let _ = write!(
        html,
        "<label class=\"flex items-center gap-1 text-xs whitespace-nowrap cursor-pointer\"><input type=\"checkbox\" id=\"show-deleted\" name=\"show_deleted\" value=\"true\" aria-label=\"Show deleted files\" class=\"checkbox checkbox-xs\"{} /> show deleted</label>",
        show_deleted_checked
    );
    html.push_str("</div>");

    // Keep the form and its live status outside the volatile list. Search,
    // pagination and tag notifications replace only the rows below.
    html.push_str(
        r#"<div id="bulk-action-bar" role="group" aria-label="Selected file actions" hidden>
          <div class="bulk-heading">
            <strong id="bulk-count">0 selected</strong>
            <button type="button" class="btn btn-ghost btn-sm" aria-label="Clear file selection" onclick="window.idApp?.bulkClearSelection?.()">Clear</button>
          </div>
          <div class="bulk-fields">
            <input type="text" id="bulk-tag-key" aria-label="Bulk tag key" class="input input-sm bg-base-100" placeholder="Tag key" />
            <input type="text" id="bulk-tag-value" aria-label="Bulk tag value" class="input input-sm bg-base-100" placeholder="Value (optional)" />
            <button type="button" class="btn btn-sm btn-outline" aria-label="Add bulk tag" onclick="window.idApp?.bulkAddTag?.()">Add tag</button>
          </div>
          <div class="bulk-fields">
            <input type="text" id="bulk-send-dest" aria-label="Destination server node ID" class="input input-sm bg-base-100" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="Destination node ID" />
            <button type="button" class="btn btn-sm btn-outline" aria-label="Send selected files to server" onclick="window.idApp?.bulkSendToServer?.()">Send to server</button>
          </div>
        </div>
        <div id="bulk-feedback">
          <p id="bulk-status" role="status" aria-atomic="true"></p>
          <button type="button" id="bulk-stop" class="btn btn-sm btn-outline" hidden>Stop after current file</button>
          <details id="bulk-receipts" hidden><summary>File results</summary><ol></ol></details>
        </div>"#,
    );

    // Inner content (list + pagination) — replaceable via SPA navigation
    html.push_str("<div id=\"file-list-content\">");
    html.push_str(&render_file_list_content(page));
    html.push_str("</div>");

    html.push_str("</div>"); // card

    html
}

/// Render just the file list items and pagination controls.
///
/// This is the replaceable inner content of the file list card.
/// Used by `/api/files` for search and pagination partial updates.
pub fn render_file_list_content(page: &FileListPage) -> String {
    let files = &page.files;
    let mut html = String::with_capacity(2048);

    if files.is_empty() {
        if page.search.is_some() {
            html.push_str("<p class=\"text-muted p-4\">No files match your search.</p>");
        } else {
            html.push_str("<p class=\"text-muted p-4\">No files stored yet.</p>");
        }
    } else {
        html.push_str("<ul class=\"list-none m-0 p-0\">");
        for file in files {
            let name_escaped = html_escape(&file.name);
            let display_name_escaped = file
                .display_name
                .as_deref()
                .map_or_else(|| name_escaped.clone(), html_escape);
            let hash_escaped = html_escape(&file.hash);
            let short_hash = &file.hash[..12.min(file.hash.len())];

            let kind_attr = match file.kind {
                FileKind::Primary => "primary",
                FileKind::Auto => "auto",
                FileKind::Archive => "archive",
            };

            // Deleted class
            let deleted_class = if file.is_deleted { " file-deleted" } else { "" };

            // Badge text
            let badge = match &file.kind {
                FileKind::Auto => {
                    let parent = file.parent_name.as_deref().unwrap_or("?");
                    format!(
                        "<span class=\"file-badge-auto\">auto: {}</span>",
                        html_escape(parent)
                    )
                }
                FileKind::Archive => {
                    let parent = file.parent_name.as_deref().unwrap_or("?");
                    format!(
                        "<span class=\"file-badge-archive\">archive: {}</span>",
                        html_escape(parent)
                    )
                }
                FileKind::Primary => String::new(),
            };

            // Deleted badge
            let deleted_badge = if file.is_deleted {
                "<span class=\"file-badge-deleted\">deleted</span>".to_owned()
            } else {
                String::new()
            };

            // Tag pills — user-visible tags (values truncated at 256 chars)
            let mut tag_pills = String::new();
            for (key, value) in &file.tags {
                let key_esc = html_escape(key);
                match value {
                    Some(v) => {
                        // Truncate on a char boundary: a raw &v[..256] slice
                        // panics when byte 256 splits a multi-byte character
                        // (#815). The CLI's helper already handles this.
                        let truncated = id_core::text::truncate_on_char_boundary(
                            v,
                            id_store::tags::TAG_DISPLAY_MAX_BYTES,
                        );
                        let val_esc = html_escape(&truncated);
                        let _ = write!(
                            tag_pills,
                            "<span class=\"tag-pill\" data-key=\"{}\" data-value=\"{}\">{}: {}</span>",
                            key_esc,
                            html_escape(v),
                            key_esc,
                            val_esc
                        );
                    }
                    None => {
                        let _ = write!(
                            tag_pills,
                            "<span class=\"tag-pill\" data-key=\"{}\">{}</span>",
                            key_esc, key_esc
                        );
                    }
                }
            }
            let tags_html = if tag_pills.is_empty() {
                String::new()
            } else {
                format!("<span class=\"flex gap-1 flex-wrap\">{}</span>", tag_pills)
            };

            // Origin + upload time (#4973): origin is the node that first
            // wrote the file (`unknown` when unrecorded). A locally created
            // file carries the full ~60-char node id here; rendering it in
            // full leaves no flex space and the filename link — the row's
            // only shrinkable item via min-w-0 — collapses to zero width
            // (#15146). Show the same 12-char short form as the content
            // hash; the full id stays in `title`. The span itself is
            // shrinkable (min-w-0 truncate) so no metadata combination can
            // zero the link again.
            let origin_str = file.origin_node.as_deref().unwrap_or("unknown");
            let short_origin: String = origin_str.chars().take(12).collect();
            let uploaded_str = file
                .created_at
                .map(format_unix_timestamp)
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| "unknown".to_owned());
            let origin_html = format!(
                "<span class=\"text-base-content/40 whitespace-nowrap text-xs min-w-0 truncate\" title=\"{}\">origin {} \u{00b7} uploaded {}</span>",
                html_escape(origin_str),
                html_escape(&short_origin),
                uploaded_str
            );

            // Timestamp display — prefer modified_at, fall back to created_at, then tag-parsed
            let display_ts = file.modified_at.or(file.created_at).or(file.timestamp);
            let date_str = display_ts.map(format_unix_timestamp).unwrap_or_default();
            let date_html = if date_str.is_empty() {
                String::new()
            } else {
                format!(
                    "<span class=\"text-base-content/40 whitespace-nowrap text-xs\">{}</span>",
                    date_str
                )
            };

            // Use /edit/{name} link for primary files, /hash/{hash} for others
            let href = match file.kind {
                FileKind::Primary => format!("/edit/{}", urlencoding::encode(&file.name)),
                _ => format!("/hash/{}", hash_escaped),
            };

            let _ = write!(
                html,
                "<li class=\"file-item flex items-center gap-2 px-3 py-1.5 border-b border-base-300 hover:bg-base-200 text-xs{}\" data-kind=\"{}\" data-name=\"{}\">\
                    <input type=\"checkbox\" class=\"file-select checkbox checkbox-xs\" aria-label=\"Select file {}\" data-name=\"{}\" />\
                    <span class=\"text-primary/50\">[F]</span>\
                    <a class=\"font-bold hover:text-primary truncate flex-auto min-w-0\" href=\"{}\" data-nav>{}</a>\
                    {}{}{}{}{}\
                    <code class=\"font-mono text-base-content/40\">{}</code>\
                </li>",
                deleted_class,
                kind_attr,
                name_escaped,
                name_escaped,
                name_escaped,
                href,
                display_name_escaped,
                badge,
                deleted_badge,
                tags_html,
                date_html,
                origin_html,
                short_hash,
            );
        }
        html.push_str("</ul>");
    }

    // Pagination controls
    let per_page = page.per_page.max(1);
    let total_pages = page.total.saturating_add(per_page.saturating_sub(1)) / per_page;
    if total_pages > 1 {
        let search_param = page
            .search
            .as_deref()
            .map(|s| format!("&search={}", urlencoding::encode(s)))
            .unwrap_or_default();
        let sort_param = page
            .sort
            .as_deref()
            .map(|s| format!("&sort={}", urlencoding::encode(s)))
            .unwrap_or_default();
        let origin_param = page
            .origin_filter
            .as_deref()
            .map(|s| format!("&origin={}", urlencoding::encode(s)))
            .unwrap_or_default();
        let search_param = format!("{search_param}{sort_param}{origin_param}");

        html.push_str("<div class=\"flex items-center justify-between px-3 py-2 border-t border-base-300 text-xs\">");

        // Info text
        // Display arithmetic must be saturating (#1472): paginate() echoes
        // the requested page unclamped, so page can be usize::MAX here.
        // An out-of-range page has no files; pin its range to 0-0 so the
        // rendered range never inverts and never exceeds the total.
        let (start, end) = if page.files.is_empty() {
            (0, 0)
        } else {
            let start = page
                .page
                .saturating_sub(1)
                .saturating_mul(page.per_page)
                .saturating_add(1)
                .min(page.total);
            let end = start
                .saturating_add(page.files.len())
                .saturating_sub(1)
                .min(page.total);
            (start, end)
        };
        let _ = write!(
            html,
            "<span class=\"text-base-content/50\">{}-{} of {}</span>",
            start, end, page.total
        );

        html.push_str("<span class=\"flex items-center gap-2\">");

        // Previous button
        if page.page > 1 {
            let _ = write!(
                html,
                "<a class=\"btn btn-ghost btn-xs font-mono\" data-page-nav=\"/api/files?page={}&per_page={}{}\" \
                 data-target=\"#file-list-content\">&laquo; prev</a>",
                page.page - 1,
                page.per_page,
                search_param
            );
        } else {
            html.push_str(
                "<span class=\"btn btn-ghost btn-xs font-mono opacity-30\">&laquo; prev</span>",
            );
        }

        // Page indicator
        let _ = write!(
            html,
            "<span class=\"text-base-content/50\">{} / {}</span>",
            page.page, total_pages
        );

        // Next button
        if page.page < total_pages {
            let _ = write!(
                html,
                "<a class=\"btn btn-ghost btn-xs font-mono\" data-page-nav=\"/api/files?page={}&per_page={}{}\" \
                 data-target=\"#file-list-content\">next &raquo;</a>",
                page.page + 1,
                page.per_page,
                search_param
            );
        } else {
            html.push_str(
                "<span class=\"btn btn-ghost btn-xs font-mono opacity-30\">next &raquo;</span>",
            );
        }

        html.push_str("</span>"); // pagination-btns
        html.push_str("</div>"); // file-pagination
    }

    html
}

/// Whether the download menu may offer the ProseMirror JSON action.
///
/// Plain-text and raw documents have no ProseMirror document to serialise,
/// so the action is absent rather than producing an unrelated payload.
#[must_use]
pub const fn render_editor_offers_json(mode: ContentMode) -> bool {
    matches!(mode, ContentMode::Rich | ContentMode::Markdown)
}

/// The download menu items, in menu order.
///
/// The three downloads are distinct by construction: the saved copy is a
/// blob link carrying the saved hash and no API format, the current buffer
/// is the `raw` API format with no link, and the ProseMirror JSON action is
/// the `json` API format offered only where a ProseMirror document exists.
#[must_use]
fn download_menu_items(hash_escaped: &str, name_escaped: &str, include_json: bool) -> String {
    const ITEM: &str =
        "px-3 py-1 text-xs hover:bg-base-300 cursor-pointer text-left whitespace-nowrap";
    let mut html = String::with_capacity(512);

    if !hash_escaped.is_empty() {
        let _ = writeln!(
            html,
            "                    <a class=\"{ITEM} block\" data-dl-action=\"saved\" href=\"/blob/{hash_escaped}\" download=\"{name_escaped}\">saved ({hash_escaped})</a>"
        );
    }
    let _ = writeln!(
        html,
        "                    <button class=\"{ITEM}\" data-dl-format=\"raw\">current</button>"
    );
    if include_json {
        let _ = writeln!(
            html,
            "                    <button class=\"{ITEM}\" data-dl-format=\"json\">pm json</button>"
        );
    }
    html
}

/// Render the editor view for a document.
///
/// # Arguments
///
/// * `doc_id` - Document identifier (usually the hash)
/// * `name` - Human-readable document name (used for mode detection)
/// * `content` - Initial document content (HTML)
///
/// # Returns
///
/// HTML fragment for the editor.
pub fn render_editor(doc_id: &str, name: &str, content: &str, hash: &str) -> String {
    render_editor_mode(doc_id, name, content, hash, ContentMode::Rich)
}

/// Render the editor with the document's content mode, so the download menu
/// offers only actions the document can honour.
pub fn render_editor_mode(
    doc_id: &str,
    name: &str,
    content: &str,
    hash: &str,
    mode: ContentMode,
) -> String {
    let doc_id_escaped = html_escape(doc_id);
    let hash_escaped = html_escape(hash);
    let name_escaped = html_escape(name);
    // URL-encode the filename for WebSocket query parameter
    let name_urlencoded = urlencoding::encode(name);
    let edit_url = format!("/edit/{}", doc_id_escaped);

    let mut html = String::with_capacity(2048);
    html.push_str("<div class=\"editor-page\">\n");

    // Inline header - in normal flow at top, floats on scroll
    html.push_str("    <div class=\"editor-inline-header\" id=\"editor-header\">\n");
    let _ = write!(
        html,
        "        <span class=\"font-bold truncate flex items-center gap-2\"><img class=\"id-mark\" data-mark-img src=\"/assets/mark-green.png\" alt=\"\" width=\"28\" height=\"28\"><span class=\"truncate\"><a href=\"/\" data-nav>id</a> // <a href=\"{}\" class=\"hover:text-primary\">{}</a></span></span>\n",
        edit_url, name_escaped
    );
    html.push_str("        <nav class=\"flex items-center gap-3\">\n");
    html.push_str(
        "            <span class=\"editor-status\" id=\"editor-status\">connecting...</span>\n",
    );
    // Save button
    html.push_str("            <button class=\"btn btn-ghost btn-xs font-mono\" id=\"save-btn\" title=\"Save (Ctrl+S)\" aria-label=\"Save document\" onclick=\"window.idApp?.triggerSave?.()\" disabled>save</button>\n");
    // Download dropdown
    html.push_str("            <span class=\"relative\" id=\"download-dropdown\">\n");
    html.push_str("                <button class=\"btn btn-ghost btn-xs font-mono\" id=\"download-btn\" title=\"Download\" aria-label=\"Download\" aria-haspopup=\"true\" aria-expanded=\"false\" aria-controls=\"download-menu\">dl</button>\n");
    html.push_str("                <span class=\"dropdown-menu\" id=\"download-menu\">\n");
    html.push_str(&download_menu_items(
        &hash_escaped,
        &name_escaped,
        render_editor_offers_json(mode),
    ));
    html.push_str("                </span>\n");
    html.push_str("            </span>\n");
    // Rename button
    html.push_str("            <button class=\"btn btn-ghost btn-xs font-mono\" id=\"rename-btn\" title=\"Rename file\" aria-label=\"Rename file\" onclick=\"window.idApp?.renameFile?.()\" disabled>rename</button>\n");
    // Copy button
    html.push_str("            <button class=\"btn btn-ghost btn-xs font-mono\" id=\"copy-btn\" title=\"Copy file\" aria-label=\"Copy file\" onclick=\"window.idApp?.copyFile?.()\">copy</button>\n");
    html.push_str("            <a href=\"/files\" data-nav>files</a>\n");
    html.push_str("            <a href=\"/peers\" data-nav>peers</a>\n");
    html.push_str("            <a href=\"/blocks\" data-nav>blocks</a>\n");
    html.push_str("            <a href=\"/settings\" data-nav>settings</a>\n");
    html.push_str("            <span class=\"flex items-center gap-1\">\n");
    html.push_str("                <button class=\"theme-btn\" data-theme=\"sneak\" title=\"Sneak theme\" aria-label=\"Sneak theme\"></button>\n");
    html.push_str("                <button class=\"theme-btn\" data-theme=\"arch\" title=\"Arch theme\" aria-label=\"Arch theme\"></button>\n");
    html.push_str("                <button class=\"theme-btn\" data-theme=\"mech\" title=\"Mech theme\" aria-label=\"Mech theme\"></button>\n");
    html.push_str("            </span>\n");
    html.push_str("        </nav>\n");
    html.push_str("    </div>\n");

    // Tag panel — inline tag display and editing for this file
    html.push_str("    <div class=\"flex items-center gap-2 px-3 py-1 bg-base-200 border-b border-base-300 text-xs\" id=\"editor-tag-panel\" data-filename=\"");
    html.push_str(name_urlencoded.as_ref());
    html.push_str("\">\n");
    html.push_str("        <span class=\"font-bold text-base-content/50\">tags:</span>\n");
    html.push_str("        <span class=\"flex gap-1 flex-wrap\" id=\"editor-tag-list\"></span>\n");
    html.push_str("        <span class=\"flex items-center gap-1\" id=\"tag-add-inline\">\n");
    html.push_str("            <input type=\"text\" id=\"tag-add-key\" aria-label=\"Tag key\" class=\"input input-bordered input-xs w-20 bg-base-100\" placeholder=\"key\" />\n");
    html.push_str("            <input type=\"text\" id=\"tag-add-value\" aria-label=\"Tag value\" class=\"input input-bordered input-xs w-20 bg-base-100\" placeholder=\"value\" />\n");
    html.push_str("            <button class=\"btn btn-ghost btn-xs font-mono\" title=\"Add tag\" aria-label=\"Add tag\" onclick=\"window.idApp?.addTagInline?.()\">+</button>\n");
    html.push_str("        </span>\n");
    html.push_str("    </div>\n");

    let _ = write!(
        html,
        "    <div class=\"editor-wrapper\" id=\"editor-container\" data-doc-id=\"{}\" data-filename=\"{}\" data-hash=\"{}\">\n        <div id=\"editor\">{}</div>\n    </div>\n",
        doc_id_escaped, name_urlencoded, hash_escaped, content
    );

    // Inline footer - at end of document
    html.push_str("    <div class=\"editor-inline-footer flex items-center gap-2 px-3 py-1 bg-base-100 border-t border-base-300 text-xs\">\n");
    html.push_str(
        "        <a href=\"#\" id=\"back-link\" class=\"back-link disabled\">&larr; back</a>",
    );
    html.push_str(" <span class=\"text-base-content/30\">|</span> ");
    html.push_str("<a href=\"/\" class=\"hover:text-primary\" data-nav>id v0.1.0</a>");
    html.push_str(" <span class=\"text-base-content/30\">|</span> ");
    html.push_str("<a href=\"#\" class=\"hover:text-primary\" onclick=\"window.cycleTheme?.(); return false;\"><kbd>Alt+T</kbd> <span>theme</span></a>\n");
    html.push_str(" <span class=\"text-base-content/30\">|</span> ");
    html.push_str("<span><kbd>Alt+Z</kbd> <span>wrap</span></span>");
    html.push_str(" <span class=\"text-base-content/30\">|</span> ");
    html.push_str("<span><kbd>Alt+L</kbd> <span>lines</span></span>");
    html.push_str(" <span class=\"text-base-content/30\">|</span> ");
    html.push_str("<span><kbd>Ctrl+F</kbd> <span>find</span></span>");
    html.push_str(" <span class=\"text-base-content/30\">|</span> ");
    html.push_str("<span><kbd>Ctrl+G</kbd> <span>go to line</span></span>\n");
    html.push_str("    </div>\n");

    html.push_str("</div>\n");

    html
}

/// Render a complete editor page with custom header.
///
/// # Arguments
///
/// * `doc_id` - Document identifier (hash)
/// * `name` - Human-readable document name
/// * `content` - Initial document content (HTML)
/// * `assets` - Asset URLs
///
/// # Returns
///
/// A complete HTML document for the editor.
pub fn render_editor_page(
    doc_id: &str,
    name: &str,
    content: &str,
    hash: &str,
    assets: &AssetUrls,
) -> String {
    render_editor_page_mode(doc_id, name, content, hash, ContentMode::Rich, assets)
}

/// Render a complete editor page with the document's content mode.
pub fn render_editor_page_mode(
    doc_id: &str,
    name: &str,
    content: &str,
    hash: &str,
    mode: ContentMode,
    assets: &AssetUrls,
) -> String {
    let name_escaped = html_escape(name);
    let editor_content = render_editor_mode(doc_id, name, content, hash, mode);

    let mut html = String::with_capacity(4096);

    html.push_str("<!DOCTYPE html>\n<html lang=\"en\" data-theme=\"sneak\">\n<head>\n");
    html.push_str("    <meta charset=\"UTF-8\">\n");
    html.push_str("    <link rel=\"icon\" type=\"image/png\" href=\"/assets/mark-green.png\">\n");
    html.push_str("    <link rel=\"apple-touch-icon\" href=\"/assets/mark-green.png\">\n");
    html.push_str(
        "    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n",
    );
    let _ = write!(html, "    <title>{} - id</title>\n", name_escaped);
    let _ = write!(
        html,
        "    <link rel=\"stylesheet\" href=\"{}\">\n",
        assets.styles_css
    );
    let _ = write!(
        html,
        "    <script type=\"module\" src=\"{}\"></script>\n",
        assets.main_js
    );
    html.push_str("\n</head>\n<body class=\"crt-scanlines crt-flicker\">\n");
    html.push_str("    <main class=\"min-h-screen editor-main\" id=\"main\">\n");
    html.push_str(&editor_content);
    html.push_str("    </main>\n");
    html.push_str("</body>\n</html>");

    html
}

/// Render the media viewer for images, video, audio, and PDF.
///
/// # Arguments
///
/// * `doc_id` - Document identifier (hash) for blob URL
/// * `name` - Human-readable file name
/// * `media_type` - Type of media to render
///
/// # Returns
///
/// HTML fragment for the media viewer.
pub fn render_media_viewer(doc_id: &str, name: &str, media_type: MediaType) -> String {
    let doc_id_escaped = html_escape(doc_id);
    let name_escaped = html_escape(name);
    let name_urlencoded = urlencoding::encode(name);
    let blob_url = format!("/blob/{}?filename={}", doc_id_escaped, name_urlencoded);

    let mut html = String::with_capacity(1024);
    html.push_str("<div class=\"card bg-base-200 border border-base-300\">\n");
    let _ = write!(
        html,
        "    <div class=\"px-3 py-2 border-b border-base-300 text-sm font-bold\">{}</div>\n",
        name_escaped
    );
    html.push_str("    <div class=\"media-viewer\">\n");

    match media_type {
        MediaType::Image => {
            let _ = write!(
                html,
                "        <img src=\"{}\" alt=\"{}\" class=\"media-content\" />\n",
                blob_url, name_escaped
            );
        }
        MediaType::Video => {
            let _ = write!(
                html,
                "        <video src=\"{}\" controls class=\"media-content\">\n            Your browser does not support the video tag.\n        </video>\n",
                blob_url
            );
        }
        MediaType::Audio => {
            let _ = write!(
                html,
                "        <audio src=\"{}\" controls class=\"media-content\">\n            Your browser does not support the audio tag.\n        </audio>\n",
                blob_url
            );
        }
        MediaType::Pdf => {
            let _ = write!(
                html,
                "        <embed src=\"{}\" type=\"application/pdf\" class=\"media-content media-pdf\" />\n",
                blob_url
            );
        }
    }

    html.push_str("    </div>\n");
    html.push_str("    <div class=\"flex justify-between mt-4 viewer-actions\" data-filename=\"");
    html.push_str(name_urlencoded.as_ref());
    html.push_str("\">\n");
    html.push_str("        <a href=\"/\" data-nav class=\"text-muted\">&larr; back to files</a>\n");
    html.push_str("        <span class=\"viewer-btns flex items-center gap-2\">\n");
    html.push_str("            <button class=\"btn btn-ghost btn-xs font-mono\" id=\"rename-btn\" title=\"Rename file\" aria-label=\"Rename file\" onclick=\"window.idApp?.renameFile?.()\">rename</button>\n");
    html.push_str("            <button class=\"btn btn-ghost btn-xs font-mono\" id=\"copy-btn\" title=\"Copy file\" aria-label=\"Copy file\" onclick=\"window.idApp?.copyFile?.()\">copy</button>\n");
    let _ = write!(
        html,
        "            <a href=\"{}\" download=\"{}\" class=\"btn btn-primary btn-xs font-mono\">Download</a>\n",
        blob_url, name_escaped
    );
    html.push_str("        </span>\n");
    html.push_str("    </div>\n");
    html.push_str("</div>\n");

    html
}

/// Render the binary file viewer with download option.
///
/// Shown for files that cannot be displayed in the browser.
///
/// # Arguments
///
/// * `doc_id` - Document identifier (hash) for blob URL
/// * `name` - Human-readable file name
///
/// # Returns
///
/// HTML fragment for the binary viewer.
pub fn render_binary_viewer(doc_id: &str, name: &str) -> String {
    let doc_id_escaped = html_escape(doc_id);
    let name_escaped = html_escape(name);
    let name_urlencoded = urlencoding::encode(name);
    let blob_url = format!("/blob/{}?filename={}", doc_id_escaped, name_urlencoded);

    let mut html = String::with_capacity(512);
    html.push_str("<div class=\"card bg-base-200 border border-base-300\">\n");
    let _ = write!(
        html,
        "    <div class=\"px-3 py-2 border-b border-base-300 text-sm font-bold\">{}</div>\n",
        name_escaped
    );
    html.push_str("    <div class=\"binary-viewer\">\n");
    html.push_str(
        "        <p class=\"text-muted\">This file cannot be displayed in the browser.</p>\n",
    );
    html.push_str("        <p class=\"text-muted\">Download it to view with an appropriate application.</p>\n");
    html.push_str("    </div>\n");
    html.push_str("    <div class=\"flex justify-between mt-4 viewer-actions\" data-filename=\"");
    html.push_str(name_urlencoded.as_ref());
    html.push_str("\">\n");
    html.push_str("        <a href=\"/\" data-nav class=\"text-muted\">&larr; back to files</a>\n");
    html.push_str("        <span class=\"viewer-btns flex items-center gap-2\">\n");
    html.push_str("            <button class=\"btn btn-ghost btn-xs font-mono\" id=\"rename-btn\" title=\"Rename file\" aria-label=\"Rename file\" onclick=\"window.idApp?.renameFile?.()\">rename</button>\n");
    html.push_str("            <button class=\"btn btn-ghost btn-xs font-mono\" id=\"copy-btn\" title=\"Copy file\" aria-label=\"Copy file\" onclick=\"window.idApp?.copyFile?.()\">copy</button>\n");
    let _ = write!(
        html,
        "            <a href=\"{}\" download=\"{}\" class=\"btn btn-primary btn-xs font-mono\">Download</a>\n",
        blob_url, name_escaped
    );
    html.push_str("        </span>\n");
    html.push_str("    </div>\n");
    html.push_str("</div>\n");

    html
}

/// Render the settings page.
pub fn render_settings(node_id: &str) -> String {
    let node_id_escaped = html_escape(node_id);

    let mut html = String::with_capacity(2048);
    html.push_str("<div class=\"card bg-base-200 border border-base-300\">\n");
    html.push_str(
        "    <div class=\"px-3 py-2 border-b border-base-300 text-sm font-bold\">Settings</div>\n",
    );
    html.push_str("    <div class=\"p-4\">\n");

    // Client Identity section (#1792): the client id is issued by the
    // server at registration and persisted in localStorage by the web
    // client, so it is stable across in-site navigation;
    // initSettingsIdentity fills the element in.
    html.push_str("        <h3>Client Identity</h3>\n");
    html.push_str("        <p class=\"text-muted mb-4\">Your client ID identifies this browser to other clients.</p>\n");
    html.push_str("        <code id=\"client-id-value\" class=\"font-mono text-base-content/40 break-all\">Not registered yet</code>\n");
    html.push_str("        \n");

    // Display Name section (client identity): shown under the client id,
    // above theme selection (#1792).
    html.push_str("        <h3 class=\"mt-8\">Display Name</h3>\n");
    html.push_str("        <p class=\"text-muted mb-4\">Set a name that appears on your cursor when collaborating.</p>\n");
    html.push_str("        <div class=\"flex gap-2 items-center\">\n");
    html.push_str("            <input type=\"text\" id=\"display-name-input\" aria-label=\"Display name\" class=\"input input-sm input-bordered w-48\" placeholder=\"Anonymous\" />\n");
    html.push_str("            <button id=\"display-name-save\" class=\"btn btn-sm btn-primary\">Save</button>\n");
    html.push_str(
        "            <span id=\"display-name-status\" class=\"text-muted text-sm\"></span>\n",
    );
    html.push_str("        </div>\n");
    html.push_str("        <p id=\"display-name-warning\" class=\"text-warning text-xs mt-1 hidden\">Long names may be truncated.</p>\n");
    html.push_str("        \n");

    html.push_str("        <h3 class=\"mt-8\">Node Identity</h3>\n");
    html.push_str("        <p class=\"text-muted mb-4\">Your node ID is used by peers to connect to you.</p>\n");
    let _ = write!(
        html,
        "        <code id=\"node-id\" class=\"font-mono text-base-content/40 break-all\">{}</code>\n",
        node_id_escaped
    );
    html.push_str("        \n");
    html.push_str("        <h3 class=\"mt-8\">Theme</h3>\n");
    html.push_str("        <p class=\"text-muted mb-4\">Choose your preferred visual theme.</p>\n");
    html.push_str("        <div class=\"flex gap-4\">\n");
    html.push_str("            <button class=\"theme-btn theme-choice theme-choice-sneak\" data-theme=\"sneak\" aria-label=\"Sneak theme\" title=\"Sneak theme\"><span class=\"theme-dot\" aria-hidden=\"true\"></span><span class=\"theme-label\">Sneak</span></button>\n");
    html.push_str("            <button class=\"theme-btn theme-choice theme-choice-arch\" data-theme=\"arch\" aria-label=\"Arch theme\" title=\"Arch theme\"><span class=\"theme-dot\" aria-hidden=\"true\"></span><span class=\"theme-label\">Arch</span></button>\n");
    html.push_str("            <button class=\"theme-btn theme-choice theme-choice-mech\" data-theme=\"mech\" aria-label=\"Mech theme\" title=\"Mech theme\"><span class=\"theme-dot\" aria-hidden=\"true\"></span><span class=\"theme-label\">Mech</span></button>\n");
    html.push_str("        </div>\n");
    html.push_str("        \n");

    // Mark Color section: the eight ID mark colorways (green default),
    // wired by the mark-btn delegation in main.ts and persisted by
    // mark-color.ts in localStorage, the same store as the theme choice.
    html.push_str("        <h3 class=\"mt-8\">Mark Color</h3>\n");
    html.push_str("        <p class=\"text-muted mb-4\">Choose the color of the ID mark. Green is the default.</p>\n");
    html.push_str("        <div class=\"flex gap-4 flex-wrap\">\n");
    for (color, label) in [
        ("green", "Green (default)"),
        ("cyan", "Cyan"),
        ("orange", "Orange"),
        ("purple", "Purple"),
        ("red", "Red"),
        ("yellow", "Yellow"),
        ("pink", "Pink"),
        ("white", "White"),
    ] {
        let _ = write!(
            html,
            "            <button class=\"mark-btn mark-choice\" data-mark-color=\"{color}\" aria-label=\"{label} mark\" title=\"{label} mark\"><img class=\"mark-choice-img\" src=\"/assets/mark-{color}.png\" alt=\"\" width=\"40\" height=\"40\"><span class=\"mark-label\">{label}</span></button>\n"
        );
    }
    html.push_str("        </div>\n");
    html.push_str("        \n");
    html.push_str(r#"
        <section class="mt-8" aria-labelledby="server-opener-heading">
            <h3 id="server-opener-heading">Open another ID server</h3>
            <p class="text-muted mb-4">The other server opens in a new tab. Your drafts and sign-in stay here.</p>
            <form data-server-opener class="flex flex-wrap gap-2 items-center">
                <label for="server-opener-origin">Server address</label>
                <input id="server-opener-origin" data-server-origin inputmode="url" autocomplete="off"
                    spellcheck="false" required maxlength="512" placeholder="https://id.example"
                    class="input input-sm input-bordered max-w-full" />
                <button class="btn btn-sm" type="submit">Review address</button>
                <a data-server-open target="_blank" rel="noopener noreferrer" referrerpolicy="no-referrer"
                    class="btn btn-sm" hidden></a>
                <p data-server-status role="status" class="text-sm break-all"></p>
            </form>
        </section>
    "#);

    // Editor Preferences section (#26267): theme/wrap/cursor controls
    // wired by initEditorPreferences in main.ts, backed by the
    // settings-identity.ts storage record. The theme select mirrors the
    // Theme buttons above (setTheme keeps both in sync).
    html.push_str("        <h3 class=\"mt-8\">Editor Preferences</h3>\n");
    html.push_str("        <p class=\"text-muted mb-4\">Editor defaults for this browser. Changes apply immediately and are saved automatically.</p>\n");
    html.push_str("        <div class=\"flex gap-2 items-center mb-2\">\n");
    html.push_str("            <label for=\"editor-pref-theme\">Theme</label>\n");
    html.push_str("            <select id=\"editor-pref-theme\" class=\"select select-sm select-bordered w-48\">\n");
    html.push_str("                <option value=\"sneak\">Sneak</option>\n");
    html.push_str("                <option value=\"arch\">Arch</option>\n");
    html.push_str("                <option value=\"mech\">Mech</option>\n");
    html.push_str("            </select>\n");
    html.push_str("        </div>\n");
    html.push_str("        <div class=\"flex gap-2 items-center mb-2\">\n");
    html.push_str("            <input type=\"checkbox\" id=\"editor-pref-wrap\" class=\"checkbox checkbox-sm\" />\n");
    html.push_str("            <label for=\"editor-pref-wrap\">Word wrap in the editor</label>\n");
    html.push_str("        </div>\n");
    html.push_str("        <div class=\"flex gap-2 items-center\">\n");
    html.push_str("            <label for=\"editor-pref-cursor\">Cursor</label>\n");
    html.push_str("            <select id=\"editor-pref-cursor\" class=\"select select-sm select-bordered w-48\">\n");
    html.push_str("                <option value=\"custom\">App cursor</option>\n");
    html.push_str("                <option value=\"native\">Native caret</option>\n");
    html.push_str("            </select>\n");
    html.push_str("        </div>\n");
    html.push_str("        \n");

    html.push_str("        <h3 class=\"mt-8\">Keyboard Shortcuts</h3>\n");
    html.push_str("        <div class=\"overflow-x-auto max-w-full\">\n");
    html.push_str("        <table class=\"table table-xs\">\n");
    html.push_str("            <tr><td><kbd>Alt+T</kbd></td><td>Cycle themes</td></tr>\n");
    html.push_str(
        "            <tr><td><kbd>Ctrl+S</kbd></td><td>Save document (in editor)</td></tr>\n",
    );
    html.push_str("            <tr><td><kbd>Ctrl+Z</kbd></td><td>Undo (in editor)</td></tr>\n");
    html.push_str("            <tr><td><kbd>Ctrl+Y</kbd></td><td>Redo (in editor)</td></tr>\n");
    html.push_str(
        "            <tr><td><kbd>Alt+Z</kbd></td><td>Toggle word wrap (in editor)</td></tr>\n",
    );
    html.push_str(
        "            <tr><td><kbd>Alt+L</kbd></td><td>Toggle line numbers (in editor)</td></tr>\n",
    );
    html.push_str("        </table>\n");
    html.push_str("        </div>\n");
    html.push_str("    </div>\n");
    html.push_str("</div>");

    html
}

/// Render a browser presentation for the optional multiplayer world.
pub fn render_world_page(assets: &AssetUrls, world_socket: Option<&str>) -> String {
    let content = r#"
<section data-world-app class="space-y-5" aria-labelledby="world-title">
  <nav aria-label="World documents" class="text-sm">
    <a href="/files" data-nav class="link link-primary">Open shared documents (file browser and ProseMirror collaborative editor/viewer)</a>
  </nav>
  <header class="flex flex-wrap items-end justify-between gap-3">
    <div>
      <p class="font-mono text-xs uppercase tracking-widest text-primary">p2p / live session</p>
      <h1 id="world-title" class="text-2xl font-bold">Lobby</h1>
      <p class="text-sm opacity-70">The host is authoritative. Chat and game inputs share one sequenced world.</p>
    </div>
    <output data-world-status role="status" aria-live="polite" class="badge badge-outline">Not connected</output>
  </header>

  <section class="card border border-base-300 bg-base-100 p-4 space-y-3" aria-label="Join world">
    <h2 class="font-bold">Join or invite</h2>
    <label class="form-control max-w-xl">
      <span class="label-text">Display name</span>
      <input data-world-name class="input input-bordered" maxlength="48" autocomplete="nickname" value="guest" aria-label="Display name">
    </label>
    <label class="form-control max-w-xl">
      <span class="label-text">World <span class="opacity-60">(blank for the server's default)</span></span>
      <input data-world-world class="input input-bordered font-mono" maxlength="64" autocomplete="off" placeholder="lobby" pattern="[a-z0-9_-]*" aria-label="World name">
    </label>
    <label class="form-control max-w-xl">
      <span class="label-text">Guest capability</span>
      <input data-world-capability class="input input-bordered font-mono" type="password" autocomplete="off" placeholder="Paste an invite capability" aria-label="Guest capability">
    </label>
    <div class="flex flex-wrap gap-2">
      <button data-world-join class="btn btn-primary" type="button">Join world</button>
      <button data-world-host-view class="btn btn-secondary" type="button">View as host (read-only)</button>
      <button data-world-copy class="btn btn-ghost" type="button">Copy capability</button>
    </div>
    <div data-world-invite-output hidden>
      <p class="text-sm">This bearer capability grants guest access. Share it privately.</p>
    </div>
    <section class="rounded border border-base-300 p-3 space-y-3">
      <h2 class="font-bold">Host controls</h2>
      <div class="flex flex-wrap gap-2">
        <input data-world-admin class="input input-bordered font-mono" type="password" autocomplete="off" aria-label="World admin token" placeholder="World admin token">
        <button data-world-invite class="btn btn-secondary" type="button">Create guest invite</button>
      </div>
    </section>
    <section class="rounded border border-base-300 p-3 space-y-3">
      <h2 class="font-bold">Install or update program</h2>
      <div class="flex flex-wrap items-center gap-2">
        <input data-world-module class="file-input file-input-bordered" type="file" accept=".wasm,application/wasm" aria-label="Wasm world module">
        <input data-world-seed class="input input-bordered w-24" type="number" value="1" aria-label="World seed">
        <button data-world-install class="btn btn-warning" type="button">Install Wasm module</button>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <input data-world-source class="file-input file-input-bordered" type="file" accept=".roc,text/plain" multiple aria-label="World sources">
        <button data-world-compile class="btn btn-warning" type="button">Compile &amp; install Roc sources</button>
      </div>
      <p class="text-xs opacity-60">Choose main.roc and up to 7 additional .roc files. Each file is limited to 128 KiB and all sources together to 256 KiB. Compilation runs on the host (up to 120 seconds).</p>
      <p class="text-xs opacity-60">Uploads run in the host's import-free Wasmtime sandbox. The current world restarts at its module seed.</p>
    </section>
  </section>

  <details data-world-grant-page class="card border border-base-300 bg-base-100 p-4 space-y-3">
    <summary class="cursor-pointer font-bold">My remembered permissions</summary>
    <p data-world-grant-page-status role="status" class="text-sm opacity-70">Expand to review permissions remembered for this client identity.</p>
    <div data-world-grant-page-list class="space-y-3"></div>
    <button data-world-grant-page-refresh class="btn btn-ghost btn-sm self-start" type="button">Refresh</button>
  </details>

  <section class="grid grid-cols-1 gap-4 md:grid-cols-2">
    <div class="card min-w-0 border border-base-300 bg-base-100 p-4 space-y-3">
      <h2 class="font-bold">World view</h2>
      <div data-world-view tabindex="0" aria-label="World screen. Focus here to send keyboard input." class="min-h-32 max-h-[70vh] overflow-auto whitespace-pre-wrap rounded bg-base-200 p-4 font-mono text-lg leading-none" aria-live="polite">Waiting for a world view…</div>
      <p class="text-xs opacity-60">Rendered by the host's world program; clients do not decide authoritative state.</p>
      <div class="flex items-center justify-between">
        <h2 class="font-bold">Records</h2>
        <button data-world-records-refresh class="btn btn-ghost btn-xs" type="button">Refresh</button>
      </div>
      <pre data-world-records class="h-40 overflow-auto rounded bg-base-200 p-3 font-mono text-xs" aria-live="polite">{}</pre>
      <section data-world-working-set class="rounded border border-base-300 p-3 space-y-3" aria-label="Offline working set">
        <h3 class="font-bold">Offline working-set readiness</h3>
        <p class="text-xs opacity-70">While connected, select records to check which authorized records are already saved locally and fit your limits. Offline snapshots remain read-only.</p>
        <label class="form-control">
          <span class="label-text">Record IDs, comma or space separated</span>
          <input data-world-working-set-ids class="input input-bordered input-sm font-mono" type="text" autocomplete="off" aria-label="Offline working-set record IDs" placeholder="note-1 board-2">
        </label>
        <div class="flex flex-wrap gap-2">
          <label class="form-control w-36">
            <span class="label-text">Maximum objects</span>
            <input data-world-working-set-max-objects class="input input-bordered input-sm" type="number" min="0" step="1" value="20" aria-label="Maximum offline working-set objects">
          </label>
          <label class="form-control w-40">
            <span class="label-text">Maximum bytes</span>
            <input data-world-working-set-max-bytes class="input input-bordered input-sm" type="number" min="0" max="786432" step="1" value="786432" aria-label="Maximum offline working-set bytes">
          </label>
          <button data-world-working-set-plan class="btn btn-secondary btn-sm self-end" type="button" disabled>Check readiness</button>
          <button data-world-working-set-forget class="btn btn-ghost btn-sm self-end" type="button">Forget saved working set</button>
        </div>
        <output data-world-working-set-status role="status" aria-live="polite" class="text-sm opacity-70">Join to check current authorization and local availability.</output>
        <ol data-world-working-set-results class="space-y-1 text-sm" aria-live="polite"></ol>
      </section>
      <div class="flex items-center justify-between">
        <h2 class="font-bold">Documents</h2>
        <button data-world-documents-refresh class="btn btn-ghost btn-xs" type="button">Refresh</button>
      </div>
      <input data-world-documents-prefix class="input input-bordered input-xs font-mono" type="text" aria-label="Document name prefix" placeholder="Prefix">
      <div data-world-documents class="space-y-1" aria-live="polite"></div>
      <pre data-world-document class="h-40 overflow-auto rounded bg-base-200 p-3 font-mono text-xs" aria-live="polite"></pre>
      <p class="text-xs opacity-60">Public documents are read-only.</p>
      <p class="text-xs opacity-60">Structured data the program publishes. Mirrors peer-to-peer with
        <code>id world mirror</code>.</p>
    </div>
    <div class="card min-w-0 border border-base-300 bg-base-100 p-4 space-y-3">
      <h2 class="font-bold">Participants</h2>
      <div data-world-participants class="min-h-8" aria-live="polite"></div>
      <h2 class="font-bold">Chat &amp; events</h2>
      <ol data-world-log class="h-48 overflow-auto rounded bg-base-200 p-3 font-mono text-sm" aria-live="polite"></ol>
      <form data-world-chat-form class="flex gap-2">
        <input data-world-chat class="input input-bordered min-w-0 flex-1" maxlength="2048" aria-label="Chat message" placeholder="Say something…">
        <button class="btn btn-primary" type="submit">Chat</button>
      </form>
      <form data-world-input-form class="flex gap-2">
        <input data-world-input class="input input-bordered min-w-0 flex-1 font-mono" maxlength="4096" value="inc" aria-label="Game input">
        <button class="btn btn-secondary" type="submit">Send input</button>
      </form>
    </div>
  </section>
</section>
"#;
    // The frontend connects to the app's configured live channel:
    // the socket travels on the root element as a data attribute
    // (data-world-socket), which world.ts reads instead of a
    // hardcoded path (Codex P1 on #3894). No socket declared: no
    // attribute, and the frontend keeps its historical default.
    let content = match world_socket {
        Some(socket) => content.replacen(
            "data-world-app",
            &format!(
                "data-world-app data-world-socket=\"{}\"",
                html_escape(socket)
            ),
            1,
        ),
        None => content.to_owned(),
    };
    render_page("World", &content, "", assets)
}

/// Render the program-only surface for one hosted world (#2146
/// phase 2): the world program frontend at a program binding's root.
///
/// Unlike the Explorer world page ([`render_world_page`]), this page
/// is a guest surface for exactly one world: the world name is pinned
/// by the server (`data-world-program` on the root element, and the
/// world input is rendered read-only with that name), there is no
/// link into the Explorer file browser, and the host controls (admin
/// token, invite minting, module install) are absent -- a program
/// visitor is a guest, authorized by a guest capability alone. The
/// presentation hooks are the same `data-world-*` contract the
/// trusted presenter in `world.ts` drives, so guest output is
/// rendered as inert text/screen data exactly as on the Explorer
/// page.
pub fn render_program_page(
    assets: &AssetUrls,
    world_name: &str,
    world_socket: Option<&str>,
) -> String {
    let content = r#"
<section data-world-app data-world-program="__WORLD__" class="space-y-5" aria-labelledby="world-title">
  <header class="flex flex-wrap items-end justify-between gap-3">
    <div>
      <p class="font-mono text-xs uppercase tracking-widest text-primary">p2p / live session</p>
      <h1 id="world-title" class="text-2xl font-bold">__WORLD__</h1>
      <p class="text-sm opacity-70">The host is authoritative. Chat and game inputs share one sequenced world.</p>
    </div>
    <output data-world-status role="status" aria-live="polite" class="badge badge-outline">Not connected</output>
  </header>

  <section class="card border border-base-300 bg-base-100 p-4 space-y-3" aria-label="Join world">
    <h2 class="font-bold">Join</h2>
    <label class="form-control max-w-xl">
      <span class="label-text">Display name</span>
      <input data-world-name class="input input-bordered" maxlength="48" autocomplete="nickname" value="guest" aria-label="Display name">
    </label>
    <label class="form-control max-w-xl">
      <span class="label-text">World</span>
      <input data-world-world class="input input-bordered font-mono" maxlength="64" autocomplete="off" value="__WORLD__" readonly aria-label="World name">
    </label>
    <label class="form-control max-w-xl">
      <span class="label-text">Guest capability</span>
      <input data-world-capability class="input input-bordered font-mono" type="password" autocomplete="off" placeholder="Paste an invite capability" aria-label="Guest capability">
    </label>
    <div class="flex flex-wrap gap-2">
      <button data-world-join class="btn btn-primary" type="button">Join world</button>
      <button data-world-copy class="btn btn-ghost" type="button">Copy capability</button>
    </div>
    <div data-world-invite-output hidden>
      <p class="text-sm">This bearer capability grants guest access. Share it privately.</p>
    </div>
  </section>

  <section class="grid gap-4 md:grid-cols-2">
    <div class="card border border-base-300 bg-base-100 p-4 space-y-3">
      <h2 class="font-bold">World view</h2>
      <div data-world-view tabindex="0" aria-label="World screen. Focus here to send keyboard input." class="min-h-32 max-h-[70vh] overflow-auto whitespace-pre-wrap rounded bg-base-200 p-4 font-mono text-lg leading-none" aria-live="polite">Waiting for a world view…</div>
      <p class="text-xs opacity-60">Rendered by the host's world program; clients do not decide authoritative state.</p>
      <div class="flex items-center justify-between">
        <h2 class="font-bold">Records</h2>
        <button data-world-records-refresh class="btn btn-ghost btn-xs" type="button">Refresh</button>
      </div>
      <pre data-world-records class="h-40 overflow-auto rounded bg-base-200 p-3 font-mono text-xs" aria-live="polite">{}</pre>
      <div class="flex items-center justify-between">
        <h2 class="font-bold">Documents</h2>
        <button data-world-documents-refresh class="btn btn-ghost btn-xs" type="button">Refresh</button>
      </div>
      <input data-world-documents-prefix class="input input-bordered input-xs font-mono" type="text" aria-label="Document name prefix" placeholder="Prefix">
      <div data-world-documents class="space-y-1" aria-live="polite"></div>
      <pre data-world-document class="h-40 overflow-auto rounded bg-base-200 p-3 font-mono text-xs" aria-live="polite"></pre>
      <p class="text-xs opacity-60">Public documents are read-only.</p>
      <p class="text-xs opacity-60">Structured data the program publishes. Mirrors peer-to-peer with
        <code>id world mirror</code>.</p>
    </div>
    <div class="card border border-base-300 bg-base-100 p-4 space-y-3">
      <h2 class="font-bold">Participants</h2>
      <div data-world-participants class="min-h-8" aria-live="polite"></div>
      <h2 class="font-bold">Chat &amp; events</h2>
      <ol data-world-log class="h-48 overflow-auto rounded bg-base-200 p-3 font-mono text-sm" aria-live="polite"></ol>
      <form data-world-chat-form class="flex gap-2">
        <input data-world-chat class="input input-bordered min-w-0 flex-1" maxlength="2048" aria-label="Chat message" placeholder="Say something…">
        <button class="btn btn-primary" type="submit">Chat</button>
      </form>
      <form data-world-input-form class="flex gap-2">
        <input data-world-input class="input input-bordered min-w-0 flex-1 font-mono" maxlength="4096" value="inc" aria-label="Game input">
        <button class="btn btn-secondary" type="submit">Send input</button>
      </form>
    </div>
  </section>
</section>
"#;
    // The pinned world travels in the markup in three places (root
    // attribute, heading, world input value); the name is escaped
    // once and substituted everywhere, like the socket below.
    let content = content.replace("__WORLD__", &html_escape(world_name));
    // Same socket contract as the Explorer world page: the frontend
    // reads data-world-socket instead of a hardcoded path.
    let content = match world_socket {
        Some(socket) => content.replacen(
            "data-world-app",
            &format!(
                "data-world-app data-world-socket=\"{}\"",
                html_escape(socket)
            ),
            1,
        ),
        None => content,
    };
    render_program_shell(&format!("Program: {world_name}"), &content, assets)
}

/// The program surface's page shell: the same head (assets, theme)
/// as [`render_page`] but WITHOUT the Explorer chrome -- the shared
/// wrapper's header links to /files, /peers and /settings, which do
/// not exist on a program-only listener and must not be offered to
/// a program visitor.
fn render_program_shell(title: &str, content: &str, assets: &AssetUrls) -> String {
    let title_escaped = html_escape(title);
    let mut html = String::with_capacity(4096);
    html.push_str("<!DOCTYPE html>\n<html lang=\"en\" data-theme=\"sneak\">\n<head>\n");
    html.push_str("    <meta charset=\"UTF-8\">\n");
    html.push_str("    <link rel=\"icon\" type=\"image/png\" href=\"/assets/mark-green.png\">\n");
    html.push_str("    <link rel=\"apple-touch-icon\" href=\"/assets/mark-green.png\">\n");
    html.push_str(
        "    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n",
    );
    let _ = write!(html, "    <title>{} - id</title>\n", title_escaped);
    let _ = write!(
        html,
        "    <link rel=\"stylesheet\" href=\"{}\">\n",
        assets.styles_css
    );
    let _ = write!(
        html,
        "    <script type=\"module\" src=\"{}\"></script>\n",
        assets.main_js
    );
    html.push_str("\n</head>\n<body class=\"crt-scanlines crt-flicker\">\n");
    html.push_str("    <main class=\"min-h-screen\" id=\"main\">\n");
    html.push_str("        <div class=\"max-w-4xl mx-auto px-4 py-4\">\n");
    html.push_str(content);
    html.push_str("\n        </div>\n");
    html.push_str("    </main>\n");
    html.push_str("</body>\n</html>");
    html
}

/// Render the peers page showing discovered peers.
///
/// # Arguments
///
/// * `peers` - List of (`node_id`, `name`, `blob_count`, `age_secs`) tuples
/// * `blocked_ids` - Node IDs (same string form as `node_id`) that already
///   name a peer-key row on the operator block list (#2245)
///
/// # Returns
///
/// HTML fragment for the peers page.
pub fn render_peers(
    peers: &[(String, String, u64, u64)],
    blocked_ids: &std::collections::HashSet<String>,
) -> String {
    let mut html = String::with_capacity(2048);
    html.push_str("<div id=\"peers-content\" data-auto-refresh=\"10\">\n");
    html.push_str(&render_peers_content(peers, blocked_ids));
    html.push_str("</div>");
    html
}

/// Render just the peers content (card) without the `#peers-content` wrapper.
///
/// This is the replaceable inner content of the peers page.
/// Used by `/api/peers` for auto-refresh partial updates: the client's
/// `fetchPartial` assigns the response as `innerHTML` of `#peers-content`,
/// so the partial must not carry the wrapper itself (issue #6956).
pub fn render_peers_content(
    peers: &[(String, String, u64, u64)],
    blocked_ids: &std::collections::HashSet<String>,
) -> String {
    let mut html = String::with_capacity(2048);
    html.push_str("<div class=\"card bg-base-200 border border-base-300\">\n");
    html.push_str("    <div class=\"px-3 py-2 border-b border-base-300 text-sm font-bold\">Discovered Peers</div>\n");
    html.push_str("    <div class=\"p-4\">\n");
    html.push_str("        <p class=\"text-muted mb-4\">Peers discovered via gossip-based peer discovery.</p>\n");

    if peers.is_empty() {
        html.push_str("        <p class=\"text-muted\">No peers discovered yet.</p>\n");
    } else {
        html.push_str("        <div class=\"overflow-x-auto max-w-full\">\n");
        html.push_str("        <table class=\"table table-xs\">\n");
        html.push_str(
            "            <tr><th>Node ID</th><th>Name</th><th>Blobs</th><th>Last Seen</th><th>Status</th><th></th></tr>\n",
        );
        for (node_id, name, blob_count, age_secs) in peers {
            let node_id_escaped = html_escape(node_id);
            let name_escaped = html_escape(name);
            let short_id = &node_id_escaped[..12.min(node_id_escaped.len())];
            let age_str = format_age(*age_secs);
            if blocked_ids.contains(node_id.as_str()) {
                let _ = write!(
                    html,
                    "            <tr>\
                        <td><code class=\"font-mono text-base-content/40\" title=\"{}\">{}</code></td>\
                        <td>{}</td>\
                        <td>{}</td>\
                        <td>{}</td>\
                        <td><span class=\"badge badge-warning badge-xs\">blocked</span></td>\
                        <td><form method=\"post\" action=\"/api/blocks/remove\" class=\"inline\">\
                            <input type=\"hidden\" name=\"kind\" value=\"peer_key\"/>\
                            <input type=\"hidden\" name=\"value\" value=\"{}\"/>\
                            <input type=\"hidden\" name=\"return_to\" value=\"/peers\"/>\
                            <button type=\"submit\" class=\"btn btn-ghost btn-xs\" aria-label=\"Unblock peer {}\">unblock</button>\
                        </form></td>\
                    </tr>\n",
                    node_id_escaped,
                    short_id,
                    name_escaped,
                    blob_count,
                    age_str,
                    node_id_escaped,
                    short_id,
                );
            } else {
                let _ = write!(
                    html,
                    "            <tr>\
                        <td><code class=\"font-mono text-base-content/40\" title=\"{}\">{}</code></td>\
                        <td>{}</td>\
                        <td>{}</td>\
                        <td>{}</td>\
                        <td></td>\
                        <td><form method=\"post\" action=\"/api/blocks\" class=\"inline\">\
                            <input type=\"hidden\" name=\"kind\" value=\"peer_key\"/>\
                            <input type=\"hidden\" name=\"value\" value=\"{}\"/>\
                            <input type=\"hidden\" name=\"reason\" value=\"blocked from the peers page\"/>\
                            <input type=\"hidden\" name=\"return_to\" value=\"/peers\"/>\
                            <button type=\"submit\" class=\"btn btn-ghost btn-xs\" aria-label=\"Block peer {}\">block</button>\
                        </form></td>\
                    </tr>\n",
                    node_id_escaped,
                    short_id,
                    name_escaped,
                    blob_count,
                    age_str,
                    node_id_escaped,
                    short_id,
                );
            }
        }
        html.push_str("        </table>\n");
        html.push_str("        </div>\n");
    }

    html.push_str("    </div>\n");
    html.push_str("</div>\n");
    html.push_str("</div>");

    html
}

/// Lowercase hex of `bytes` (the block table has no hex crate; the
/// endpoint-key rows need a readable form).
pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// How one block row names its kind in the Blocks page.
fn block_kind_label(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::PeerKey => "peer key",
        BlockKind::Ip => "IP",
        BlockKind::TopicTag => "topic tag",
    }
}

/// Readable form of a block row's value: endpoint keys render as hex,
/// IPs and text tags render as text, anything else as hex.
fn block_value_display(block: &Block) -> String {
    match block.kind {
        BlockKind::PeerKey => hex_encode(&block.value),
        BlockKind::Ip | BlockKind::TopicTag => {
            String::from_utf8(block.value.clone()).unwrap_or_else(|_| hex_encode(&block.value))
        }
    }
}

/// Render the operator Blocks page: every block row with an unblock
/// action, plus a form that writes a new row (#2245).
///
/// # Arguments
///
/// * `blocks` - Every row on the operator block list, expired ones included
///
/// # Returns
///
/// HTML fragment for the blocks page.
pub fn render_blocks(blocks: &[Block]) -> String {
    let mut html = String::with_capacity(2048);
    html.push_str("<div id=\"blocks-content\">\n");
    html.push_str("<div class=\"card bg-base-200 border border-base-300\">\n");
    html.push_str("    <div class=\"px-3 py-2 border-b border-base-300 text-sm font-bold\">Operator Blocks</div>\n");
    html.push_str("    <div class=\"p-4\">\n");
    html.push_str("        <p class=\"text-muted mb-4\">Blocked peers, IPs, and topic tags. A block stops serving and subscribing for the named value; already-signed objects are never discarded. Expired rows stay listed but are no longer enforced.</p>\n");

    if blocks.is_empty() {
        html.push_str("        <p class=\"text-muted\">No blocks. The list is empty.</p>\n");
    } else {
        let now_ms = id_core::time::unix_ms();
        html.push_str("        <div class=\"overflow-x-auto max-w-full\">\n");
        html.push_str("        <table class=\"table table-xs\">\n");
        html.push_str(
            "            <tr><th>Kind</th><th>Value</th><th>Added</th><th>Reason</th><th>Expires</th><th></th></tr>\n",
        );
        for block in blocks {
            let value = html_escape(&block_value_display(block));
            let reason = html_escape(&block.reason);
            let added = html_escape(&format_unix_timestamp(block.added_at_ms / 1000));
            let expires = match block.expires_at_ms {
                None => "never".to_owned(),
                Some(ts) => format_unix_timestamp(ts / 1000),
            };
            let expires = html_escape(&expires);
            let kind_label = block_kind_label(block.kind);
            let kind_value = match block.kind {
                BlockKind::PeerKey => "peer_key",
                BlockKind::Ip => "ip",
                BlockKind::TopicTag => "topic_tag",
            };
            let active_badge = if block.is_active(now_ms) {
                "<span class=\"badge badge-warning badge-xs\">active</span>".to_owned()
            } else {
                "<span class=\"badge badge-ghost badge-xs\">expired</span>".to_owned()
            };
            let _ = write!(
                html,
                "            <tr>\
                    <td>{kind_label}</td>\
                    <td><code class=\"font-mono text-base-content/40\">{value}</code></td>\
                    <td>{added}</td>\
                    <td>{reason}</td>\
                    <td>{expires} {active_badge}</td>\
                    <td><form method=\"post\" action=\"/api/blocks/remove\" class=\"inline\">\
                        <input type=\"hidden\" name=\"kind\" value=\"{kind_value}\"/>\
                        <input type=\"hidden\" name=\"value\" value=\"{value}\"/>\
                        <input type=\"hidden\" name=\"return_to\" value=\"/blocks\"/>\
                        <button type=\"submit\" class=\"btn btn-ghost btn-xs\" aria-label=\"Unblock {kind_label} {value}\">unblock</button>\
                    </form></td>\
                </tr>\n",
            );
        }
        html.push_str("        </table>\n");
        html.push_str("        </div>\n");
    }

    html.push_str("        <h3 class=\"text-sm font-bold mt-6 mb-2\">Add a block</h3>\n");
    html.push_str("        <form method=\"post\" action=\"/api/blocks\" class=\"flex flex-wrap items-end gap-2\">\n");
    html.push_str("            <label class=\"text-xs\">kind\n");
    html.push_str(
        "            <select name=\"kind\" class=\"select select-bordered select-xs\">\n",
    );
    html.push_str("                <option value=\"peer_key\">peer key</option>\n");
    html.push_str("                <option value=\"ip\">IP</option>\n");
    html.push_str("                <option value=\"topic_tag\">topic tag</option>\n");
    html.push_str("            </select></label>\n");
    html.push_str("            <label class=\"text-xs\">value (hex key, IP, or tag)\n");
    html.push_str("            <input type=\"text\" name=\"value\" required class=\"input input-bordered input-xs\"/></label>\n");
    html.push_str("            <label class=\"text-xs\">reason\n");
    html.push_str("            <input type=\"text\" name=\"reason\" class=\"input input-bordered input-xs\"/></label>\n");
    html.push_str("            <label class=\"text-xs\">expires at (unix ms, optional)\n");
    html.push_str("            <input type=\"text\" name=\"expires_at_ms\" class=\"input input-bordered input-xs\"/></label>\n");
    html.push_str("            <input type=\"hidden\" name=\"return_to\" value=\"/blocks\"/>\n");
    html.push_str(
        "            <button type=\"submit\" class=\"btn btn-warning btn-xs\" title=\"Add block\" aria-label=\"Add block\">block</button>\n",
    );
    html.push_str("        </form>\n");
    html.push_str("    </div>\n");
    html.push_str("</div>\n");

    html
}

/// Format an age in seconds into a human-readable string.
fn format_age(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s ago")
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86400)
    }
}

/// Escape HTML special characters.
pub(crate) fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Largest timestamp `format_unix_timestamp` renders: 9999-12-31
/// 23:59:59 UTC, the last instant with a 4-digit year.
const MAX_FORMATTABLE_TS: u64 = 253_402_300_799;

/// Format a unix timestamp as a short date string (YYYY-MM-DD HH:MM).
///
/// Out-of-range timestamps render as an empty string (the file list
/// already omits the date span for empty output). Timestamps arrive
/// from unvalidated tag names and file metadata — a value like
/// `u64::MAX` (e.g. a file named `x.archive.18446744073709551615`) or a
/// millisecond-scale value must never reach the conversion: the
/// previous implementation looped year-by-year from 1970, so one huge
/// value hung every file-list render (#934). The conversion itself is
/// the closed-form civil-from-days algorithm (Howard Hinnant) —
/// constant time for every accepted input.
#[allow(clippy::cast_possible_truncation)]
fn format_unix_timestamp(ts: u64) -> String {
    if ts > MAX_FORMATTABLE_TS {
        return String::new();
    }

    // Simple UTC conversion without pulling in chrono
    let secs = ts;
    let mins = secs / 60;
    let hours = mins / 60;
    let days_total = hours / 24;

    let hour = hours % 24;
    let minute = mins % 60;

    // Civil date from days since epoch (Hinnant's algorithm). All
    // values are non-negative here (ts is unsigned and range-checked),
    // so plain truncating division applies throughout.
    #[allow(clippy::cast_possible_wrap)] // days in range fit i64 easily
    let z = days_total as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097; // day of era, [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // year of era, [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // day of year, [0, 365]
    let mp = (5 * doy + 2) / 153; // month index from March, [0, 11]
    let day = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

/// Format a file size in human-readable form.
#[cfg(test)]
#[allow(clippy::cast_precision_loss)]
fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;

    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    use crate::routes::FileInfo;

    #[test]
    fn test_render_settings_shows_client_id_and_theme_labels() {
        // #1792: the settings page carries a client-id element (filled by
        // initSettingsIdentity from the persisted identity), the display
        // name section sits under it, and theme names render below their
        // icons in per-theme colour classes — not as uniform text buttons.
        let html = render_settings("node-123");
        assert!(html.contains("id=\"client-id-value\""));
        let client_pos = html.find("Client Identity").unwrap();
        let name_pos = html.find("Display Name").unwrap();
        let theme_pos = html.find("Theme").unwrap();
        assert!(client_pos < name_pos && name_pos < theme_pos);
        for theme in ["sneak", "arch", "mech"] {
            assert!(html.contains(&format!("theme-choice-{theme}")));
            assert!(html.contains(&format!("data-theme=\"{theme}\"")));
        }
        assert!(html.contains("class=\"theme-dot\""));
        assert!(html.contains("class=\"theme-label\">Sneak</span>"));
        assert!(!html.contains("btn-outline btn-primary\" data-theme"));
    }

    #[test]
    fn test_render_settings_has_editor_preferences_controls() {
        // #26267: the settings page carries the editor-preferences panel
        // (theme select, wrap checkbox, cursor select) that
        // initEditorPreferences wires to settings-identity.ts storage.
        let html = render_settings("node-123");
        let prefs_pos = html.find("Editor Preferences").unwrap();
        let theme_pos = html.find("Theme").unwrap();
        let shortcuts_pos = html.find("Keyboard Shortcuts").unwrap();
        assert!(theme_pos < prefs_pos && prefs_pos < shortcuts_pos);
        assert!(html.contains("id=\"editor-pref-theme\""));
        assert!(html.contains("id=\"editor-pref-wrap\""));
        assert!(html.contains("id=\"editor-pref-cursor\""));
        for theme in ["sneak", "arch", "mech"] {
            assert!(html.contains(&format!("value=\"{theme}\"")));
        }
        assert!(html.contains("value=\"custom\""));
        assert!(html.contains("value=\"native\""));
    }

    #[test]
    fn test_render_settings_has_mark_color_choices() {
        // Mark colorways: the settings page carries one choice button per
        // colorway (green labelled as the default), each pointing at that
        // colorway's served asset; headers render the mark image with the
        // green default asset, which mark-color.ts swaps per preference.
        // Oracle: all eight data-mark-color values and asset paths present.
        let html = render_settings("node-123");
        let theme_pos = html.find("Theme").unwrap();
        let mark_pos = html.find("Mark Color").unwrap();
        let prefs_pos = html.find("Editor Preferences").unwrap();
        assert!(theme_pos < mark_pos && mark_pos < prefs_pos);
        for color in [
            "green", "cyan", "orange", "purple", "red", "yellow", "pink", "white",
        ] {
            assert!(html.contains(&format!("data-mark-color=\"{color}\"")));
            assert!(html.contains(&format!("/assets/mark-{color}.png")));
        }
        assert!(html.contains("Green (default)"));
        let main = render_main_page_wrapper("");
        assert!(main.contains("data-mark-img"));
        assert!(main.contains("/assets/mark-green.png"));
    }

    #[test]
    fn test_render_blocks_add_form_button_has_accessible_label() {
        // Palette #14990: the destructive Add-a-block submit is a short-text
        // button like its per-row block/unblock siblings, so it carries the
        // same title/aria-label pair for tooltip and screen-reader users.
        let html = render_blocks(&[]);
        assert!(html.contains(
            "<button type=\"submit\" class=\"btn btn-warning btn-xs\" title=\"Add block\" aria-label=\"Add block\">block</button>",
        ));
    }

    #[test]
    fn test_render_tables_wrapped_for_horizontal_scroll() {
        let wrap =
            "<div class=\"overflow-x-auto max-w-full\">\n        <table class=\"table table-xs\">";
        assert!(render_settings("node-123").contains(wrap));
        let peers = vec![("abcdef0123456789".to_owned(), "peer".to_owned(), 1, 5)];
        assert!(render_peers_content(&peers, &std::collections::HashSet::new()).contains(wrap));
        let blocks = vec![Block {
            kind: BlockKind::Ip,
            value: b"127.0.0.1".to_vec(),
            added_at_ms: 1_700_000_000_000,
            reason: "test".to_owned(),
            expires_at_ms: None,
        }];
        assert!(render_blocks(&blocks).contains(wrap));
    }

    #[test]
    fn test_html_escape() {
        assert_eq!(html_escape("<script>"), "&lt;script&gt;");
        assert_eq!(html_escape("a & b"), "a &amp; b");
        assert_eq!(html_escape("say \"hello\""), "say &quot;hello&quot;");
    }

    #[test]
    fn test_format_unix_timestamp_normal_values_unchanged() {
        assert_eq!(format_unix_timestamp(0), "1970-01-01 00:00");
        assert_eq!(format_unix_timestamp(951_782_400), "2000-02-29 00:00");
        assert_eq!(format_unix_timestamp(1_727_740_800), "2024-10-01 00:00");
        assert_eq!(format_unix_timestamp(1_727_744_160), "2024-10-01 00:56");
    }

    #[test]
    fn test_format_unix_timestamp_u64_max_is_empty() {
        // Regression (#934): this value previously looped ~5.8e11 times
        // (once per year from 1970) and hung the file-list render.
        assert_eq!(format_unix_timestamp(u64::MAX), "");
    }

    #[test]
    fn test_format_unix_timestamp_millisecond_scale_is_empty() {
        // A millisecond-scale value misread as seconds is out of range.
        assert_eq!(format_unix_timestamp(1_727_740_800_000), "");
    }

    #[test]
    fn test_format_unix_timestamp_year_9999_boundary() {
        assert_eq!(format_unix_timestamp(253_402_300_799), "9999-12-31 23:59");
        assert_eq!(format_unix_timestamp(253_402_300_800), "");
    }

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(1_048_576), "1.0 MB");
        assert_eq!(format_size(1_073_741_824), "1.0 GB");
    }

    #[test]
    fn test_render_page_structure() {
        let assets = AssetUrls::default();
        let html = render_page("Test", "<p>Content</p>", "", &assets);
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("<title>Test - id</title>"));
        assert!(html.contains("<p>Content</p>"));
        assert!(html.contains("data-theme=\"sneak\""));
        assert!(html.contains("/assets/styles.css"));
        assert!(html.contains("/assets/main.js"));
    }

    #[test]
    fn test_render_page_with_hashed_assets() {
        let assets = AssetUrls {
            main_js: "/assets/main.abc12345.js".to_owned(),
            styles_css: "/assets/styles.def67890.css".to_owned(),
        };
        let html = render_page("Test", "<p>Content</p>", "", &assets);
        assert!(html.contains("/assets/main.abc12345.js"));
        assert!(html.contains("/assets/styles.def67890.css"));
    }

    #[test]
    fn test_render_program_page_pins_the_world_and_omits_host_controls() {
        let html = render_program_page(&AssetUrls::default(), "arena", Some("/ws/world"));
        // Pinned to the one world this surface serves.
        assert!(html.contains("data-world-program=\"arena\""));
        assert!(html.contains("data-world-socket=\"/ws/world\""));
        assert!(html.contains("value=\"arena\" readonly"));
        // The guest presenter contract is present.
        assert!(html.contains("data-world-join"));
        assert!(html.contains("data-world-capability"));
        assert!(html.contains("data-world-view"));
        assert!(html.contains("data-world-chat-form"));
        assert!(html.contains("data-world-input-form"));
        // No Explorer link and no host controls on a guest surface.
        assert!(!html.contains("href=\"/files\""));
        assert!(!html.contains("data-world-admin"));
        assert!(!html.contains("data-world-invite class"));
        assert!(!html.contains("data-world-install"));
        assert!(!html.contains("data-world-host-view"));
    }

    #[test]
    fn test_render_program_page_escapes_the_world_name() {
        let html = render_program_page(&AssetUrls::default(), "a\"<b>", None);
        assert!(!html.contains("data-world-program=\"a\"<b>\""));
        assert!(html.contains("data-world-program=\"a&quot;&lt;b&gt;\""));
    }

    #[test]
    fn test_render_world_page_exposes_presentation_controls() {
        let html = render_world_page(&AssetUrls::default(), Some("/ws/arena"));
        assert!(html.contains("data-world-socket=\"/ws/arena\""));
        assert!(html.contains("data-world-app"));
        assert!(html.contains("data-world-invite"));
        assert!(html.contains("data-world-join"));
        assert!(html.contains("data-world-host-view"));
        assert!(html.contains("Install or update program"));
        assert!(html.contains("data-world-world"));
        assert!(html.contains("data-world-chat-form"));
        assert!(html.contains("data-world-input-form"));
        assert!(html.contains("data-world-view"));
        assert!(html.contains("href=\"/files\""));
        assert!(html.contains("ProseMirror collaborative editor/viewer"));
        assert!(html.contains("aria-label=\"Display name\""));
        assert!(html.contains("aria-label=\"World name\""));
        assert!(html.contains("aria-label=\"Guest capability\""));
        assert!(html.contains("data-world-grant-page"));
        assert!(html.contains("data-world-grant-page-list"));
    }

    #[test]
    fn test_render_editor_page_keeps_file_browser_navigation() {
        let html = render_editor_page(
            "doc-id",
            "notes.md",
            "content",
            "hash",
            &AssetUrls::default(),
        );
        assert!(html.contains("<a href=\"/files\" data-nav>files</a>"));
        assert!(html.contains("<a href=\"/\" data-nav>id</a>"));
    }

    #[test]
    fn test_render_file_list_empty() {
        let page = FileListPage {
            files: vec![],
            total: 0,
            page: 1,
            per_page: 50,
            search: None,
            show_deleted: false,
            sort: None,
            origin_filter: None,
        };
        let html = render_file_list(&page);
        assert!(html.contains("No files stored yet"));
        assert!(html.contains("id=\"show-deleted\" name=\"show_deleted\" value=\"true\" aria-label=\"Show deleted files\""));
    }

    #[test]
    fn test_render_file_list_show_deleted_filter_has_accessible_name() {
        let page = FileListPage {
            files: vec![],
            total: 0,
            page: 1,
            per_page: 50,
            search: None,
            show_deleted: false,
            sort: None,
            origin_filter: None,
        };
        let html = render_file_list(&page);
        // Oracle: the named rendering contract is on the show-deleted input itself.
        assert!(
            html.contains(
                "id=\"show-deleted\" name=\"show_deleted\" value=\"true\" aria-label=\"Show deleted files\""
            ),
            "show-deleted filter should expose its accessible name: {html}"
        );
    }

    #[test]
    fn test_render_file_list_with_files() {
        let files = vec![FileInfo {
            name: "test.txt".to_owned(),
            display_name: None,
            hash: "abc123def456".to_owned(),
            size: 1024,
            kind: FileKind::Primary,
            parent_name: None,
            timestamp: None,
            created_at: None,
            modified_at: None,
            tags: vec![],
            origin_node: None,
            is_deleted: false,
        }];
        let page = FileListPage {
            total: files.len(),
            files,
            page: 1,
            per_page: 50,
            search: None,
            show_deleted: false,
            sort: None,
            origin_filter: None,
        };
        let html = render_file_list(&page);
        assert!(html.contains("test.txt"));
        assert!(html.contains("abc123def456"));
        assert!(html.contains("aria-label=\"Select file test.txt\""));
        // The filename anchor must keep flex space and shrink below content
        // width (#15146): with min-w-0 it is the row's only shrinkable item,
        // so unbounded nowrap metadata (a full ~60-char origin node id)
        // collapses the link to zero width and Playwright reports it hidden.
        // The origin display is shortened to the 12-char short-id form and
        // the metadata span itself is shrinkable as a backstop.
        assert!(html.contains("truncate flex-auto min-w-0"));
        assert!(html.contains("whitespace-nowrap text-xs min-w-0 truncate"));
    }

    #[test]
    fn test_render_file_list_shortens_long_origin_node_id() {
        // A locally created file carries the full node id as origin
        // (#15146): the list shows the 12-char short form (same convention
        // as the content hash) with the full id retained in `title`.
        let long_origin = "78a4e309e09a24b096db41edc0fd7295f2d7fd8b9c0ffee11";
        assert!(long_origin.len() > 12);
        let files = vec![FileInfo {
            name: "test.txt".to_owned(),
            display_name: None,
            hash: "abc123def456".to_owned(),
            size: 1024,
            kind: FileKind::Primary,
            parent_name: None,
            timestamp: None,
            created_at: None,
            modified_at: None,
            tags: vec![],
            origin_node: Some(long_origin.to_owned()),
            is_deleted: false,
        }];
        let page = FileListPage {
            total: files.len(),
            files,
            page: 1,
            per_page: 50,
            search: None,
            show_deleted: false,
            sort: None,
            origin_filter: None,
        };
        let html = render_file_list(&page);
        assert!(
            html.contains("origin 78a4e309e09a"),
            "short origin shown, html: {html}"
        );
        assert!(
            html.contains(&format!("title=\"{long_origin}\"")),
            "full origin retained in title, html: {html}"
        );
    }

    #[test]
    fn test_render_file_list_pagination_normal_page_display() {
        // Normal paging renders exactly as before (#1472): page 2 at
        // per_page 50 over 300 files shows 51-100 of 300.
        let files: Vec<FileInfo> = (0..50)
            .map(|i| FileInfo {
                name: format!("f{i}.txt"),
                display_name: None,
                hash: "abc123def456".to_owned(),
                size: 1024,
                kind: FileKind::Primary,
                parent_name: None,
                timestamp: None,
                created_at: None,
                modified_at: None,
                tags: vec![],
                origin_node: None,
                is_deleted: false,
            })
            .collect();
        let page = FileListPage {
            files,
            total: 300,
            page: 2,
            per_page: 50,
            search: None,
            show_deleted: false,
            sort: None,
            origin_filter: None,
        };
        let html = render_file_list_content(&page);
        assert!(html.contains("51-100 of 300"), "html: {html}");
    }

    #[test]
    fn test_render_file_list_pagination_overflow_page_50() {
        // Regression (#1472): paginate() echoes page=usize::MAX unclamped;
        // the display arithmetic used to panic (debug) / wrap (release).
        let page = FileListPage {
            files: vec![],
            total: 300,
            page: usize::MAX,
            per_page: 50,
            search: None,
            show_deleted: false,
            sort: None,
            origin_filter: None,
        };
        let html = render_file_list_content(&page);
        assert!(html.contains("0-0 of 300"), "html: {html}");
    }

    #[test]
    fn test_render_file_list_pagination_overflow_page_200() {
        let page = FileListPage {
            files: vec![],
            total: 300,
            page: usize::MAX,
            per_page: 200,
            search: None,
            show_deleted: false,
            sort: None,
            origin_filter: None,
        };
        let html = render_file_list_content(&page);
        assert!(html.contains("0-0 of 300"), "html: {html}");
    }

    #[test]
    fn test_render_file_list_tag_value_straddling_truncation_boundary() {
        // Regression (#815): a tag value longer than TAG_DISPLAY_MAX_BYTES
        // whose byte-256 offset splits a multi-byte character used to panic
        // on &v[..256]. 'é' here occupies bytes 255..257.
        let value = format!("{}é{}", "a".repeat(255), "tail-tail-tail");
        assert!(value.len() > id_store::tags::TAG_DISPLAY_MAX_BYTES);
        let files = vec![FileInfo {
            name: "tagged.txt".to_owned(),
            display_name: None,
            hash: "abc123def456".to_owned(),
            size: 1024,
            kind: FileKind::Primary,
            parent_name: None,
            timestamp: None,
            created_at: None,
            modified_at: None,
            tags: vec![("note".to_owned(), Some(value))],
            origin_node: None,
            is_deleted: false,
        }];
        let page = FileListPage {
            total: files.len(),
            files,
            page: 1,
            per_page: 50,
            search: None,
            show_deleted: false,
            sort: None,
            origin_filter: None,
        };
        let html = render_file_list(&page);
        // Truncated on the char boundary before 'é', with the ellipsis.
        assert!(html.contains(&format!("note: {}…", "a".repeat(255))));
    }

    #[test]
    fn test_render_peers_empty() {
        let html = render_peers(&[], &std::collections::HashSet::new());
        assert!(html.contains("No peers discovered yet"));
        assert!(html.contains("Discovered Peers"));
        assert!(html.contains("data-auto-refresh=\"10\""));
    }

    #[test]
    fn test_render_peers_with_peers() {
        let peers = vec![(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
            "test-node".to_owned(),
            42,
            30,
        )];
        let html = render_peers(&peers, &std::collections::HashSet::new());
        assert!(html.contains("0123456789ab")); // short ID
        assert!(html.contains("test-node"));
        assert!(html.contains("42"));
        assert!(html.contains("30s ago"));
    }

    #[test]
    fn test_render_peers_content_has_no_wrapper() {
        // Regression for #6956: the /api/peers partial is assigned as
        // innerHTML of #peers-content, so the inner renderer must not
        // carry the wrapper (duplicate id + data-auto-refresh nesting).
        let peers = vec![(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
            "test-node".to_owned(),
            42,
            30,
        )];
        for html in [
            render_peers_content(&[], &std::collections::HashSet::new()),
            render_peers_content(&peers, &std::collections::HashSet::new()),
        ] {
            assert!(
                !html.contains("peers-content"),
                "inner partial must not contain #peers-content wrapper: {html}"
            );
            assert!(
                !html.contains("data-auto-refresh"),
                "inner partial must not contain data-auto-refresh: {html}"
            );
            assert!(html.contains("Discovered Peers"));
        }
        assert!(
            render_peers_content(&peers, &std::collections::HashSet::new()).contains("test-node")
        );
        assert!(
            render_peers_content(&[], &std::collections::HashSet::new())
                .contains("No peers discovered yet")
        );
    }

    #[test]
    fn test_render_peers_wrapper_exactly_once() {
        let html = render_peers(&[], &std::collections::HashSet::new());
        assert_eq!(html.matches("id=\"peers-content\"").count(), 1);
        assert_eq!(html.matches("data-auto-refresh").count(), 1);
    }

    #[test]
    fn test_format_age() {
        assert_eq!(format_age(5), "5s ago");
        assert_eq!(format_age(90), "1m ago");
        assert_eq!(format_age(7200), "2h ago");
        assert_eq!(format_age(172_800), "2d ago");
    }

    // ========================================================================
    // Editor page rename/copy button tests
    // ========================================================================

    #[test]
    fn test_render_editor_download_actions_are_distinct() {
        let html = render_editor_mode(
            "abc123",
            "test.md",
            "<p>hello</p>",
            "testhash123",
            ContentMode::Rich,
        );
        assert!(
            html.contains("data-dl-action=\"saved\""),
            "saved action should be distinct"
        );
        assert!(
            html.contains("saved (testhash123)"),
            "saved action should name the saved hash"
        );
        assert!(
            !html.contains("href=\"/blob/testhash123\" download=\"test.md\">original</a>"),
            "saved copy must not be labelled original"
        );
        assert!(
            html.contains("data-dl-format=\"raw\">current"),
            "current action should be labelled current"
        );
        assert!(
            html.contains("data-dl-format=\"json\">pm json"),
            "ProseMirror JSON action should be offered for rich documents"
        );
    }

    #[test]
    fn test_render_editor_hides_json_action_for_plain_text() {
        let html = render_editor_mode(
            "abc123",
            "notes.txt",
            "<p>hello</p>",
            "testhash123",
            ContentMode::Plain,
        );
        assert!(
            !html.contains("data-dl-format=\"json\""),
            "plain-text documents must not offer the ProseMirror JSON action"
        );
        assert!(
            html.contains("data-dl-format=\"raw\">current"),
            "plain-text documents still offer the current buffered copy"
        );
    }

    #[test]
    fn test_render_editor_action_buttons_have_aria_labels() {
        let html = render_editor("abc123", "test.md", "<p>hello</p>", "testhash123");
        assert!(
            html.contains("aria-label=\"Save document\""),
            "save button should have aria-label"
        );
        assert!(
            html.contains("aria-label=\"Rename file\""),
            "rename button should have aria-label"
        );
        assert!(
            html.contains("aria-label=\"Copy file\""),
            "copy button should have aria-label"
        );
    }

    #[test]
    fn test_render_file_list_bulk_action_buttons_have_aria_labels() {
        let page = FileListPage {
            total: 1,
            files: vec![FileInfo {
                name: "test.txt".to_owned(),
                display_name: None,
                hash: "abc123def456".to_owned(),
                size: 1024,
                kind: FileKind::Primary,
                parent_name: None,
                timestamp: None,
                created_at: None,
                modified_at: None,
                tags: vec![],
                origin_node: None,
                is_deleted: false,
            }],
            page: 1,
            per_page: 50,
            search: None,
            show_deleted: false,
            sort: None,
            origin_filter: None,
        };
        // The bulk toolbar is part of the stable page wrapper, not the
        // replaceable rows returned by /api/files for search/pagination.
        let html = render_file_list(&page);
        assert_eq!(html.matches("id=\"bulk-action-bar\"").count(), 1);
        for label in [
            "Add bulk tag",
            "Clear file selection",
            "Send selected files to server",
        ] {
            assert!(
                html.contains(&format!("aria-label=\"{label}\"")),
                "bulk action should have the accessible label {label:?}"
            );
        }
        let partial = render_file_list_content(&page);
        assert!(!partial.contains("id=\"bulk-action-bar\""));
    }

    #[test]
    fn test_render_editor_has_rename_button() {
        let html = render_editor("abc123", "test.md", "<p>hello</p>", "testhash123");
        assert!(
            html.lines()
                .any(|line| line.contains("id=\"rename-btn\"") && line.contains(" disabled>")),
            "editor rename must wait for the initial collaboration view"
        );
        assert!(
            html.contains("renameFile"),
            "rename button should call renameFile"
        );
    }

    #[test]
    fn test_render_editor_has_copy_button() {
        let html = render_editor("abc123", "test.md", "<p>hello</p>", "testhash123");
        assert!(
            html.contains("id=\"copy-btn\""),
            "editor should have copy button"
        );
        assert!(
            html.contains("copyFile"),
            "copy button should call copyFile"
        );
    }

    #[test]
    fn test_render_editor_has_data_filename() {
        let html = render_editor("abc123", "test.md", "<p>hello</p>", "testhash123");
        assert!(
            html.contains("data-filename=\"test.md\""),
            "editor should have data-filename attribute"
        );
    }

    #[test]
    fn test_render_editor_escapes_filename() {
        let html = render_editor(
            "abc123",
            "file with spaces.md",
            "<p>content</p>",
            "testhash123",
        );
        // URL-encoded filename in data attribute
        assert!(
            html.contains("data-filename=\"file%20with%20spaces.md\""),
            "editor should URL-encode filename in data attribute"
        );
    }

    // ========================================================================
    // Media viewer rename/copy button tests
    // ========================================================================

    #[test]
    fn test_render_media_viewer_action_buttons_have_aria_labels() {
        let html = render_media_viewer("abc123", "photo.jpg", MediaType::Image);
        assert!(
            html.contains("aria-label=\"Rename file\""),
            "media viewer rename button should have aria-label"
        );
        assert!(
            html.contains("aria-label=\"Copy file\""),
            "media viewer copy button should have aria-label"
        );
    }

    #[test]
    fn test_render_media_viewer_has_rename_button() {
        let html = render_media_viewer("abc123", "photo.jpg", MediaType::Image);
        assert!(
            html.contains("id=\"rename-btn\""),
            "media viewer should have rename button"
        );
        assert!(
            html.contains("renameFile"),
            "rename button should call renameFile"
        );
    }

    #[test]
    fn test_render_media_viewer_has_copy_button() {
        let html = render_media_viewer("abc123", "photo.jpg", MediaType::Image);
        assert!(
            html.contains("id=\"copy-btn\""),
            "media viewer should have copy button"
        );
        assert!(
            html.contains("copyFile"),
            "copy button should call copyFile"
        );
    }

    #[test]
    fn test_render_media_viewer_has_data_filename() {
        let html = render_media_viewer("abc123", "photo.jpg", MediaType::Image);
        assert!(
            html.contains("data-filename=\"photo.jpg\""),
            "media viewer should have data-filename attribute"
        );
    }

    #[test]
    fn test_render_media_viewer_has_viewer_actions_class() {
        let html = render_media_viewer("abc123", "photo.jpg", MediaType::Image);
        assert!(
            html.contains("viewer-actions"),
            "media viewer should have viewer-actions class for JS lookup"
        );
    }

    #[test]
    fn test_render_media_viewer_image() {
        let html = render_media_viewer("abc123", "photo.jpg", MediaType::Image);
        assert!(html.contains("<img"), "image type should render img tag");
        assert!(
            html.contains("media-content"),
            "should have media-content class"
        );
    }

    #[test]
    fn test_render_media_viewer_video() {
        let html = render_media_viewer("abc123", "clip.mp4", MediaType::Video);
        assert!(
            html.contains("<video"),
            "video type should render video tag"
        );
        assert!(html.contains("controls"), "video should have controls");
    }

    #[test]
    fn test_render_media_viewer_audio() {
        let html = render_media_viewer("abc123", "song.mp3", MediaType::Audio);
        assert!(
            html.contains("<audio"),
            "audio type should render audio tag"
        );
        assert!(html.contains("controls"), "audio should have controls");
    }

    #[test]
    fn test_render_media_viewer_pdf() {
        let html = render_media_viewer("abc123", "doc.pdf", MediaType::Pdf);
        assert!(html.contains("<embed"), "pdf type should render embed tag");
        assert!(
            html.contains("application/pdf"),
            "embed should have pdf type"
        );
    }

    #[test]
    fn test_render_media_viewer_download_link() {
        let html = render_media_viewer("abc123", "photo.jpg", MediaType::Image);
        assert!(
            html.contains("Download"),
            "media viewer should have download link"
        );
        assert!(
            html.contains("/blob/abc123"),
            "download should link to blob URL"
        );
    }

    // ========================================================================
    // Binary viewer rename/copy button tests
    // ========================================================================

    #[test]
    fn test_render_binary_viewer_action_buttons_have_aria_labels() {
        let html = render_binary_viewer("abc123", "data.bin");
        assert!(
            html.contains("aria-label=\"Rename file\""),
            "binary viewer rename button should have aria-label"
        );
        assert!(
            html.contains("aria-label=\"Copy file\""),
            "binary viewer copy button should have aria-label"
        );
    }

    #[test]
    fn test_render_binary_viewer_has_rename_button() {
        let html = render_binary_viewer("abc123", "data.bin");
        assert!(
            html.contains("id=\"rename-btn\""),
            "binary viewer should have rename button"
        );
        assert!(
            html.contains("renameFile"),
            "rename button should call renameFile"
        );
    }

    #[test]
    fn test_render_binary_viewer_has_copy_button() {
        let html = render_binary_viewer("abc123", "data.bin");
        assert!(
            html.contains("id=\"copy-btn\""),
            "binary viewer should have copy button"
        );
        assert!(
            html.contains("copyFile"),
            "copy button should call copyFile"
        );
    }

    #[test]
    fn test_render_binary_viewer_has_data_filename() {
        let html = render_binary_viewer("abc123", "data.bin");
        assert!(
            html.contains("data-filename=\"data.bin\""),
            "binary viewer should have data-filename attribute"
        );
    }

    #[test]
    fn test_render_binary_viewer_has_viewer_actions_class() {
        let html = render_binary_viewer("abc123", "data.bin");
        assert!(
            html.contains("viewer-actions"),
            "binary viewer should have viewer-actions class for JS lookup"
        );
    }

    #[test]
    fn test_render_binary_viewer_download_link() {
        let html = render_binary_viewer("abc123", "data.bin");
        assert!(
            html.contains("Download"),
            "binary viewer should have download link"
        );
        assert!(
            html.contains("/blob/abc123"),
            "download should link to blob URL"
        );
    }

    #[test]
    fn test_render_binary_viewer_cannot_display_message() {
        let html = render_binary_viewer("abc123", "data.bin");
        assert!(
            html.contains("cannot be displayed"),
            "binary viewer should show cannot-display message"
        );
    }

    #[test]
    fn test_render_binary_viewer_escapes_filename() {
        let html = render_binary_viewer("abc123", "file<script>.bin");
        // HTML-escaped name in card header
        assert!(
            html.contains("file&lt;script&gt;.bin"),
            "binary viewer should HTML-escape filename in header"
        );
    }

    #[test]
    fn test_render_world_page_uses_clean_world_sources_label() {
        let html = render_world_page(&AssetUrls::default(), Some("/ws/arena"));
        assert!(
            html.contains("aria-label=\"World sources\""),
            "world page source input must use clean 'World sources' aria-label"
        );
        assert!(
            !html.contains("Roc world sources"),
            "world page must not emit 'Roc world sources' in user-facing markup"
        );
    }
}
