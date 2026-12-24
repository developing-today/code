extends Control

## Minimal Godot shell for the public ID WebSocket contract. The world host
## runs the unchanged Sketch app and sends its view; this scene is only a
## presenter and never loads or edits the app's source.

const POLL_PACKET_LIMIT := 32

var peer: WebSocketPeer
var join_sent := false
var release_request: HTTPRequest
var pending_grant := ""
var selected_world := "lobby"
var active_module_hash := ""
var snapshot_id: Dictionary = {}
var smoke_snapshot_received := false
var smoke_mode := false
var smoke_finished := false
var smoke_last_peer_state := -1

var endpoint: LineEdit
var capability: LineEdit
var world_name: LineEdit
var connect_button: Button
var status_label: Label
var view_text: RichTextLabel


func _ready() -> void:
	_build_ui()
	set_process(false)
	# Smoke configuration is process/browser memory only, never project settings.
	var config: Dictionary = {}
	if OS.has_feature("web"):
		var raw: Variant = JavaScriptBridge.eval("JSON.stringify(window.__ID_GODOT_SMOKE || null)")
		if raw is String:
			var parsed: Variant = JSON.parse_string(raw)
			if parsed is Dictionary:
				config = parsed
	elif OS.get_environment("ID_GODOT_SMOKE") == "1":
		config = {"url": OS.get_environment("ID_WORLD_WS_URL"),
			"capability": OS.get_environment("ID_WORLD_CAPABILITY"),
			"world": OS.get_environment("ID_WORLD_NAME")}
	if not config.is_empty():
		smoke_mode = true
		endpoint.text = str(config.get("url", ""))
		capability.text = str(config.get("capability", ""))
		world_name.text = str(config.get("world", "lobby"))
		if OS.has_feature("web"):
			JavaScriptBridge.eval("delete window.__ID_GODOT_SMOKE")
		_on_connect_pressed()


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

	world_name = LineEdit.new()
	world_name.text = "lobby"
	world_name.placeholder_text = "World name"
	column.add_child(world_name)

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

	selected_world = world_name.text.strip_edges()
	if selected_world.is_empty():
		_set_status("Enter a world name", true)
		return
	# Clear the password control immediately; hold the grant only until join.
	pending_grant = grant
	capability.clear()
	connect_button.disabled = true
	endpoint.editable = false
	world_name.editable = false
	release_request = HTTPRequest.new()
	release_request.timeout = 15.0
	add_child(release_request)
	release_request.request_completed.connect(_on_release_completed)
	var scheme := "https://" if url.begins_with("wss://") else "http://"
	var authority := url.substr(url.find("://") + 3).get_slice("/", 0)
	var release_url := scheme + authority + "/api/world/current-release?world=" + selected_world.uri_encode()
	var error := release_request.request(release_url, PackedStringArray(["Authorization: Bearer " + grant]))
	if error != OK:
		_close_peer()
		_set_status("Module preflight could not start", true)
		return
	_set_status("Checking active world module…")


func _on_release_completed(result: int, response_code: int, _headers: PackedStringArray, body: PackedByteArray) -> void:
	if smoke_mode and not OS.has_feature("web"):
		print("ID_GODOT_PREFLIGHT " + JSON.stringify({"result": result, "http_status": response_code}))
	elif smoke_mode:
		print("ID_GODOT_WEB_PREFLIGHT " + JSON.stringify({"result": result, "http_status": response_code}))
	release_request.queue_free()
	release_request = null
	if result != HTTPRequest.RESULT_SUCCESS or response_code != 200:
		_close_peer()
		_set_status("Active module preflight was refused", true)
		return
	var proof: Variant = JSON.parse_string(body.get_string_from_utf8())
	var hash_value: Variant = proof.get("active_module_hash") if proof is Dictionary else null
	var hash_pattern := RegEx.new()
	hash_pattern.compile("^[0-9a-f]{64}$")
	if not hash_value is String or hash_pattern.search(str(hash_value)) == null:
		_close_peer()
		_set_status("Active module preflight omitted a valid module hash", true)
		return
	active_module_hash = hash_value
	if smoke_mode and not OS.has_feature("web"):
		print("ID_GODOT_HASH_VALID")
	elif smoke_mode:
		print("ID_GODOT_WEB_HASH_VALID")
	peer = WebSocketPeer.new()
	var error := peer.connect_to_url(endpoint.text.strip_edges())
	if smoke_mode and OS.has_feature("web"):
		print("ID_GODOT_WEB_CONNECT_RESULT " + str(error))
	if error != OK:
		_close_peer()
		_set_status("WebSocket connection could not start", true)
		return
	_set_status("Connecting…")
	set_process(true)


