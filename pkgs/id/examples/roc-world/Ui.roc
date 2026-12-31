import Line
import RocJson

## Pure semantic UI builder for the `#5849` vocabulary, 4 additive
## multi-platform elements (`panel`, `split`, `status-bar`, `embed-slot`), and
## 6 `semantic/2` elements (`meter`, `badge`, `toast`, `sparkline`, `tree`,
## `tree-item`; `#21537`).
##
## Emits the exact `semantic/1` or `semantic/2` JSON wire contract for
## `plaza_view` (see `ABI.md`) consumed by `roc-web-wasm/web/renderer.mjs`,
## `WorldSurface::Semantic`, and `id-render`:
## `{"kind":"semantic","version":1|2,"title":"...","root":{...},"actions":[...]}`
## (`render_json` emits `"version":2` iff any `semantic/2` element is present).
##
## Attributes are ALWAYS emitted inside `"attrs":{...}` so `#5849`'s `kind`
## attribute (`list`, `cell`, `alert`, `field`, `preference`, `embed-slot`)
## never collides with the element tag name `node.kind`.

ChoiceOption : { value : Str, label : Str }

AttrValue := [
    StrVal(Str),
    IntVal(I64),
    BoolVal(Bool),
    StrListVal(List(Str)),
    IntListVal(List(I64)),
    OptionListVal(List(ChoiceOption)),
]

Attr : { key : Str, value : AttrValue }

Action : { id : Str, action : Str, label : Str }

EmbedSlotSpec : {
    kind : Str,
    app_id : Str,
    slot : Str,
    mode : Str,
    src : Str,
    caps : List(Str),
    fallback : Str,
}

Node := [
    TextFragment(Str),
    Element({
        kind : Str,
        attrs : List(Attr),
        text : Str,
        has_text : Bool,
        children : List(Node),
    }),
]

Doc : {
    title : Str,
    root : Node,
    actions : List(Action),
}

