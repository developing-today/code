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
var action_bar: HFlowContainer
var command_input: LineEdit
var send_button: Button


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

	action_bar = HFlowContainer.new()
	action_bar.add_theme_constant_override("h_separation", 8)
	action_bar.add_theme_constant_override("v_separation", 6)
	action_bar.visible = false
	column.add_child(action_bar)

	var input_row := HBoxContainer.new()
	input_row.add_theme_constant_override("separation", 8)
	column.add_child(input_row)

	command_input = LineEdit.new()
	command_input.placeholder_text = "Type a command and press Enter or Send…"
	command_input.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	command_input.clear_button_enabled = true
	command_input.editable = false
	command_input.text_submitted.connect(_on_command_submitted)
	input_row.add_child(command_input)

	send_button = Button.new()
	send_button.text = "Send"
	send_button.disabled = true
	send_button.pressed.connect(_on_send_pressed)
	input_row.add_child(send_button)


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
	_set_interactive_enabled(true)


func _set_interactive_enabled(enabled: bool) -> void:
	if command_input != null:
		command_input.editable = enabled
	if send_button != null:
		send_button.disabled = not enabled


func _on_send_pressed() -> void:
	_on_command_submitted(command_input.text)


func _on_command_submitted(raw_text: String) -> void:
	if not _is_session_open():
		return
	var trimmed := raw_text.strip_edges()
	if trimmed.is_empty():
		return
	_send_input_bytes((trimmed + "\n").to_utf8_buffer())
	command_input.clear()


func _is_session_open() -> bool:
	return peer != null and join_sent and peer.get_ready_state() == WebSocketPeer.STATE_OPEN


func _send_input_bytes(bytes: PackedByteArray) -> void:
	if not _is_session_open() or bytes.is_empty():
		return
	var frame := {
		"type": "input",
		"data_hex": bytes.hex_encode(),
	}
	var error := peer.send_text(JSON.stringify(frame))
	if error != OK:
		_set_status("Could not send input frame (%s)" % error, true)


func _unhandled_key_input(event: InputEvent) -> void:
	if not _is_session_open() or smoke_mode:
		return
	if not event is InputEventKey:
		return
	var key_event := event as InputEventKey
	if not key_event.pressed or key_event.echo:
		return
	var focused := get_viewport().gui_get_focus_owner()
	if focused is LineEdit or focused is TextEdit:
		return
	var bytes := _key_event_to_bytes(key_event)
	if not bytes.is_empty():
		_send_input_bytes(bytes)
		get_viewport().set_input_as_handled()


func _key_event_to_bytes(event: InputEventKey) -> PackedByteArray:
	match event.keycode:
		KEY_ENTER, KEY_KP_ENTER:
			return PackedByteArray([0x0d])
		KEY_BACKSPACE:
			return PackedByteArray([0x7f])
		KEY_TAB:
			return PackedByteArray([0x09])
		KEY_ESCAPE:
			return PackedByteArray([0x1b])
		KEY_UP:
			return "\u001b[A".to_utf8_buffer()
		KEY_DOWN:
			return "\u001b[B".to_utf8_buffer()
		KEY_RIGHT:
			return "\u001b[C".to_utf8_buffer()
		KEY_LEFT:
			return "\u001b[D".to_utf8_buffer()
	if event.unicode > 0:
		return String.chr(event.unicode).to_utf8_buffer()
	return PackedByteArray()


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
				_rebuild_semantic_actions(frame.get("surface"))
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
			# ignored by this presenter slice.
			pass


func _clear_action_bar() -> void:
	if action_bar == null:
		return
	for child in action_bar.get_children():
		child.queue_free()
	action_bar.visible = false


func _dict_str(dict: Dictionary, key: String, fallback: String = "") -> String:
	var raw: Variant = dict.get(key, null)
	if raw == null:
		return fallback
	return str(raw)


func _rebuild_semantic_actions(surface: Variant) -> void:
	_clear_action_bar()
	if not surface is Dictionary:
		return
	if _dict_str(surface, "kind", "") != "semantic":
		return
	var entries: Array[Dictionary] = []
	var seen_actions: Dictionary = {}
	var actions: Variant = surface.get("actions")
	if actions is Array:
		for item in actions:
			if item is Dictionary:
				var act := _dict_str(item, "action", "").strip_edges()
				var lbl := _dict_str(item, "label", act).strip_edges()
				if not act.is_empty() and not seen_actions.has(act):
					seen_actions[act] = true
					entries.append({"label": lbl if not lbl.is_empty() else act, "action": act})
	_collect_semantic_node_buttons(surface.get("root"), entries, seen_actions)
	for entry in entries:
		var btn := Button.new()
		btn.text = str(entry["label"])
		var cmd := str(entry["action"])
		btn.pressed.connect(func() -> void: _send_input_bytes((cmd + "\n").to_utf8_buffer()))
		action_bar.add_child(btn)
	action_bar.visible = not entries.is_empty()


func _collect_semantic_node_buttons(node: Variant, entries: Array[Dictionary], seen: Dictionary) -> void:
	if not node is Dictionary or entries.size() >= 24:
		return
	if _dict_str(node, "kind", "") == "button":
		var attrs: Variant = node.get("attrs")
		var act := ""
		if attrs is Dictionary:
			act = _dict_str(attrs, "action", _dict_str(attrs, "command", "")).strip_edges()
		var lbl := _dict_str(node, "text", act).strip_edges()
		if act.is_empty():
			act = lbl
		if not act.is_empty() and not seen.has(act):
			seen[act] = true
			entries.append({"label": lbl if not lbl.is_empty() else act, "action": act})
	var children: Variant = node.get("children")
	if children is Array:
		for child in children:
			_collect_semantic_node_buttons(child, entries, seen)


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
	_set_interactive_enabled(false)
	_clear_action_bar()
	set_process(false)


func _set_status(message: String, is_error := false) -> void:
	status_label.text = message
	status_label.modulate = Color(1.0, 0.45, 0.4) if is_error else Color(0.75, 0.9, 1.0)


func _exit_tree() -> void:
	_close_peer()