func _process(_delta: float) -> void:
	if peer == null:
		set_process(false)
		return

	peer.poll()
	var ready_state := peer.get_ready_state()
	if smoke_mode and OS.has_feature("web") and ready_state != smoke_last_peer_state:
		smoke_last_peer_state = ready_state
		var close_code := -2
		if ready_state == WebSocketPeer.STATE_CLOSED:
			close_code = peer.get_close_code()
		print("ID_GODOT_WEB_PEER_STATE %d %d %d" % [ready_state, peer.get_available_packet_count(), close_code])
	match ready_state:
		WebSocketPeer.STATE_OPEN:
			if not join_sent:
				_send_join()
			if peer != null:
				_read_packets()
		WebSocketPeer.STATE_CLOSING:
			# Admission can send its refusal and close in one poll. Consume the
			# queued application frame instead of treating closure as evidence.
			_read_packets()
			_set_status("Closing…")
		WebSocketPeer.STATE_CLOSED:
			_read_packets()
			var code := peer.get_close_code()
			var reason := peer.get_close_reason()
			_close_peer()
			_set_status("Disconnected (%s%s)" % [code, ": " + reason if not reason.is_empty() else ""], true)


func _send_join() -> void:
	var frame := {
		"type": "join",
		"capability": pending_grant,
		"world": selected_world,
		"expected_module_hash": active_module_hash,
		"after": null,
		"screen_patches": false,
		"screen_msgpack": false,
		"screen_compress": false,
	}
	var error := peer.send_text(JSON.stringify(frame))
	pending_grant = ""
	if error != OK:
		_close_peer()
		_set_status("Could not send join frame (%s)" % error, true)
		return
	join_sent = true
	if smoke_mode and not OS.has_feature("web"):
		print("ID_GODOT_JOIN_SENT")
	elif smoke_mode:
		print("ID_GODOT_WEB_JOIN_SENT")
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
	if smoke_mode and not OS.has_feature("web"):
		var frame_type := str(frame.get("type", ""))
		if frame_type in ["error", "snapshot", "view", "event", "reply"]:
			print("ID_GODOT_FRAME " + frame_type)
	elif smoke_mode:
		var web_frame_type := str(frame.get("type", ""))
		if web_frame_type in ["error", "snapshot", "view"]:
			print("ID_GODOT_WEB_FRAME " + web_frame_type)
	match str(frame.get("type", "")):
		"snapshot":
			smoke_snapshot_received = true
			var snapshot: Variant = frame.get("snapshot")
			var sequence: Variant = snapshot.get("current_sequence") if snapshot is Dictionary else null
			if snapshot is Dictionary and snapshot.get("world_id") == selected_world and (sequence is int or sequence is float) and sequence >= 0 and float(sequence) == floor(float(sequence)):
				snapshot_id = {"world_id": snapshot.get("world_id"), "current_sequence": sequence}
				_set_status("Connected to %s" % snapshot.get("world_id", "world"))
			else:
				_set_status("Received an invalid snapshot frame", true)
		"view":
			var data: Variant = frame.get("data")
			if data is String:
				view_text.text = data
				if smoke_mode:
					_report_smoke.call_deferred()
				_set_status("Connected; view revision %s" % frame.get("view_revision", "unknown"))
			else:
				_set_status("Received a view without text data", true)
		"error":
			if smoke_mode and not smoke_finished:
				smoke_finished = true
				# Never serialize host error text/code; it is not trusted output.
				var refusal := {"reason": "host-error", "snapshot_received": smoke_snapshot_received}
				if not OS.has_feature("web"):
					print("ID_GODOT_REFUSAL " + JSON.stringify(refusal))
					get_tree().quit()
			_set_status("World error: %s" % frame.get("message", "unspecified"), true)
		_:
			# Other contract frames (events, replies and future additions) are
			# ignored by this read-only initial-view slice.
			pass


func _report_smoke() -> void:
	if smoke_finished or snapshot_id.is_empty():
		return
	# Oracle: the actual visible RichTextLabel holds the unchanged app's markers
	# after a rendered frame, not a second implementation of the protocol.
	for marker in ["Sketch Canvas", "visible=0", "tombstones=0", "outcome=init"]:
		if not view_text.get_parsed_text().contains(marker):
			return
	var reporting_peer := peer
	var reporting_hash := active_module_hash
	await RenderingServer.frame_post_draw
	if smoke_finished or peer != reporting_peer or active_module_hash != reporting_hash or snapshot_id.is_empty():
		return
	for marker in ["Sketch Canvas", "visible=0", "tombstones=0", "outcome=init"]:
		if not view_text.get_parsed_text().contains(marker):
			return
	smoke_finished = true
	var report := {"active_module_hash": active_module_hash, "snapshot": snapshot_id,
		"view_text": view_text.get_parsed_text(), "drawn": view_text.is_visible_in_tree()}
	if OS.has_feature("web"):
		JavaScriptBridge.eval("window.__ID_GODOT_RESULT = " + JSON.stringify(report))
	else:
		print("ID_GODOT_RESULT " + JSON.stringify(report))
		get_tree().quit()


func _close_peer() -> void:
	if release_request != null:
		release_request.cancel_request()
		release_request.queue_free()
		release_request = null
	pending_grant = ""
	active_module_hash = ""
	snapshot_id = {}
	if connect_button != null:
		connect_button.disabled = false
		endpoint.editable = true
		world_name.editable = true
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