Ui := {}.{
    max_depth : U64
    max_depth = 64

    ## Construct a top-level semantic UI document.
    doc : Str, Node, List(Action) -> Doc
    doc = |title, root, actions| {
        title: Line.sanitize(title),
        root: root,
        actions: List.map(actions, |a| {
            id: Line.sanitize(a.id),
            action: Line.sanitize(a.action),
            label: Line.sanitize(a.label),
        }),
    }

    ## Construct a top-level document action entry.
    action : Str, Str, Str -> Action
    action = |id, act, label| {
        id: Line.sanitize(id),
        action: Line.sanitize(act),
        label: Line.sanitize(label),
    }

    ## Construct a plain inline text fragment for mixed-content `children`.
    inline : Str -> Node
    inline = |s| TextFragment(Line.sanitize(s))

    # --- Internal constructors ---

    make_container : Str, List(Attr), List(Node) -> Node
    make_container = |kind, attrs, children| {
        Element({
            kind: kind,
            attrs: attrs,
            text: "",
            has_text: Bool.False,
            children: children,
        })
    }

    make_text_node : Str, List(Attr), Str -> Node
    make_text_node = |kind, attrs, content| {
        Element({
            kind: kind,
            attrs: attrs,
            text: Line.sanitize(content),
            has_text: Bool.True,
            children: [],
        })
    }

    str_attr : Str, Str -> Attr
    str_attr = |k, v| { key: k, value: StrVal(Line.sanitize(v)) }

    int_attr : Str, I64 -> Attr
    int_attr = |k, v| { key: k, value: IntVal(v) }

    bool_attr : Str, Bool -> Attr
    bool_attr = |k, v| { key: k, value: BoolVal(v) }

    # --- Universal attribute modifiers (blocking forbidden #5849 presentation attrs) ---

    is_forbidden_attr : Str -> Bool
    is_forbidden_attr = |key| is_forbidden_lower_attr(lowercase_ascii(key))

    is_forbidden_lower_attr : Str -> Bool
    is_forbidden_lower_attr = |k| k == "class" or k == "style" or k == "width" or k == "color" or k == "align"

    is_url_attr : Str -> Bool
    is_url_attr = |k| k == "to" or k == "href" or k == "src"

    clamp_heading_level : I64 -> I64
    clamp_heading_level = |lvl| if lvl < 1 { 1 } else if lvl > 6 { 6 } else { lvl }

    is_truthy_str : Str -> Bool
    is_truthy_str = |s| {
        norm = bytes_to_str(lowercase_bytes(trim_spaces_bytes(Str.to_utf8(Line.sanitize(s)))))
        norm == "true" or norm == "1" or norm == "yes" or norm == "on"
    }

    ## Attach or replace an attribute on an Element node. Silently drops
    ## forbidden `#5849` presentation attributes (`class`, `style`, `width`,
    ## `color`, `align`), rejects unsafe URLs on `to`/`href`/`src`, and clamps
    ## heading `level` to `1..=6`.
    with_attr : Node, Str, AttrValue -> Node
    with_attr = |node, key, value| {
        key_bytes = trim_spaces_bytes(Str.to_utf8(Line.sanitize(key)))
        if List.is_empty(key_bytes) {
            node
        } else {
            lower_key = bytes_to_str(lowercase_bytes(key_bytes))
            if is_forbidden_lower_attr(lower_key) {
                node
            } else if is_url_attr(lower_key) {
                match value {
                    StrVal(raw_url) => {
                        safe_u = safe_url_or_empty(raw_url)
                        if safe_u == "" {
                            node
                        } else {
                            match node {
                                TextFragment(_) => node
                                Element(el) => {
                                    filtered = List.keep_if(el.attrs, |a| lowercase_ascii(a.key) != lower_key)
                                    Element({
                                        kind: el.kind,
                                        attrs: List.append(filtered, { key: lower_key, value: StrVal(safe_u) }),
                                        text: el.text,
                                        has_text: el.has_text,
                                        children: el.children,
                                    })
                                }
                            }
                        }
                    }
                    _ => node
                }
            } else {
                clean_key = bytes_to_str(key_bytes)
                clean_val = sanitize_attr_value(value)
                match node {
                    TextFragment(_) => node
                    Element(el) =>
                        if el.kind == "heading" and lower_key == "level" {
                            match clean_val {
                                IntVal(n) => {
                                    filtered = List.keep_if(el.attrs, |a| lowercase_ascii(a.key) != "level")
                                    Element({
                                        kind: el.kind,
                                        attrs: List.append(filtered, { key: "level", value: IntVal(clamp_heading_level(n)) }),
                                        text: el.text,
                                        has_text: el.has_text,
                                        children: el.children,
                                    })
                                }
                                _ => node
                            }
                        } else {
                            filtered = List.keep_if(el.attrs, |a| a.key != clean_key)
                            Element({
                                kind: el.kind,
                                attrs: List.append(filtered, { key: clean_key, value: clean_val }),
                                text: el.text,
                                has_text: el.has_text,
                                children: el.children,
                            })
                        }
                }
            }
        }
    }

    ## Attach the `#5850` universal `assert` style assertion slot.
    with_assert : Node, Str -> Node
    with_assert = |node, assertion| with_attr(node, "assert", StrVal(assertion))

    ## Attach the `#5849` universal `show` binding slot.
    with_show : Node, Str -> Node
    with_show = |node, bind| with_attr(node, "show", StrVal(bind))

    ## Attach the `#5849` `disabled-when` binding slot.
    with_disabled_when : Node, Str -> Node
    with_disabled_when = |node, bind| with_attr(node, "disabled-when", StrVal(bind))

    ## Attach a sanitized `id` attribute to an Element node.
    with_id : Node, Str -> Node
    with_id = |node, id| with_attr(node, "id", StrVal(id))

    ## Attach a sanitized `title` attribute to an Element node.
    with_title : Node, Str -> Node
    with_title = |node, title| with_attr(node, "title", StrVal(title))

    ## Append a sanitized action entry to a top-level semantic UI document.
    with_action : Doc, Action -> Doc
    with_action = |document_val, act| {
        title: document_val.title,
        root: document_val.root,
        actions: List.append(document_val.actions, action(act.id, act.action, act.label)),
    }

    ## Element tag kind for an Element node, or `""` for a TextFragment.
    kind_of : Node -> Str
    kind_of = |node| match node {
        TextFragment(_) => ""
        Element(el) => el.kind
    }

    ## Whether an Element node carries an attribute matching `key` (case-insensitive).
    has_attr : Node, Str -> Bool
    has_attr = |node, key| {
        wanted = lowercase_ascii(bytes_to_str(trim_spaces_bytes(Str.to_utf8(Line.sanitize(key)))))
        if wanted == "" {
            Bool.False
        } else {
            match node {
                TextFragment(_) => Bool.False
                Element(el) => List.any(el.attrs, |a| lowercase_ascii(a.key) == wanted)
            }
        }
    }

    ## Whether a document requires `semantic/2` wire framing (contains any v2 element).
    is_semantic_v2 : Doc -> Bool
    is_semantic_v2 = |document_val| wire_version(document_val.root) == 2

    sanitize_attr_value : AttrValue -> AttrValue
    sanitize_attr_value = |v| match v {
        StrVal(s) => StrVal(Line.sanitize(s))
        IntVal(n) => IntVal(n)
        BoolVal(b) => BoolVal(b)
        StrListVal(xs) => StrListVal(List.map(xs, Line.sanitize))
        IntListVal(xs) => IntListVal(xs)
        OptionListVal(opts) => OptionListVal(List.map(opts, |o| {
            value: Line.sanitize(o.value),
            label: Line.sanitize(o.label),
        }))
    }

    # --- Safe URL validation (aligned 1:1 with renderer.mjs isSafeUrl) ---

    ## Permits relative paths (`/`, `#`, `./`, `../`) and `https:`, `http:`, `id:`.
    ## Rejects control chars, protocol-relative URLs (`//`, `/\`), and unsafe schemes.
    is_safe_url : Str -> Bool
    is_safe_url = |url| is_safe_url_bytes(Str.to_utf8(url))

    safe_url_or_empty : Str -> Str
    safe_url_or_empty = |url| {
        bytes = Str.to_utf8(url)
        if has_url_control_bytes(bytes, 0, List.len(bytes)) {
            ""
        } else {
            trimmed = trim_spaces_bytes(bytes)
            if is_safe_trimmed_url_bytes(trimmed) {
                bytes_to_str(trimmed)
            } else {
                ""
            }
        }
    }

    is_safe_url_bytes : List(U8) -> Bool
    is_safe_url_bytes = |bytes| {
        if has_url_control_bytes(bytes, 0, List.len(bytes)) {
            Bool.False
        } else {
            is_safe_trimmed_url_bytes(trim_spaces_bytes(bytes))
        }
    }

    is_safe_trimmed_url_bytes : List(U8) -> Bool
    is_safe_trimmed_url_bytes = |trimmed| {
        len = List.len(trimmed)
        if len == 0 {
            Bool.False
        } else {
            b0 = byte_at(trimmed, 0)
            if b0 == 47 {
                # '/' — reject '//' and '/\'
                if len >= 2 {
                    b1 = byte_at(trimmed, 1)
                    b1 != 47 and b1 != 92
                } else {
                    Bool.True
                }
            } else if b0 == 35 {
                # '#'
                Bool.True
            } else if b0 == 46 and len >= 2 and byte_at(trimmed, 1) == 47 {
                # './'
                Bool.True
            } else if b0 == 46 and len >= 3 and byte_at(trimmed, 1) == 46 and byte_at(trimmed, 2) == 47 {
                # '../'
                Bool.True
            } else {
                lower = lowercase_bytes(trimmed)
                bytes_starts_with(lower, [104, 116, 116, 112, 115, 58])
                or bytes_starts_with(lower, [104, 116, 116, 112, 58])
                or bytes_starts_with(lower, [105, 100, 58])
            }
        }
    }

    bytes_starts_with : List(U8), List(U8) -> Bool
    bytes_starts_with = |haystack, prefix| {
        plen = List.len(prefix)
        if List.len(haystack) < plen {
            Bool.False
        } else {
            bytes_match_prefix(haystack, prefix, 0, plen)
        }
    }

    bytes_match_prefix : List(U8), List(U8), U64, U64 -> Bool
    bytes_match_prefix = |haystack, prefix, idx, plen| {
        if idx >= plen {
            Bool.True
        } else if byte_at(haystack, idx) == byte_at(prefix, idx) {
            bytes_match_prefix(haystack, prefix, idx + 1, plen)
        } else {
            Bool.False
        }
    }

    has_url_control_bytes : List(U8), U64, U64 -> Bool
    has_url_control_bytes = |bytes, idx, len| {
        if idx >= len {
            Bool.False
        } else {
            b = byte_at(bytes, idx)
            if b <= 31 or b == 127 {
                Bool.True
            } else if b == 194 and idx + 1 < len {
                b2 = byte_at(bytes, idx + 1)
                if b2 >= 128 and b2 <= 159 {
                    Bool.True
                } else {
                    has_url_control_bytes(bytes, idx + 2, len)
                }
            } else {
                has_url_control_bytes(bytes, idx + 1, len)
            }
        }
    }

    # =========================================================================
    # Group 4.1: Document and Structure (15 core #5849 elements)
    # =========================================================================

    ## 1. `document` (version="1")
    document : List(Node) -> Node
    document = |children| make_container("document", [str_attr("version", "1")], children)

    ## 2. `page`
    page : Str, List(Node) -> Node
    page = |title, children| make_container("page", [str_attr("title", title)], children)

    ## 3. `section`
    section : Str, List(Node) -> Node
    section = |title, children| make_container("section", [str_attr("title", title)], children)

    ## 4. `nav`
    nav : Str, List(Node) -> Node
    nav = |title, children| make_container("nav", [str_attr("title", title), str_attr("label", title)], children)

    ## 5. `heading` (level clamped to 1..=6)
    heading : U8, Str -> Node
    heading = |level, content| {
        clamped : I64
        clamped = if level < 1 {
            1
        } else if level > 6 {
            6
        } else {
            level.to_i64()
        }
        make_text_node("heading", [int_attr("level", clamped)], content)
    }

    ## 6. `card`
    card : Str, List(Node) -> Node
    card = |title, children| make_container("card", [str_attr("title", title)], children)

    ## 7. `list` (`kind`: "unordered" | "ordered" | "description")
    list : Str, List(Node) -> Node
    list = |list_kind, children| {
        norm = match lowercase_ascii(list_kind) {
            "ordered" => "ordered"
            "description" => "description"
            _ => "unordered"
        }
        make_container("list", [str_attr("kind", norm)], children)
    }

    ## 8. `item` (container form and plain-text shorthand)
    item : List(Node) -> Node
    item = |children| make_container("item", [], children)

    item_text : Str -> Node
    item_text = |content| make_text_node("item", [], content)

    ## 9. `table`
    table : Str, List(Node) -> Node
    table = |title, rows| make_container("table", [str_attr("title", title)], rows)

    ## Default declarative table capabilities (progressive upgrade/downgrade).
    default_table_caps : { sortable : Bool, resizable : Bool, filterable : Bool, searchable : Bool, default_sort : Str }
    default_table_caps = {
        sortable: Bool.True,
        resizable: Bool.True,
        filterable: Bool.False,
        searchable: Bool.False,
        default_sort: "",
    }

    ## Attach declarative table capability attributes (`sortable`, `resizable`,
    ## `filterable`, `searchable`, `default-sort`) consumed by `id-render`
    ## (`parse_table_caps` -> `data-table-caps`) and `table-enhance.mjs`.
    with_table_caps : Node, { sortable : Bool, resizable : Bool, filterable : Bool, searchable : Bool, default_sort : Str } -> Node
    with_table_caps = |node, caps| {
        n1 = if caps.sortable { with_attr(node, "sortable", StrVal("true")) } else { node }
        n2 = if caps.resizable { with_attr(n1, "resizable", StrVal("true")) } else { n1 }
        n3 = if caps.filterable { with_attr(n2, "filterable", StrVal("true")) } else { n2 }
        n4 = if caps.searchable { with_attr(n3, "searchable", StrVal("true")) } else { n3 }
        clean_sort = Line.sanitize(caps.default_sort)
        if clean_sort != "" {
            with_attr(n4, "default-sort", StrVal(clean_sort))
        } else {
            n4
        }
    }

    ## Construct a semantic `table` carrying declarative capability attributes.
    table_with_caps : Str, { sortable : Bool, resizable : Bool, filterable : Bool, searchable : Bool, default_sort : Str }, List(Node) -> Node
    table_with_caps = |title, caps, rows| with_table_caps(table(title, rows), caps)

    ## 10. `row`
    row : List(Node) -> Node
    row = |cells| make_container("row", [], cells)

    ## 11. `cell` (`kind`: "header" | "data")
    cell : Str, Str -> Node
    cell = |cell_kind, content| {
        norm = if lowercase_ascii(cell_kind) == "header" { "header" } else { "data" }
        make_text_node("cell", [str_attr("kind", norm)], content)
    }

    cell_node : Str, List(Node) -> Node
    cell_node = |cell_kind, children| {
        norm = if lowercase_ascii(cell_kind) == "header" { "header" } else { "data" }
        make_container("cell", [str_attr("kind", norm)], children)
    }

    header_cell : Str -> Node
    header_cell = |content| cell("header", content)

    data_cell : Str -> Node
    data_cell = |content| cell("data", content)

    ## 12. `image` (validates `src` with `is_safe_url`)
    image : Str, Str -> Node
    image = |src, alt| {
        safe_src = safe_url_or_empty(src)
        attrs = if safe_src == "" {
            [str_attr("alt", alt)]
        } else {
            [str_attr("src", safe_src), str_attr("alt", alt)]
        }
        make_container("image", attrs, [])
    }

    ## 13. `link` (validates `to` with `is_safe_url`)
    link : Str, Str -> Node
    link = |to, label| {
        safe_to = safe_url_or_empty(to)
        attrs = if safe_to == "" {
            [str_attr("label", label)]
        } else {
            [str_attr("to", safe_to), str_attr("label", label)]
        }
        make_text_node("link", attrs, label)
    }

    link_action : Str, Str, Str -> Node
    link_action = |to, label, act| {
        safe_to = safe_url_or_empty(to)
        base = if safe_to == "" {
            [str_attr("label", label), str_attr("action", act)]
        } else {
            [str_attr("to", safe_to), str_attr("label", label), str_attr("action", act)]
        }
        make_text_node("link", base, label)
    }

    ## 14. `master-detail`
    master_detail : Str, Node, Node -> Node
    master_detail = |title, list_node, detail_node| {
        make_container("master-detail", [str_attr("title", title)], [list_node, detail_node])
    }

    ## 15. `detail`
    detail : Str, List(Node) -> Node
    detail = |title, children| {
        clean_title = Line.sanitize(title)
        attrs = if clean_title == "" { [] } else { [str_attr("title", clean_title)] }
        make_container("detail", attrs, children)
    }

    # =========================================================================
    # Group 4.2: Inline Text (3 core #5849 elements)
    # =========================================================================

    ## 16. `text` (plain paragraph and mixed inline-children paragraph)
    text : Str -> Node
    text = |content| make_text_node("text", [], content)

    rich_text : List(Node) -> Node
    rich_text = |children| make_container("text", [], children)

    ## 17. `strong`
    strong : Str -> Node
    strong = |content| make_text_node("strong", [], content)

    ## 18. `emphasis`
    emphasis : Str -> Node
    emphasis = |content| make_text_node("emphasis", [], content)

    # =========================================================================
    # Group 4.3: Forms and Actions (5 core #5849 elements)
    # =========================================================================

    ## 19. `form`
    form : Str, List(Node) -> Node
    form = |act, children| {
        clean_act = Line.sanitize(act)
        make_container("form", [str_attr("action", clean_act), str_attr("form_id", clean_act)], children)
    }

    ## 20. `field` (`kind`: text|password|number|checkbox|choice|date|file)
    ## Emits both `#5849` `bind` and `renderer.mjs` `name`.
    ## Emits JSON boolean `value` for `checkbox` to match `renderer.mjs`.
    field : Str, Str, Str, Str -> Node
    field = |field_kind, label, bind, value| {
        norm = match lowercase_ascii(field_kind) {
            "password" => "password"
            "number" => "number"
            "checkbox" => "checkbox"
            "choice" => "choice"
            "date" => "date"
            "file" => "file"
            _ => "text"
        }
        val_attr = if norm == "checkbox" {
            bool_attr("value", is_truthy_str(value))
        } else {
            str_attr("value", value)
        }
        attrs = [
            str_attr("kind", norm),
            str_attr("label", label),
            str_attr("bind", bind),
            str_attr("name", bind),
            val_attr,
        ]
        make_container("field", attrs, [])
    }

    choice_field : Str, Str, List(ChoiceOption), Str -> Node
    choice_field = |label, bind, options, value| {
        clean_opts = List.map(options, |o| {
            value: Line.sanitize(o.value),
            label: Line.sanitize(o.label),
        })
        attrs = [
            str_attr("kind", "choice"),
            str_attr("label", label),
            str_attr("bind", bind),
            str_attr("name", bind),
            str_attr("value", value),
            { key: "options", value: OptionListVal(clean_opts) },
        ]
        make_container("field", attrs, [])
    }

    ## 21. `alert` (`kind`: error|warning|info|success)
    alert : Str, Str -> Node
    alert = |alert_kind, message| {
        make_text_node("alert", [str_attr("kind", norm_tone(alert_kind))], message)
    }

    ## 22. `button`
    button : Str, Str -> Node
    button = |act, label| {
        make_text_node("button", [str_attr("action", act), str_attr("label", label)], label)
    }

    ## 23. `dialog` (emits both `#5849` `show` and `renderer.mjs` boolean `open`)
    dialog : Str, Str, Bool, List(Node) -> Node
    dialog = |title, show_bind, is_open, children| {
        attrs = [
            str_attr("title", title),
            str_attr("show", show_bind),
            bool_attr("open", is_open),
        ]
        make_container("dialog", attrs, children)
    }

    # =========================================================================
    # Group 4.4: Application Chrome (9 core #5849 elements)
    # =========================================================================

    ## 24. `menu`
    menu : Str, List(Node) -> Node
    menu = |title, items| make_container("menu", [str_attr("title", title)], items)

    ## 25. `menu-item`
    menu_item : Str, Str -> Node
    menu_item = |act, label| {
        make_text_node("menu-item", [str_attr("action", act), str_attr("label", label)], label)
    }

    ## 26. `toolbar`
    toolbar : Str, List(Node) -> Node
    toolbar = |title, children| make_container("toolbar", [str_attr("title", title)], children)

    ## 27. `sidebar`
    sidebar : Str, List(Node) -> Node
    sidebar = |title, children| make_container("sidebar", [str_attr("title", title)], children)

    ## 28. `tabs`
    tabs : Str, List(Node) -> Node
    tabs = |title, tab_nodes| make_container("tabs", [str_attr("title", title)], tab_nodes)

    ## 29. `tab` (emits `#5849` `title` AND `renderer.mjs` `label` + `text` + boolean `active`)
    tab : Str, Bool, Str -> Node
    tab = |title, active, act| {
        attrs = [
            str_attr("title", title),
            str_attr("label", title),
            bool_attr("active", active),
            str_attr("action", act),
        ]
        make_text_node("tab", attrs, title)
    }

    ## 30. `settings`
    settings : Str, List(Node) -> Node
    settings = |title, prefs| make_container("settings", [str_attr("title", title)], prefs)

    ## 31. `preference` (`kind`: toggle|choice|text|number)
    ## Emits both `#5849` `bind` and `renderer.mjs` `name`.
    ## Emits JSON boolean `value` for `toggle` to match `renderer.mjs`.
    preference : Str, Str, Str, Str -> Node
    preference = |pref_kind, label, bind, value| {
        norm = match lowercase_ascii(pref_kind) {
            "toggle" => "toggle"
            "choice" => "choice"
            "number" => "number"
            _ => "text"
        }
        val_attr = if norm == "toggle" {
            bool_attr("value", is_truthy_str(value))
        } else {
            str_attr("value", value)
        }
        attrs = [
            str_attr("kind", norm),
            str_attr("label", label),
            str_attr("bind", bind),
            str_attr("name", bind),
            val_attr,
        ]
        make_container("preference", attrs, [])
    }

    choice_preference : Str, Str, List(ChoiceOption), Str -> Node
    choice_preference = |label, bind, options, value| {
        clean_opts = List.map(options, |o| {
            value: Line.sanitize(o.value),
            label: Line.sanitize(o.label),
        })
        attrs = [
            str_attr("kind", "choice"),
            str_attr("label", label),
            str_attr("bind", bind),
            str_attr("name", bind),
            str_attr("value", value),
            { key: "options", value: OptionListVal(clean_opts) },
        ]
        make_container("preference", attrs, [])
    }

    ## 32. `note`
    note : Str -> Node
    note = |message| make_text_node("note", [], message)

    # =========================================================================
    # Additive Multi-Platform Elements (4 elements) + Safe Raw Representation
    # =========================================================================

    ## 33. `panel`
    panel : Str, List(Node) -> Node
    panel = |title, children| make_container("panel", [str_attr("title", title)], children)

    ## 34. `split` (`dir`: "v" | "h", `weights`: integer list)
    split : Str, List(U16), List(Node) -> Node
    split = |dir, weights, children| {
        d = match lowercase_ascii(dir) {
            "v" => "v"
            "vertical" => "v"
            _ => "h"
        }
        int_weights = List.map(weights, |w| w.to_u64().to_i64_wrap())
        attrs = [
            str_attr("dir", d),
            { key: "weights", value: IntListVal(int_weights) },
        ]
        make_container("split", attrs, children)
    }

    ## 35. `status-bar`
    status_bar : Str, List(Node) -> Node
    status_bar = |title, children| make_container("status-bar", [str_attr("title", title)], children)

    status_bar_text : Str, Str -> Node
    status_bar_text = |title, message| make_text_node("status-bar", [str_attr("title", title)], message)

    ## 36. `embed-slot` (`kind`: "wasm" | "app", `mode`: "embed" | "integrate")
    embed_slot : EmbedSlotSpec -> Node
    embed_slot = |spec| {
        norm_kind = if lowercase_ascii(spec.kind) == "wasm" { "wasm" } else { "app" }
        norm_mode = if lowercase_ascii(spec.mode) == "integrate" { "integrate" } else { "embed" }
        safe_src = safe_url_or_empty(spec.src)
        clean_caps = List.keep_if(List.map(spec.caps, Line.sanitize), |c| c != "")
        base = [
            str_attr("kind", norm_kind),
            str_attr("app", spec.app_id),
            str_attr("slot", spec.slot),
            str_attr("mode", norm_mode),
        ]
        with_src = if safe_src == "" { base } else { List.append(base, str_attr("src", safe_src)) }
        with_caps = if List.is_empty(clean_caps) {
            with_src
        } else {
            List.append(with_src, { key: "caps", value: StrListVal(clean_caps) })
        }
        clean_fallback = Line.sanitize(spec.fallback)
        final_attrs = if clean_fallback == "" {
            with_caps
        } else {
            List.append(with_caps, str_attr("fallback", clean_fallback))
        }
        make_container("embed-slot", final_attrs, [])
    }

    ## Safe `raw` representation (never injects HTML; blocked in `renderer.mjs`
    ## and projected as sanitized literal text in `text_projection`).
    raw : Str, Str -> Node
    raw = |raw_kind, content| {
        norm = if lowercase_ascii(raw_kind) == "css" { "css" } else { "html" }
        make_text_node("raw", [str_attr("kind", norm)], content)
    }

    # =========================================================================
    # semantic/2 elements (#21537): a document that uses any of these is
    # emitted as version 2; a document that uses none stays version 1.
    # =========================================================================

    ## `meter`: `value` out of `max` (min 0), with an optional `unit` such as
    ## "GB". A `max` of zero or less has no ratio, so it degrades to text.
    meter : Str, I64, I64, Str -> Node
    meter = |label, value, max, unit| {
        if max <= 0 {
            make_text_node("text", [], "${label}: unknown")
        } else {
            base = [str_attr("label", label), int_attr("value", value), int_attr("max", max)]
            clean_unit = Line.sanitize(unit)
            attrs = if clean_unit == "" { base } else { List.append(base, str_attr("unit", clean_unit)) }
            make_container("meter", attrs, [])
        }
    }

    ## `badge`: a short status chip. `tone` is info|success|warning|error;
    ## any other tone becomes info, as `alert` does.
    badge : Str, Str -> Node
    badge = |tone, content| tone_node("badge", tone, content)

    ## `toast`: a transient notice; an error tone is announced as an alert,
    ## any other as a polite status.
    toast : Str, Str -> Node
    toast = |tone, content| tone_node("toast", tone, content)

    tone_node : Str, Str, Str -> Node
    tone_node = |node_kind, tone, content| {
        norm = norm_tone(tone)
        clean = Line.sanitize(content)
        blank = is_blank_text(clean)
        make_text_node(node_kind, [str_attr("tone", norm)], if blank { norm } else { clean })
    }

    ## Blank as id-core reads it: empty, or only Unicode whitespace (Rust's
    ## `char::is_whitespace`), so a no-break space alone still counts as blank.
    is_blank_text : Str -> Bool
    is_blank_text = |s| blank_from(Str.to_utf8(s), 0)

    blank_from : List(U8), U64 -> Bool
    blank_from = |bytes, i| {
        if i >= List.len(bytes) {
            Bool.True
        } else {
            step = whitespace_len(bytes, i)
            if step == 0 { Bool.False } else { blank_from(bytes, i + step) }
        }
    }

    ## Byte length of the whitespace character at `i`, or 0 when there is none.
    whitespace_len : List(U8), U64 -> U64
    whitespace_len = |bytes, i| {
        b0 = List.get(bytes, i) ?? 0
        b1 = List.get(bytes, i + 1) ?? 0
        b2 = List.get(bytes, i + 2) ?? 0
        if b0 == 32 or (b0 >= 9 and b0 <= 13) {
            1
        } else if b0 == 194 and (b1 == 133 or b1 == 160) {
            2
        } else if b0 == 225 and b1 == 154 and b2 == 128 {
            3
        } else if b0 == 226 and b1 == 128 and ((b2 >= 128 and b2 <= 138) or b2 == 168 or b2 == 169 or b2 == 175) {
            3
        } else if b0 == 226 and b1 == 129 and b2 == 159 {
            3
        } else if b0 == 227 and b1 == 128 and b2 == 128 {
            3
        } else {
            0
        }
    }

    norm_tone : Str -> Str
    norm_tone = |tone| match lowercase_ascii(tone) {
        "error" => "error"
        "warning" => "warning"
        "success" => "success"
        _ => "info"
    }

    ## `sparkline`: a titled series of whole numbers. Only the last 512
    ## points are kept (the semantic/2 bound); an empty series degrades to text.
    sparkline : Str, List(I64) -> Node
    sparkline = |title, points| {
        count = List.len(points)
        if count == 0 {
            shown = if Line.sanitize(title) == "" { "Series" } else { title }
            make_text_node("text", [], "${shown}: no data")
        } else {
            kept = if count > max_sparkline_points { List.drop_first(points, count - max_sparkline_points) } else { points }
            joined = Str.join_with(List.map(kept, I64.to_str), ",")
            make_container("sparkline", [str_attr("title", title), str_attr("points", joined)], [])
        }
    }

    max_sparkline_points : U64
    max_sparkline_points = 512

    ## `tree`: a titled outline. semantic/2 allows only tree items inside a
    ## tree, so any other child is dropped.
    tree : Str, List(Node) -> Node
    tree = |title, items| make_container("tree", [str_attr("title", title)], List.keep_if(items, is_tree_item))

    ## `tree-item`: one labelled branch or leaf. semantic/2 only accepts a
    ## tree item inside a `tree` or another tree item. A collapsed branch stays
    ## reachable on every target; `expanded` only sets its starting state.
    ## A blank label becomes "(untitled)", since semantic/2 needs one.
    tree_item : Str, Bool, List(Node) -> Node
    tree_item = |label, expanded, branches| {
        clean = Line.sanitize(label)
        shown = if is_blank_text(clean) { "(untitled)" } else { clean }
        make_container(
            "tree-item",
            [str_attr("label", shown), bool_attr("expanded", expanded)],
            List.keep_if(branches, is_tree_item),
        )
    }

    is_tree_item : Node -> Bool
    is_tree_item = |node| match node {
        Element(el) => el.kind == "tree-item"
        TextFragment(_) => Bool.False
    }

    ## The wire version a root needs: 2 when any semantic/2 kind appears
    ## within the depth that `render_json` emits, else 1.
    wire_version : Node -> U64
    wire_version = |root| if uses_v2(root, 0) { 2 } else { 1 }

    uses_v2 : Node, U64 -> Bool
    uses_v2 = |node, depth| {
        if depth >= max_depth {
            Bool.False
        } else {
            match node {
                TextFragment(_) => Bool.False
                Element(el) => is_v2_kind(el.kind) or List.any(el.children, |c| uses_v2(c, depth + 1))
            }
        }
    }

    is_v2_kind : Str -> Bool
    is_v2_kind = |k| k == "meter" or k == "badge" or k == "toast" or k == "sparkline" or k == "tree" or k == "tree-item"

    # =========================================================================
    # JSON Serialization (`semantic/1` and `semantic/2`)
    # =========================================================================

    ## Render a semantic `Doc` to exact wire JSON:
    ## `{"kind":"semantic","version":1,"title":"...","root":{...},"actions":[...]}`.
    ## The version is 2 when the document uses a semantic/2 kind.
    render_json : Doc -> Str
    render_json = |document_val| {
        title_json = Line.json_quote(Line.sanitize(document_val.title))
        root_json = render_node_json(document_val.root, 0)
        actions_json = Str.join_with(List.map(document_val.actions, render_action_json), ",")
        version = U64.to_str(wire_version(document_val.root))
        "{\"kind\":\"semantic\",\"version\":${version},\"title\":${title_json},\"root\":${root_json},\"actions\":[${actions_json}]}"
    }

    render_action_json : Action -> Str
    render_action_json = |act| {
        id_j = Line.json_quote(Line.sanitize(act.id))
        act_j = Line.json_quote(Line.sanitize(act.action))
        lbl_j = Line.json_quote(Line.sanitize(act.label))
        "{\"id\":${id_j},\"action\":${act_j},\"label\":${lbl_j}}"
    }

    render_node_json : Node, U64 -> Str
    render_node_json = |node, depth| {
        if depth >= max_depth {
            "{\"kind\":\"text\",\"text\":\"\"}"
        } else {
            match node {
                TextFragment(s) => Line.json_quote(Line.sanitize(s))
                Element(el) => {
                    parts0 = ["\"kind\":${Line.json_quote(Line.sanitize(el.kind))}"]
                    parts1 = if List.is_empty(el.attrs) {
                        parts0
                    } else {
                        attr_entries = List.map(el.attrs, render_attr_json)
                        List.append(parts0, "\"attrs\":{${Str.join_with(attr_entries, ",")}}")
                    }
                    parts2 = if List.is_empty(el.children) {
                        if el.has_text {
                            List.append(parts1, "\"text\":${Line.json_quote(Line.sanitize(el.text))}")
                        } else {
                            parts1
                        }
                    } else {
                        effective_children = if el.has_text and el.text != "" {
                            List.concat([TextFragment(el.text)], el.children)
                        } else {
                            el.children
                        }
                        child_entries = List.map(effective_children, |c| render_node_json(c, depth + 1))
                        List.append(parts1, "\"children\":[${Str.join_with(child_entries, ",")}]")
                    }
                    "{${Str.join_with(parts2, ",")}}"
                }
            }
        }
    }

    render_attr_json : Attr -> Str
    render_attr_json = |a| {
        "${Line.json_quote(Line.sanitize(a.key))}:${render_attr_value_json(a.value)}"
    }

    render_attr_value_json : AttrValue -> Str
    render_attr_value_json = |v| match v {
        StrVal(s) => Line.json_quote(Line.sanitize(s))
        IntVal(n) => I64.to_str(n)
        BoolVal(b) => if b { "true" } else { "false" }
        StrListVal(xs) => "[${Str.join_with(List.map(xs, |s| Line.json_quote(Line.sanitize(s))), ",")}]"
        IntListVal(xs) => "[${Str.join_with(List.map(xs, I64.to_str), ",")}]"
        OptionListVal(opts) => {
            items = List.map(opts, |o| {
                "{\"value\":${Line.json_quote(Line.sanitize(o.value))},\"label\":${Line.json_quote(Line.sanitize(o.label))}}"
            })
            "[${Str.join_with(items, ",")}]"
        }
    }

    # =========================================================================
    # Exhaustive Escape-Free Plain Text Projection
    # =========================================================================

    ## Project a semantic `Doc` into escape-free plain text lines suitable for
    ## `DisplayMode::Text`, `roc-stdio`, screen readers, and terminal fallbacks.
    ## Guarantees zero `0x1B` and zero C0/C1 control bytes on every line.
    text_projection : Doc -> Str
    text_projection = |document_val| {
        title = Line.sanitize(document_val.title)
        header = if title == "" { [] } else { [title] }
        body = project_node(document_val.root, 0, 0)
        footer = if List.is_empty(document_val.actions) {
            []
        } else {
            labels = List.map(document_val.actions, |a| "[${Line.sanitize(a.label)}]")
            ["Actions: ${Str.join_with(labels, " ")}"]
        }
        all_lines = List.keep_if(List.concat(List.concat(header, body), footer), |l| l != "")
        Line.format_lines(all_lines)
    }

    project_node : Node, U64, U64 -> List(Str)
    project_node = |node, indent, depth| {
        if depth >= max_depth {
            []
        } else {
            pad = Str.join_with(List.repeat("  ", indent), "")
            match node {
                TextFragment(s) => {
                    clean = Line.sanitize(s)
                    if clean == "" { [] } else { ["${pad}${clean}"] }
                }
                Element(el) => {
                    title = find_str_attr(el.attrs, "title")
                    label = find_str_attr(el.attrs, "label")
                    attr_kind = find_str_attr(el.attrs, "kind")
                    match el.kind {
                        "document" => project_children(el.children, indent, depth + 1)
                        "page" => {
                            head = if title == "" { [] } else { ["${pad}=== ${title} ==="] }
                            List.concat(head, project_children(el.children, indent, depth + 1))
                        }
                        "section" => {
                            head = if title == "" { [] } else { ["${pad}## ${title}"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "card" => {
                            head = if title == "" { [] } else { ["${pad}[${title}]"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "panel" => {
                            head = if title == "" { [] } else { ["${pad}[Panel: ${title}]"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "settings" => {
                            head = if title == "" { ["${pad}[Settings]"] } else { ["${pad}[Settings: ${title}]"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "nav" => {
                            head = if title == "" { ["${pad}Nav:"] } else { ["${pad}Nav (${title}):"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "sidebar" => {
                            head = if title == "" { ["${pad}Sidebar:"] } else { ["${pad}Sidebar (${title}):"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "toolbar" => {
                            head = if title == "" { [] } else { ["${pad}Toolbar (${title}):"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "menu" => {
                            head = if title == "" { ["${pad}Menu:"] } else { ["${pad}Menu (${title}):"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "tabs" => {
                            head = if title == "" { [] } else { ["${pad}Tabs (${title}):"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "tab" => {
                            active = find_bool_attr(el.attrs, "active")
                            t = if el.has_text and el.text != "" {
                                el.text
                            } else if label != "" {
                                label
                            } else {
                                title
                            }
                            marker = if active { "*" } else { " " }
                            ["${pad}[${marker} ${t}]"]
                        }
                        "heading" => {
                            lvl = clamp_heading_level(find_int_attr(el.attrs, "level", 2))
                            hashes = Str.join_with(List.repeat("#", lvl.to_u64_wrap()), "")
                            body_text = inline_text(el)
                            ["${pad}${hashes} ${body_text}"]
                        }
                        "list" => {
                            is_ordered = attr_kind == "ordered"
                            List.fold_with_index(el.children, [], |acc, child, idx| {
                                prefix = if is_ordered { "${U64.to_str(idx + 1)}. " } else { "- " }
                                lines = project_item_line(child, "${pad}${prefix}", indent + 1, depth + 1)
                                List.concat(acc, lines)
                            })
                        }
                        "item" => project_item_line(node, "${pad}- ", indent + 1, depth + 1)
                        "table" => {
                            head = if title == "" { [] } else { ["${pad}Table: ${title}"] }
                            rows = List.fold(el.children, [], |acc, r| {
                                match r {
                                    Element(re) => {
                                        cells = List.map(re.children, |c| match c {
                                            TextFragment(s) => Line.sanitize(s)
                                            Element(ce) => inline_text(ce)
                                        })
                                        List.append(acc, "${pad}| ${Str.join_with(cells, " | ")} |")
                                    }
                                    TextFragment(s) => List.append(acc, "${pad}${Line.sanitize(s)}")
                                }
                            })
                            List.concat(head, rows)
                        }
                        "row" => {
                            cells = List.map(el.children, |c| match c {
                                TextFragment(s) => Line.sanitize(s)
                                Element(ce) => inline_text(ce)
                            })
                            ["${pad}| ${Str.join_with(cells, " | ")} |"]
                        }
                        "cell" => ["${pad}${inline_text(el)}"]
                        "image" => {
                            alt = find_str_attr(el.attrs, "alt")
                            ["${pad}[Image: ${alt}]"]
                        }
                        "link" => {
                            to = find_str_attr(el.attrs, "to")
                            t = if inline_text(el) != "" { inline_text(el) } else { label }
                            if to == "" {
                                ["${pad}${t}"]
                            } else {
                                ["${pad}${t} (${to})"]
                            }
                        }
                        "master-detail" => {
                            head = if title == "" { [] } else { ["${pad}Master-Detail: ${title}"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "detail" => {
                            head = if title == "" { [] } else { ["${pad}Detail: ${title}"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "text" => ["${pad}${inline_text(el)}"]
                        "strong" => ["${pad}**${inline_text(el)}**"]
                        "emphasis" => ["${pad}_${inline_text(el)}_"]
                        "form" => {
                            act = find_str_attr(el.attrs, "action")
                            head = if act == "" { ["${pad}Form:"] } else { ["${pad}Form (${act}):"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "field" => {
                            val = find_display_attr(el.attrs, "value")
                            ["${pad}${label} [${attr_kind}]: ${val}"]
                        }
                        "preference" => {
                            val = find_display_attr(el.attrs, "value")
                            ["${pad}${label} (${attr_kind}): ${val}"]
                        }
                        "alert" => {
                            sev = if attr_kind == "" { "info" } else { attr_kind }
                            ["${pad}[${sev}] ${inline_text(el)}"]
                        }
                        "button" => {
                            t = if inline_text(el) != "" { inline_text(el) } else { label }
                            ["${pad}[Button: ${t}]"]
                        }
                        "menu-item" => {
                            t = if inline_text(el) != "" { inline_text(el) } else { label }
                            ["${pad}* ${t}"]
                        }
                        "dialog" => {
                            is_open = find_bool_attr(el.attrs, "open")
                            if !is_open {
                                []
                            } else {
                                head = ["${pad}Dialog: ${title}"]
                                List.concat(head, project_children(el.children, indent + 1, depth + 1))
                            }
                        }
                        "note" => ["${pad}Note: ${inline_text(el)}"]
                        "split" => {
                            dir = find_str_attr(el.attrs, "dir")
                            head = ["${pad}Split (${dir}):"]
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "status-bar" => {
                            body_t = inline_text(el)
                            if body_t != "" {
                                ["${pad}Status: ${body_t}"]
                            } else {
                                head = if title == "" { ["${pad}Status:"] } else { ["${pad}Status (${title}):"] }
                                List.concat(head, project_children(el.children, indent + 1, depth + 1))
                            }
                        }
                        "embed-slot" => {
                            app_id = find_str_attr(el.attrs, "app")
                            slot_id = find_str_attr(el.attrs, "slot")
                            mode = find_str_attr(el.attrs, "mode")
                            fb = find_str_attr(el.attrs, "fallback")
                            line = "${pad}[Embed ${attr_kind}:${app_id}@${slot_id} (${mode})]"
                            if fb == "" {
                                [line]
                            } else {
                                [line, "${pad}  Fallback: ${fb}"]
                            }
                        }
                        "raw" => ["${pad}[raw:${attr_kind}] ${inline_text(el)}"]
                        "meter" => {
                            shown = if label == "" { "Meter" } else { label }
                            unit = find_str_attr(el.attrs, "unit")
                            suffix = if unit == "" { "" } else { " ${unit}" }
                            v = find_int_attr(el.attrs, "value", 0)
                            m = find_int_attr(el.attrs, "max", 0)
                            ["${pad}${shown}: ${I64.to_str(v)}/${I64.to_str(m)}${suffix}"]
                        }
                        "badge" => ["${pad}[${find_str_attr(el.attrs, "tone")}] ${inline_text(el)}"]
                        "toast" => ["${pad}[${find_str_attr(el.attrs, "tone")}] ${inline_text(el)}"]
                        "sparkline" => {
                            shown = if title == "" { "Series" } else { title }
                            series = Str.join_with(Str.split_on(find_str_attr(el.attrs, "points"), ","), " ")
                            ["${pad}${shown}: ${series}"]
                        }
                        "tree" => {
                            head = if title == "" { [] } else { ["${pad}== ${title} =="] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                        "tree-item" => List.concat(["${pad}- ${label}"], project_children(el.children, indent + 1, depth + 1))
                        _ => {
                            t = inline_text(el)
                            head = if t == "" { [] } else { ["${pad}${t}"] }
                            List.concat(head, project_children(el.children, indent + 1, depth + 1))
                        }
                    }
                }
            }
        }
    }

    project_item_line : Node, Str, U64, U64 -> List(Str)
    project_item_line = |node, prefix, indent, depth| {
        match node {
            TextFragment(s) => ["${prefix}${Line.sanitize(s)}"]
            Element(el) =>
                if List.is_empty(el.children) {
                    ["${prefix}${Line.sanitize(el.text)}"]
                } else {
                    # If children are all inline, keep on one line; else expand.
                    if all_inline(el.children) {
                        ["${prefix}${inline_text(el)}"]
                    } else {
                        project_children(el.children, indent, depth + 1)
                    }
                }
        }
    }

    all_inline : List(Node) -> Bool
    all_inline = |nodes| {
        List.fold(nodes, Bool.True, |ok, n| {
            if !ok {
                Bool.False
            } else {
                match n {
                    TextFragment(_) => Bool.True
                    Element(el) => el.kind == "strong" or el.kind == "emphasis" or el.kind == "link" or el.kind == "text"
                }
            }
        })
    }

    inline_text : { kind : Str, attrs : List(Attr), text : Str, has_text : Bool, children : List(Node) } -> Str
    inline_text = |el| {
        head = if el.has_text { Line.sanitize(el.text) } else { "" }
        if List.is_empty(el.children) {
            head
        } else {
            parts = List.map(el.children, |c| match c {
                TextFragment(s) => Line.sanitize(s)
                Element(ce) =>
                    if ce.kind == "strong" {
                        "**${inline_text(ce)}**"
                    } else if ce.kind == "emphasis" {
                        "_${inline_text(ce)}_"
                    } else if ce.kind == "link" {
                        to = find_str_attr(ce.attrs, "to")
                        t = inline_text(ce)
                        if to == "" { t } else { "${t} (${to})" }
                    } else {
                        inline_text(ce)
                    }
            })
            Str.concat(head, Str.join_with(parts, ""))
        }
    }

    project_children : List(Node), U64, U64 -> List(Str)
    project_children = |children, indent, depth| {
        List.fold(children, [], |acc, c| List.concat(acc, project_node(c, indent, depth)))
    }

    find_str_attr : List(Attr), Str -> Str
    find_str_attr = |attrs, wanted| {
        List.fold(attrs, "", |found, a| {
            if found != "" {
                found
            } else if a.key == wanted {
                match a.value {
                    StrVal(s) => Line.sanitize(s)
                    _ => ""
                }
            } else {
                ""
            }
        })
    }

    find_display_attr : List(Attr), Str -> Str
    find_display_attr = |attrs, wanted| {
        List.fold(attrs, "", |found, a| {
            if found != "" {
                found
            } else if a.key == wanted {
                match a.value {
                    StrVal(s) => Line.sanitize(s)
                    BoolVal(b) => if b { "true" } else { "false" }
                    IntVal(n) => I64.to_str(n)
                    _ => ""
                }
            } else {
                ""
            }
        })
    }

    find_bool_attr : List(Attr), Str -> Bool
    find_bool_attr = |attrs, wanted| {
        List.fold(attrs, Bool.False, |found, a| {
            if a.key == wanted {
                match a.value {
                    BoolVal(b) => b
                    _ => found
                }
            } else {
                found
            }
        })
    }

    find_int_attr : List(Attr), Str, I64 -> I64
    find_int_attr = |attrs, wanted, fallback| {
        List.fold(attrs, fallback, |found, a| {
            if a.key == wanted {
                match a.value {
                    IntVal(n) => n
                    _ => found
                }
            } else {
                found
            }
        })
    }

    # --- Local byte helpers (wasm32 safe) ---

    lowercase_ascii : Str -> Str
    lowercase_ascii = |s| bytes_to_str(lowercase_bytes(Str.to_utf8(s)))

    lowercase_bytes : List(U8) -> List(U8)
    lowercase_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

    trim_spaces_bytes : List(U8) -> List(U8)
    trim_spaces_bytes = |bytes| {
        len = List.len(bytes)
        start = skip_sp(bytes, 0, len)
        end = trim_sp_end(bytes, len)
        if start >= end { [] } else { List.sublist(bytes, { start: start, len: end - start }) }
    }

    skip_sp : List(U8), U64, U64 -> U64
    skip_sp = |bytes, idx, len| {
        if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_sp(bytes, idx + 1, len) } else { idx }
    }

    trim_sp_end : List(U8), U64 -> U64
    trim_sp_end = |bytes, end| {
        if end == 0 { 0 } else if byte_at(bytes, end - 1) == 32 { trim_sp_end(bytes, end - 1) } else { end }
    }

    byte_at : List(U8), U64 -> U8
    byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

    bytes_to_str : List(U8) -> Str
    bytes_to_str = |bytes| match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

# --- Inline expect tests ---

# Safe URL checks match renderer.mjs
expect Ui.is_safe_url("https://example.com/app")
expect Ui.is_safe_url("http://localhost:8080/x")
expect Ui.is_safe_url("id://any/graph/v2/obj/abc")
expect Ui.is_safe_url("./apps/chess.wasm")
expect Ui.is_safe_url("../shared/a.wasm")
expect Ui.is_safe_url("/home")
expect Ui.is_safe_url("#section")
expect !Ui.is_safe_url("javascript:alert(1)")
expect !Ui.is_safe_url("data:text/html,<script>")
expect !Ui.is_safe_url("//evil.example/x")
expect !Ui.is_safe_url("/\\evil.example/x")
expect !Ui.is_safe_url("https://example.com/\u(1b)bad")

# Full 32 core #5849 elements + 4 additive elements + raw parse cleanly via RocJson.decode
expect {
    sample_doc = Ui.doc(
        "Demo \u(1b)[31mTitle\u(1b)[0m",
        Ui.document([
            Ui.page("Home", [
                Ui.nav("Primary", [
                    Ui.link("/home", "Home"),
                    Ui.link_action("id://any/graph/v2/obj/1", "Graph", "open_graph"),
                ]),
                Ui.toolbar("Main Tools", [
                    Ui.button("refresh", "Refresh"),
                    Ui.menu("More", [Ui.menu_item("export", "Export PDF")]),
                ]),
                Ui.split("v", [30, 70], [
                    Ui.sidebar("Navigation", [
                        Ui.tabs("Views", [
                            Ui.tab("Overview", Bool.True, "tab_overview"),
                            Ui.tab("Settings", Bool.False, "tab_settings"),
                        ]),
                    ]),
                    Ui.panel("Workspace", [
                        Ui.section("Summary", [
                            Ui.heading(2, "Welcome"),
                            Ui.rich_text([
                                Ui.inline("Hello "),
                                Ui.strong("bold"),
                                Ui.inline(" and "),
                                Ui.emphasis("italic"),
                            ]),
                            Ui.card("Details", [
                                Ui.list("ordered", [
                                    Ui.item_text("First"),
                                    Ui.item([Ui.inline("Second "), Ui.strong("item")]),
                                ]),
                                Ui.table("Scores", [
                                    Ui.row([Ui.header_cell("Player"), Ui.header_cell("Pts")]),
                                    Ui.row([Ui.data_cell("Ann"), Ui.data_cell("42")]),
                                ]),
                                Ui.image("./logo.png", "Logo"),
                            ]),
                            Ui.master_detail(
                                "Threads",
                                Ui.list("unordered", [Ui.item_text("Thread 1")]),
                                Ui.detail("Selected", [Ui.text("Body")]),
                            ),
                            Ui.form("save_profile", [
                                Ui.field("text", "Name", "profile.name", "Ann"),
                                Ui.choice_field("Role", "profile.role", [
                                    { value: "user", label: "User" },
                                    { value: "admin", label: "Admin" },
                                ], "user"),
                                Ui.alert("success", "Saved"),
                                Ui.button("submit", "Save"),
                            ]),
                            Ui.settings("Preferences", [
                                Ui.preference("toggle", "Compact", "ui.compact", "true"),
                                Ui.choice_preference("Theme", "ui.theme", [
                                    { value: "light", label: "Light" },
                                    { value: "dark", label: "Dark" },
                                ], "dark"),
                            ]),
                            Ui.dialog("Confirm", "dialog.open", Bool.True, [
                                Ui.note("Unsaved changes will be preserved."),
                            ]),
                            Ui.embed_slot({
                                kind: "wasm",
                                app_id: "chess",
                                slot: "main",
                                mode: "embed",
                                src: "./apps/chess-web.wasm",
                                caps: ["players"],
                                fallback: "Chess requires WASM",
                            }),
                            Ui.raw("html", "<b>literal</b>"),
                        ]),
                    ]),
                ]),
                Ui.status_bar_text("Status", "Ready"),
            ]),
        ]),
        [Ui.action("refresh", "refresh", "Refresh")],
    )
    json = Ui.render_json(sample_doc)
    decoded = RocJson.decode(json)
    valid_envelope = match decoded {
        Ok(root_obj) => {
            k_ok = match RocJson.get(root_obj, "kind") {
                Ok(val) => match RocJson.as_string(val) {
                    Ok("semantic") => Bool.True
                    _ => Bool.False
                }
                Err(_) => Bool.False
            }
            v_ok = match RocJson.get(root_obj, "version") {
                Ok(val) => match RocJson.as_number(val) {
                    Ok("1") => Bool.True
                    _ => Bool.False
                }
                Err(_) => Bool.False
            }
            t_ok = match RocJson.get(root_obj, "title") {
                Ok(val) => match RocJson.as_string(val) {
                    Ok("Demo Title") => Bool.True
                    _ => Bool.False
                }
                Err(_) => Bool.False
            }
            k_ok and v_ok and t_ok
        }
        Err(_) => Bool.False
    }
    projected = Ui.text_projection(sample_doc)
    valid_envelope
    and Str.contains(json, "\"kind\":\"embed-slot\",\"attrs\":{\"kind\":\"wasm\",\"app\":\"chess\",\"slot\":\"main\",\"mode\":\"embed\",\"src\":\"./apps/chess-web.wasm\",\"caps\":[\"players\"],\"fallback\":\"Chess requires WASM\"}")
    and Str.contains(json, "\"kind\":\"split\",\"attrs\":{\"dir\":\"v\",\"weights\":[30,70]}")
    and Str.contains(json, "\"kind\":\"tab\",\"attrs\":{\"title\":\"Overview\",\"label\":\"Overview\",\"active\":true,\"action\":\"tab_overview\"},\"text\":\"Overview\"")
    and Str.contains(json, "\"kind\":\"dialog\",\"attrs\":{\"title\":\"Confirm\",\"show\":\"dialog.open\",\"open\":true}")
    and Str.contains(json, "\"kind\":\"field\",\"attrs\":{\"kind\":\"text\",\"label\":\"Name\",\"bind\":\"profile.name\",\"name\":\"profile.name\",\"value\":\"Ann\"}")
    and Str.contains(json, "\"kind\":\"preference\",\"attrs\":{\"kind\":\"toggle\",\"label\":\"Compact\",\"bind\":\"ui.compact\",\"name\":\"ui.compact\",\"value\":true}")
    and Str.contains(json, "\"children\":[\"Hello \",{\"kind\":\"strong\",\"text\":\"bold\"},\" and \",{\"kind\":\"emphasis\",\"text\":\"italic\"}]")
    and !Line.has_escape(json)
    and !Line.has_escape(projected)
    and Str.contains(projected, "Demo Title")
    and Str.contains(projected, "Hello **bold** and _italic_")
    and Str.contains(projected, "[Embed wasm:chess@main (embed)]")
    and Str.contains(projected, "Fallback: Chess requires WASM")
    and Str.contains(projected, "Actions: [Refresh]")
}

# Forbidden presentation attributes are dropped by with_attr; universal attrs allowed
expect {
    n = Ui.with_attr(Ui.with_assert(Ui.text("hi"), "tone accent"), "style", StrVal("color:red"))
    n2 = Ui.with_attr(n, "class", StrVal("evil"))
    json = Ui.render_json(Ui.doc("T", n2, []))
    Str.contains(json, "\"assert\":\"tone accent\"")
    and !Str.contains(json, "\"style\"")
    and !Str.contains(json, "\"class\"")
}

# Unsafe URLs are stripped from image/link/embed-slot
expect {
    d = Ui.doc("Sec", Ui.page("P", [
        Ui.image("javascript:alert(1)", "bad"),
        Ui.link("data:text/html,x", "badlink"),
        Ui.embed_slot({ kind: "wasm", app_id: "a", slot: "s", mode: "embed", src: "//evil/x.wasm", caps: [], fallback: "fb" }),
    ]), [])
    json = Ui.render_json(d)
    !Str.contains(json, "javascript:")
    and !Str.contains(json, "data:text/html")
    and !Str.contains(json, "//evil")
}

# Heading levels clamp to 1..=6, closed dialogs are hidden in text_projection, and every projected line has zero control chars
expect {
    d = Ui.doc("Clamp", Ui.page("P", [
        Ui.heading(0, "Min"),
        Ui.heading(9, "Max"),
        Ui.list("description", [Ui.item_text("Term\u(1b)[31m\u(07)\u(9b)")]),
        Ui.alert("error", "Boom"),
        Ui.dialog("Hidden", "d.open", Bool.False, [Ui.text("Secret")]),
        Ui.embed_slot({ kind: "app", app_id: "notes", slot: "side", mode: "integrate", src: "/apps/notes", caps: [], fallback: "" }),
        Ui.raw("css", "body { color: red }"),
    ]), [])
    json = Ui.render_json(d)
    proj = Ui.text_projection(d)
    lines = Str.split_on(proj, "\n")
    no_ctrl = !List.any(lines, Line.has_control)
    no_ctrl
    and Str.contains(json, "\"level\":1")
    and Str.contains(json, "\"level\":6")
    and Str.contains(json, "\"kind\":\"description\"")
    and Str.contains(json, "\"kind\":\"error\"")
    and Str.contains(json, "\"open\":false")
    and Str.contains(json, "\"mode\":\"integrate\"")
    and Str.contains(json, "\"kind\":\"raw\",\"attrs\":{\"kind\":\"css\"}")
    and !Str.contains(proj, "Secret")
    and Str.contains(proj, "[error] Boom")
    and Str.contains(proj, "[raw:css] body { color: red }")
}

# Checkbox fields and toggle preferences emit JSON booleans and clean text_projection
expect {
    d = Ui.doc("Toggles", Ui.page("P", [
        Ui.preference("toggle", "Sound", "pref.sound", "false"),
        Ui.preference("toggle", "Compact", "pref.compact", "true"),
        Ui.field("checkbox", "Agree", "form.agree", "false"),
        Ui.field("checkbox", "Subscribe", "form.sub", "YES"),
        Ui.field("checkbox", "EmptyOff", "form.empty", ""),
    ]), [])
    json = Ui.render_json(d)
    proj = Ui.text_projection(d)
    Str.contains(json, "\"bind\":\"pref.sound\",\"name\":\"pref.sound\",\"value\":false")
    and Str.contains(json, "\"bind\":\"pref.compact\",\"name\":\"pref.compact\",\"value\":true")
    and Str.contains(json, "\"bind\":\"form.agree\",\"name\":\"form.agree\",\"value\":false")
    and Str.contains(json, "\"bind\":\"form.sub\",\"name\":\"form.sub\",\"value\":true")
    and Str.contains(json, "\"bind\":\"form.empty\",\"name\":\"form.empty\",\"value\":false")
    and Str.contains(proj, "Sound (toggle): false")
    and Str.contains(proj, "Compact (toggle): true")
    and Str.contains(proj, "Agree [checkbox]: false")
    and Str.contains(proj, "Subscribe [checkbox]: true")
    and Str.contains(proj, "EmptyOff [checkbox]: false")
}

# Negative and huge heading levels clamp cleanly to 1..=6 without trapping (both via with_attr and raw Element)
expect {
    neg_via_attr = Ui.with_attr(Ui.heading(1, "Boom"), "level", IntVal(-1))
    big_via_attr = Ui.with_attr(Ui.heading(1, "Huge"), "level", IntVal(999999))
    raw_neg = Element({ kind: "heading", attrs: [{ key: "level", value: IntVal(-1) }], text: "RawNeg", has_text: Bool.True, children: [] })
    raw_big = Element({ kind: "heading", attrs: [{ key: "level", value: IntVal(100000000) }], text: "RawBig", has_text: Bool.True, children: [] })
    proj_neg = Ui.text_projection(Ui.doc("T", neg_via_attr, []))
    proj_big = Ui.text_projection(Ui.doc("T", big_via_attr, []))
    proj_raw = Ui.text_projection(Ui.doc("T", Ui.page("P", [raw_neg, raw_big]), []))
    json_neg = Ui.render_json(Ui.doc("T", neg_via_attr, []))
    json_big = Ui.render_json(Ui.doc("T", big_via_attr, []))
    Str.contains(proj_neg, "\n# Boom")
    and Str.contains(proj_big, "\n###### Huge")
    and Str.contains(proj_raw, "# RawNeg")
    and Str.contains(proj_raw, "###### RawBig")
    and Str.contains(json_neg, "\"level\":1")
    and Str.contains(json_big, "\"level\":6")
}

# with_attr validates to/href/src case-insensitively and blocks unsafe URLs
expect {
    bad_to = Ui.with_attr(Ui.link("/safe", "x"), "to", StrVal("javascript:alert(9)"))
    bad_href = Ui.with_attr(Ui.text("h"), "href", StrVal("javascript:alert(1)"))
    bad_src = Ui.with_attr(Ui.image("/ok.png", "img"), "SRC", StrVal("data:text/html,<script>"))
    bad_ctrl = Ui.with_attr(Ui.link("/safe", "c"), "to", StrVal("https://example.com/\u(1b)bad"))
    good_to = Ui.with_attr(Ui.link("/old", "ok"), "to", StrVal("https://example.com/new"))
    d = Ui.doc("UrlSec", Ui.page("P", [bad_to, bad_href, bad_src, bad_ctrl, good_to]), [])
    json = Ui.render_json(d)
    proj = Ui.text_projection(d)
    !Str.contains(json, "javascript:")
    and !Str.contains(json, "data:text/html")
    and !Str.contains(proj, "javascript:")
    and !Str.contains(proj, "data:text/html")
    and Str.contains(json, "\"to\":\"/safe\"")
    and Str.contains(json, "\"src\":\"/ok.png\"")
    and Str.contains(json, "\"to\":\"https://example.com/new\"")
}

# semantic/2 kinds (#21537): the document is emitted as version 2, values and tones are normalised, and text_projection matches id-core
expect {
    d = Ui.doc("V2", Ui.page("P", [
        Ui.meter("Disk", 3, 10, "GB"),
        Ui.meter("Broken", 3, 0, ""),
        Ui.badge("LOUD", "3 stale"),
        Ui.toast("error", ""),
        Ui.badge("success", "\u(a0)\u(3000)"),
        Ui.sparkline("Load", [1, 5, 3, 9]),
        Ui.sparkline("Empty", []),
        Ui.tree("Files", [
            Ui.text("dropped"),
            Ui.tree_item("src", Bool.False, [Ui.tree_item("main.rs", Bool.True, [])]),
            Ui.tree_item("", Bool.True, []),
            Ui.tree_item("\u(a0)", Bool.True, []),
        ]),
    ]), [])
    json = Ui.render_json(d)
    proj = Ui.text_projection(d)
    Str.starts_with(json, "{\"kind\":\"semantic\",\"version\":2,")
    and Str.contains(json, "{\"kind\":\"meter\",\"attrs\":{\"label\":\"Disk\",\"value\":3,\"max\":10,\"unit\":\"GB\"}")
    and Str.contains(json, "{\"kind\":\"badge\",\"attrs\":{\"tone\":\"info\"}")
    and Str.contains(json, "{\"kind\":\"toast\",\"attrs\":{\"tone\":\"error\"}")
    and Str.contains(json, "\"points\":\"1,5,3,9\"")
    and Str.contains(json, "\"expanded\":false")
    and Str.contains(json, "\"label\":\"(untitled)\"")
    and !Str.contains(json, "dropped")
    and Str.contains(proj, "Disk: 3/10 GB")
    and Str.contains(proj, "Broken: unknown")
    and Str.contains(proj, "[info] 3 stale")
    and Str.contains(proj, "[error] error")
    and Str.contains(proj, "[success] success")
    and !Str.contains(json, "\u(a0)")
    and Str.contains(proj, "Load: 1 5 3 9")
    and Str.contains(proj, "Empty: no data")
    and Str.contains(proj, "== Files ==")
    and Str.contains(proj, "- src")
    and Str.contains(proj, "- main.rs")
}

# A document with no semantic/2 kind stays version 1, and a sparkline keeps only its last 512 points
expect {
    plain = Ui.render_json(Ui.doc("V1", Ui.page("P", [Ui.text("hi"), Ui.alert("warning", "careful")]), []))
    long = Ui.render_json(Ui.doc("Long", Ui.sparkline("S", List.repeat(7, 600)), []))
    kept = Str.join_with(List.repeat("7", 512), ",")
    Str.starts_with(plain, "{\"kind\":\"semantic\",\"version\":1,")
    and Str.contains(long, "\"points\":\"${kept}\"")
}

# Inspection and fluent builder helpers: kind_of, has_attr, with_id, with_title, with_action, is_semantic_v2
expect {
    btn = Ui.with_title(Ui.with_id(Ui.text("Launch"), "launch-btn"), "Open Super")
    d1 = Ui.with_action(Ui.doc("Reception", Ui.page("P", [btn]), []), Ui.action("go", "open", "Go"))
    d2 = Ui.doc("Metrics", Ui.page("P", [Ui.badge("info", "ok")]), [])
    Ui.kind_of(btn) == "text"
    and Ui.kind_of(Ui.inline("raw")) == ""
    and Ui.has_attr(btn, "ID")
    and Ui.has_attr(btn, "title")
    and !Ui.has_attr(btn, "class")
    and !Ui.has_attr(Ui.inline("raw"), "id")
    and List.len(d1.actions) == 1
    and !Ui.is_semantic_v2(d1)
    and Ui.is_semantic_v2(d2)
}

# Declarative table capability attributes consumed by id-render parse_table_caps
expect {
    caps = {
        sortable: Bool.True,
        resizable: Bool.True,
        filterable: Bool.True,
        searchable: Bool.True,
        default_sort: "0:asc",
    }
    tbl = Ui.table_with_caps("Items", caps, [Ui.row([Ui.header_cell("Name")])])
    rendered = Ui.render_json(Ui.doc("T", Ui.page("P", [tbl]), []))
    Ui.has_attr(tbl, "sortable")
    and Ui.has_attr(tbl, "resizable")
    and Ui.has_attr(tbl, "filterable")
    and Ui.has_attr(tbl, "searchable")
    and Ui.has_attr(tbl, "default-sort")
    and Str.contains(rendered, "\"sortable\":\"true\"")
    and Str.contains(rendered, "\"resizable\":\"true\"")
    and Str.contains(rendered, "\"filterable\":\"true\"")
    and Str.contains(rendered, "\"searchable\":\"true\"")
    and Str.contains(rendered, "\"default-sort\":\"0:asc\"")
}

