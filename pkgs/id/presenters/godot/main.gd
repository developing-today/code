extends Control

## Minimal Godot shell for the public ID WebSocket contract. The world host
## runs the unchanged Sketch app and sends its view; this scene is only a
## presenter and never loads or edits the app's source.

const POLL_PACKET_LIMIT := 32

var peer: WebSocketPeer
var join_sent := false

var endpoint: LineEdit
var capability: LineEdit
var connect_button: Button
var status_label: Label
var view_text: RichTextLabel


func _ready() -> void:
	_build_ui()
	set_process(false)


func _build_ui() -> void:
	var margin := MarginContainer.new()
	margin.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	margin.add_theme_constant_override("margin_left", 24)
	margin.add_theme_constant_override("margin_top", 24)
	margin.add_theme_constant_override("margin_right", 24)
	margin.add_theme_constant_override("margin_bottom", 24)
	add_child(margin)

	var column := VBoxContainer.new()
	column.add_theme_constant_override("separation", 12)
	margin.add_child(column)

	var title := Label.new()
	title.text = "ID world — Godot presenter"
	title.add_theme_font_size_override("font_size", 24)
	column.add_child(title)

	var help := Label.new()
	help.text = "Connect to an ordinary ID world host. The host runs the unchanged Sketch app."
	help.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	column.add_child(help)

	endpoint = LineEdit.new()
	endpoint.placeholder_text = "wss://host.example/ws/world"
	endpoint.clear_button_enabled = true
	column.add_child(endpoint)

	capability = LineEdit.new()
	capability.placeholder_text = "World join capability"
	capability.secret = true
	capability.clear_button_enabled = true
	column.add_child(capability)

	connect_button = Button.new()
	connect_button.text = "Connect"
	connect_button.pressed.connect(_on_connect_pressed)
	column.add_child(connect_button)

	status_label = Label.new()
	status_label.text = "Disconnected"
	column.add_child(status_label)

	var separator := HSeparator.new()
	column.add_child(separator)

	view_text = RichTextLabel.new()
	view_text.bbcode_enabled = false
	view_text.fit_content = false
	view_text.scroll_active = true
	view_text.size_flags_vertical = Control.SIZE_EXPAND_FILL
	view_text.text = "The world's initial view will appear here."
	column.add_child(view_text)


func _on_connect_pressed() -> void:
	_close_peer()
	var url := endpoint.text.strip_edges()
	var grant := capability.text.strip_edges()
	if not (url.begins_with("ws://") or url.begins_with("wss://")):
		_set_status("Enter a ws:// or wss:// world URL", true)
		return
	if grant.is_empty():
		_set_status("Enter a world join capability", true)
		return

	peer = WebSocketPeer.new()
	var error := peer.connect_to_url(url)
	if error != OK:
		peer = null
		_set_status("WebSocket connection could not start (%s)" % error, true)
		return
	join_sent = false
	_set_status("Connecting…")
	set_process(true)


func _process(_delta: float) -> void:
	if peer == null:
		set_process(false)
		return

	peer.poll()
	match peer.get_ready_state():
		WebSocketPeer.STATE_OPEN:
			if not join_sent:
				_send_join()
			_read_packets()
		WebSocketPeer.STATE_CLOSING:
			_set_status("Closing…")
		WebSocketPeer.STATE_CLOSED:
			var code := peer.get_close_code()
			var reason := peer.get_close_reason()
			_set_status("Disconnected (%s%s)" % [code, ": " + reason if not reason.is_empty() else ""], true)
			peer = null
			set_process(false)


func _send_join() -> void:
	var frame := {
		"type": "join",
		"capability": capability.text.strip_edges(),
		"after": null,
		"screen_patches": false,
		"screen_msgpack": false,
		"screen_compress": false,
	}
	var error := peer.send_text(JSON.stringify(frame))
	if error != OK:
		_set_status("Could not send join frame (%s)" % error, true)
		return
	join_sent = true
	var size := get_viewport_rect().size
	var resize_frame := {
		"type": "resize",
		"width": clampi(roundi(size.x / 8.0), 1, 500),
		"height": clampi(roundi(size.y / 16.0), 1, 200),
	}
	error = peer.send_text(JSON.stringify(resize_frame))
	if error != OK:
		_set_status("Could not send initial resize frame (%s)" % error, true)
		return
	_set_status("Joined; waiting for world snapshot…")


func _read_packets() -> void:
	var count := mini(peer.get_available_packet_count(), POLL_PACKET_LIMIT)
	for _index in range(count):
		var packet := peer.get_packet()
		if not peer.was_string_packet():
			_set_status("Unexpected binary frame; this baseline requests JSON views", true)
			continue
		var raw := packet.get_string_from_utf8()
		var parsed: Variant = JSON.parse_string(raw)
		if not parsed is Dictionary:
			_set_status("Received an unreadable world frame", true)
			continue
		_handle_frame(parsed)


func _handle_frame(frame: Dictionary) -> void:
	match str(frame.get("type", "")):
		"snapshot":
			var snapshot: Variant = frame.get("snapshot")
			if snapshot is Dictionary:
				_set_status("Connected to %s" % snapshot.get("world_id", "world"))
			else:
				_set_status("Received an invalid snapshot frame", true)
		"view":
			var data: Variant = frame.get("data")
			if data is String:
				view_text.text = data
				_set_status("Connected; view revision %s" % frame.get("view_revision", "unknown"))
			else:
				_set_status("Received a view without text data", true)
		"error":
			_set_status("World error: %s" % frame.get("message", "unspecified"), true)
		_:
			# Other contract frames (events, replies and future additions) are
			# ignored by this read-only initial-view slice.
			pass


func _close_peer() -> void:
	if peer != null:
		peer.close(1000, "presenter closed")
		peer = null
	join_sent = false
	set_process(false)


func _set_status(message: String, is_error := false) -> void:
	status_label.text = message
	status_label.modulate = Color(1.0, 0.45, 0.4) if is_error else Color(0.75, 0.9, 1.0)


func _exit_tree() -> void:
	_close_peer()
