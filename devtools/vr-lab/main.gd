# Carbonian VR lab: a seated desk scene to check the tracking, pointing, grabbing and latency, in the system's
# palette (/var/lib/carbonian/palette/palette, followed live: a palette change recolours the scene within a second).
#
# Seated, no locomotion: the stage origin is the floor; a desk at seated height in front, objects on it; a floor grid
# and a horizon. Each controller casts a ray from its aim pose; the trigger grabs what the ray points at, the grip what
# the hand touches; letting go throws it with the hand's velocity. A panel in front shows the frame rate and time, and
# per controller its tracking state, position and buttons. The desk is placed in front of the head once it is
# tracked, and again on recenter (the left controller's menu button, or R in the window).
extends Node3D

const PALETTE_PATH := "/var/lib/carbonian/palette/palette"
const DESK_HEIGHT := 0.72
const DESK_DISTANCE := 1.15
const RAY_LENGTH := 3.0

var xr_interface: XRInterface
var origin: XROrigin3D
var camera: XRCamera3D
var hands := {}            # "left"/"right" -> {controller, ray, marker, cast, held, hold_parent, last_pos, velocity}
var palette := {}
var palette_mtime := 0
var materials := {}        # role -> StandardMaterial3D (recoloured on a palette change)
var grid_material: ShaderMaterial
var sky_material: ProceduralSkyMaterial
var panel: Label3D
var grabbables: Array[RigidBody3D] = []
var workspace: Node3D      # the desk, its objects and the panel: placed relative to the head (recenter)
var placed := false
var frame_times: Array[float] = []
var record: FileAccess       # VR_LAB_RECORD=<dir>: the poses the app sees, one line a frame
var markers: FileAccess      # and the moments marked with B or Y (or M on the keyboard)
var marker_count := 0
var menu_down_at := -1.0     # the left menu button: a press recenters, held 1.5 s quits
const MENU_HOLD_QUIT := 1.5
var last_marker := ""


func _ready() -> void:
	_load_palette()
	_build_environment()
	_build_room()
	_build_rig()
	_build_panel()
	_apply_palette()

	xr_interface = XRServer.find_interface("OpenXR")
	if xr_interface and xr_interface.is_initialized():
		get_viewport().use_xr = true
		DisplayServer.window_set_vsync_mode(DisplayServer.VSYNC_DISABLED)
	else:
		push_error("OpenXR is not running (is carbonian-vr started?)")

	_open_record()

	var t := Timer.new()
	t.wait_time = 1.0
	t.autostart = true
	t.timeout.connect(_check_palette)
	add_child(t)


func quit_lab(reason: String) -> void:
	# The record is flushed and the OpenXR session ended cleanly (the runtime keeps no half-dead client); the
	# line on stdout tells vr-record.sh it was a clean quit.
	print("[vr-lab] quit: %s" % reason)
	if record != null:
		record.flush()
		markers.flush()
	get_tree().quit()


func _notification(what: int) -> void:
	if what == NOTIFICATION_WM_CLOSE_REQUEST:
		quit_lab("window closed")


# --- recording ---------------------------------------------------------------------------------------------------

func _open_record() -> void:
	var dir := OS.get_environment("VR_LAB_RECORD")
	if dir == "":
		return
	record = FileAccess.open(dir.path_join("app_poses.csv"), FileAccess.WRITE)
	markers = FileAccess.open(dir.path_join("markers.csv"), FileAccess.WRITE)
	if record == null or markers == null:
		push_error("Cannot write the record in %s" % dir)
		record = null
		markers = null
		return
	var cols := "unix_s,frame_s"
	for d in ["head", "left", "right"]:
		cols += ",%s_px,%s_py,%s_pz,%s_qx,%s_qy,%s_qz,%s_qw,%s_conf" % [d, d, d, d, d, d, d, d]
	record.store_line(cols)
	markers.store_line("unix_s,hand,note")


func _pose_cols(t: Transform3D, conf: String) -> String:
	var q := t.basis.get_rotation_quaternion()
	return ",%.5f,%.5f,%.5f,%.5f,%.5f,%.5f,%.5f,%s" % [t.origin.x, t.origin.y, t.origin.z, q.x, q.y, q.z, q.w, conf]


func _record_frame(delta: float) -> void:
	if record == null:
		return
	var line := "%.6f,%.6f" % [Time.get_unix_time_from_system(), delta]
	line += _pose_cols(camera.global_transform, "head")
	for side in ["left", "right"]:
		var c: XRController3D = hands[side]["controller"]
		line += _pose_cols(c.global_transform, _confidence(c))
	record.store_line(line)


func mark(hand: String) -> void:
	marker_count += 1
	last_marker = "%s %s" % [hand, Time.get_time_string_from_system()]
	if markers != null:
		markers.store_line("%.6f,%s,%d" % [Time.get_unix_time_from_system(), hand, marker_count])
		markers.flush()
		record.flush()


# --- palette -------------------------------------------------------------------------------------------------------

func _load_palette() -> void:
	palette = {
		"background": Color("#101010"), "surface": Color("#1c1c1c"), "surface_2": Color("#262626"),
		"foreground": Color("#d0d0d0"), "accent": Color("#d09030"), "highlight": Color("#e0b050"),
		"muted": Color("#707070"), "line": Color("#404040"),
	}
	for i in 16:
		palette["color%d" % i] = Color.from_hsv(i / 16.0, 0.6, 0.9)
	var f := FileAccess.open(PALETTE_PATH, FileAccess.READ)
	if f == null:
		return
	while not f.eof_reached():
		var line := f.get_line().strip_edges()
		var eq := line.find("=")
		if eq <= 0 or line.begins_with("#"):
			continue
		var value := line.substr(eq + 1).strip_edges()
		if value.begins_with("#") and value.length() == 7:
			palette[line.substr(0, eq)] = Color(value)
		elif line.begins_with("label="):
			palette["label"] = value
	palette_mtime = FileAccess.get_modified_time(PALETTE_PATH)


func _check_palette() -> void:
	if FileAccess.file_exists(PALETTE_PATH) and FileAccess.get_modified_time(PALETTE_PATH) != palette_mtime:
		_load_palette()
		_apply_palette()


func _material(role: String, emissive := false) -> StandardMaterial3D:
	if materials.has(role):
		return materials[role]
	var m := StandardMaterial3D.new()
	m.roughness = 0.8
	if emissive:
		m.emission_enabled = true
		m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	materials[role] = m
	return m


func _apply_palette() -> void:
	for role in materials:
		var m: StandardMaterial3D = materials[role]
		var c: Color = palette.get(role, palette["accent"])
		m.albedo_color = c
		if m.emission_enabled:
			m.emission = c
	if grid_material:
		grid_material.set_shader_parameter("base_color", palette["background"])
		grid_material.set_shader_parameter("line_color", palette["line"])
		grid_material.set_shader_parameter("accent_color", palette["accent"])
	if sky_material:
		sky_material.sky_top_color = palette["background"]
		sky_material.sky_horizon_color = palette["surface_2"].lerp(palette["accent"], 0.25)
		sky_material.ground_horizon_color = palette["surface_2"]
		sky_material.ground_bottom_color = palette["background"]
	if panel:
		panel.modulate = palette["foreground"]
		panel.outline_modulate = palette["background"]


# --- scene ---------------------------------------------------------------------------------------------------------

func _build_environment() -> void:
	var env := Environment.new()
	env.background_mode = Environment.BG_SKY
	var sky := Sky.new()
	sky_material = ProceduralSkyMaterial.new()
	sky_material.sun_angle_max = 0.0
	sky.sky_material = sky_material
	env.sky = sky
	env.ambient_light_source = Environment.AMBIENT_SOURCE_SKY
	env.ambient_light_energy = 0.6
	var we := WorldEnvironment.new()
	we.environment = env
	add_child(we)

	var light := DirectionalLight3D.new()
	light.rotation_degrees = Vector3(-55, 30, 0)
	light.light_energy = 0.9
	add_child(light)


func _build_room() -> void:
	# floor: a grid every 50 cm, the accent on the axes
	var floor := MeshInstance3D.new()
	var plane := PlaneMesh.new()
	plane.size = Vector2(40, 40)
	floor.mesh = plane
	var shader := Shader.new()
	shader.code = """
shader_type spatial;
render_mode unshaded;
uniform vec4 base_color : source_color;
uniform vec4 line_color : source_color;
uniform vec4 accent_color : source_color;
varying vec3 world_pos;
void vertex() { world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz; }
void fragment() {
	vec2 cell = abs(fract(world_pos.xz / 0.5 - 0.5) - 0.5) / fwidth(world_pos.xz / 0.5);
	float grid = 1.0 - min(min(cell.x, cell.y), 1.0);
	vec2 axis = abs(world_pos.xz) / fwidth(world_pos.xz);
	float ax = 1.0 - min(min(axis.x, axis.y) / 1.5, 1.0);
	float fade = clamp(1.0 - length(world_pos.xz) / 18.0, 0.0, 1.0);
	vec3 c = mix(base_color.rgb, line_color.rgb, grid * fade);
	ALBEDO = mix(c, accent_color.rgb, ax * fade);
}
"""
	grid_material = ShaderMaterial.new()
	grid_material.shader = shader
	floor.material_override = grid_material
	add_child(floor)

	# a horizon ring, far, in the accent
	var ring := MeshInstance3D.new()
	var torus := TorusMesh.new()
	torus.inner_radius = 29.9
	torus.outer_radius = 30.0
	ring.mesh = torus
	ring.material_override = _material("accent", true)
	add_child(ring)

	# the desk, at seated height, with its objects and the panel: one node, placed in front of the head
	workspace = Node3D.new()
	add_child(workspace)
	var desk := StaticBody3D.new()
	desk.position = Vector3(0, DESK_HEIGHT - 0.02, -DESK_DISTANCE)
	var desk_mesh := MeshInstance3D.new()
	var box := BoxMesh.new()
	box.size = Vector3(1.2, 0.04, 0.6)
	desk_mesh.mesh = box
	desk_mesh.material_override = _material("surface_2")
	desk.add_child(desk_mesh)
	var desk_shape := CollisionShape3D.new()
	var shape := BoxShape3D.new()
	shape.size = box.size
	desk_shape.shape = shape
	desk.add_child(desk_shape)
	workspace.add_child(desk)

	var floor_body := StaticBody3D.new()
	var floor_shape := CollisionShape3D.new()
	var wb := WorldBoundaryShape3D.new()
	floor_shape.shape = wb
	floor_body.add_child(floor_shape)
	add_child(floor_body)

	# objects to grab: cubes and a sphere, each in a palette colour
	var roles := ["color1", "color2", "color3", "color4", "color5", "color6"]
	for i in roles.size():
		var body := RigidBody3D.new()
		body.mass = 0.2
		body.position = Vector3(-0.4 + i * 0.16, DESK_HEIGHT + 0.06, -DESK_DISTANCE + 0.05)
		var mi := MeshInstance3D.new()
		var cs := CollisionShape3D.new()
		if i == roles.size() - 1:
			var sm := SphereMesh.new()
			sm.radius = 0.04
			sm.height = 0.08
			mi.mesh = sm
			var ss := SphereShape3D.new()
			ss.radius = 0.04
			cs.shape = ss
		else:
			var bm := BoxMesh.new()
			bm.size = Vector3(0.07, 0.07, 0.07)
			mi.mesh = bm
			var bs := BoxShape3D.new()
			bs.size = bm.size
			cs.shape = bs
		mi.material_override = _material(roles[i])
		body.add_child(mi)
		body.add_child(cs)
		workspace.add_child(body)
		grabbables.append(body)


func _build_rig() -> void:
	origin = XROrigin3D.new()
	add_child(origin)
	camera = XRCamera3D.new()
	camera.position = Vector3(0, 1.2, 0)
	origin.add_child(camera)
	for side in ["left", "right"]:
		var c := XRController3D.new()
		c.tracker = side + "_hand"
		c.pose = "aim"
		origin.add_child(c)

		var ray := MeshInstance3D.new()
		var cyl := CylinderMesh.new()
		cyl.top_radius = 0.002
		cyl.bottom_radius = 0.002
		cyl.height = RAY_LENGTH
		ray.mesh = cyl
		ray.rotation_degrees = Vector3(-90, 0, 0)
		ray.position = Vector3(0, 0, -RAY_LENGTH / 2.0)
		ray.material_override = _material("accent", true)
		c.add_child(ray)

		var hand := MeshInstance3D.new()
		var hb := BoxMesh.new()
		hb.size = Vector3(0.04, 0.03, 0.09)
		hand.mesh = hb
		hand.material_override = _material("muted")
		c.add_child(hand)

		var marker := MeshInstance3D.new()
		var mk := SphereMesh.new()
		mk.radius = 0.012
		mk.height = 0.024
		marker.mesh = mk
		marker.material_override = _material("highlight", true)
		marker.visible = false
		add_child(marker)

		var cast := RayCast3D.new()
		cast.target_position = Vector3(0, 0, -RAY_LENGTH)
		c.add_child(cast)

		var touch := Area3D.new()
		var ts := CollisionShape3D.new()
		var sp := SphereShape3D.new()
		sp.radius = 0.06
		ts.shape = sp
		touch.add_child(ts)
		c.add_child(touch)

		hands[side] = {"controller": c, "ray": ray, "marker": marker, "cast": cast, "touch": touch,
			"held": null, "hold_parent": null, "last_pos": Vector3.ZERO, "velocity": Vector3.ZERO}
		c.button_pressed.connect(_on_button.bind(side, true))
		c.button_released.connect(_on_button.bind(side, false))


func _build_panel() -> void:
	panel = Label3D.new()
	panel.position = Vector3(0, 1.45, -DESK_DISTANCE - 0.55)
	panel.font_size = 28
	panel.pixel_size = 0.0012
	panel.outline_size = 6
	panel.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	panel.billboard = BaseMaterial3D.BILLBOARD_DISABLED
	workspace.add_child(panel)


# --- grabbing ------------------------------------------------------------------------------------------------------

func recenter() -> void:
	# The desk (and its objects and the panel) in front of the head, where it looks, ~45 cm below the eyes (a desk
	# for someone seated), whatever the tracking origin is (the stage origin can be a sensor, not the seat).
	var head := camera.global_transform
	var forward := -head.basis.z
	forward.y = 0.0
	if forward.length() < 0.01:
		return
	forward = forward.normalized()
	var eyes_y := head.origin.y
	# the workspace's local frame: its -Z is "forward", its origin at the seat (under the head, eyes - 1.2 m)
	var t := Transform3D(Basis.looking_at(forward, Vector3.UP), Vector3(head.origin.x, eyes_y - 1.2, head.origin.z))
	workspace.global_transform = t
	# objects lying around are put back on the desk
	for i in grabbables.size():
		var body := grabbables[i]
		if body.get_parent() == workspace:
			body.linear_velocity = Vector3.ZERO
			body.angular_velocity = Vector3.ZERO
			body.position = Vector3(-0.4 + i * 0.16, DESK_HEIGHT + 0.06, -DESK_DISTANCE + 0.05)
			body.rotation = Vector3.ZERO
	placed = true


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed and not event.echo:
		if event.keycode == KEY_ESCAPE or event.keycode == KEY_Q or \
				(event.keycode == KEY_C and event.ctrl_pressed):
			quit_lab("key")
		elif event.keycode == KEY_R:
			recenter()
		elif event.keycode == KEY_M:
			mark("key")


func _on_button(button: String, side: String, pressed: bool) -> void:
	if pressed:
		print("[vr-lab] button %s %s" % [side, button])
	if button == "menu_button":
		if pressed:
			menu_down_at = Time.get_ticks_msec() / 1000.0
		elif menu_down_at >= 0.0:
			menu_down_at = -1.0
			recenter()
		return
	if pressed and button == "by_button":
		mark(side)
		return
	var h: Dictionary = hands[side]
	if button in ["trigger_click", "trigger"]:
		if pressed:
			var cast: RayCast3D = h["cast"]
			if cast.is_colliding() and cast.get_collider() is RigidBody3D:
				_grab(side, cast.get_collider())
		else:
			_release(side)
	elif button in ["grip_click", "grip"]:
		if pressed:
			for body in (h["touch"] as Area3D).get_overlapping_bodies():
				if body is RigidBody3D:
					_grab(side, body)
					break
		else:
			_release(side)


func _grab(side: String, body: RigidBody3D) -> void:
	var h: Dictionary = hands[side]
	if h["held"] != null:
		return
	var t := body.global_transform
	body.freeze = true
	body.get_parent().remove_child(body)
	(h["controller"] as Node3D).add_child(body)
	body.global_transform = t
	h["held"] = body


func _release(side: String) -> void:
	var h: Dictionary = hands[side]
	var body: RigidBody3D = h["held"]
	if body == null:
		return
	var t := body.global_transform
	body.get_parent().remove_child(body)
	workspace.add_child(body)
	body.global_transform = t
	body.freeze = false
	body.linear_velocity = h["velocity"]
	h["held"] = null


# --- every frame ---------------------------------------------------------------------------------------------------

func _process(delta: float) -> void:
	if not placed and Engine.get_process_frames() > 90 and camera.global_position.length() > 0.05:
		recenter()
	frame_times.append(delta)
	if frame_times.size() > 90:
		frame_times.pop_front()

	for side in hands:
		var h: Dictionary = hands[side]
		var c: XRController3D = h["controller"]
		var p := c.global_position
		if delta > 0.0:
			h["velocity"] = (p - h["last_pos"]) / delta
		h["last_pos"] = p
		var cast: RayCast3D = h["cast"]
		var marker: MeshInstance3D = h["marker"]
		marker.visible = cast.is_colliding()
		if cast.is_colliding():
			marker.global_position = cast.get_collision_point()

	_record_frame(delta)
	if menu_down_at >= 0.0 and Time.get_ticks_msec() / 1000.0 - menu_down_at >= MENU_HOLD_QUIT:
		menu_down_at = -1.0
		quit_lab("left menu button held")

	if Engine.get_process_frames() % 9 == 0:
		_update_panel()


func _confidence(c: XRController3D) -> String:
	var pose := c.get_pose()
	if pose == null or not c.get_has_tracking_data():
		return "lost"
	match pose.tracking_confidence:
		XRPose.XR_TRACKING_CONFIDENCE_HIGH: return "6dof"
		XRPose.XR_TRACKING_CONFIDENCE_LOW: return "3dof"
		_: return "none"


func _update_panel() -> void:
	var avg := 0.0
	var worst := 0.0
	for t in frame_times:
		avg += t
		worst = max(worst, t)
	avg /= max(frame_times.size(), 1)
	var text := "Carbonian VR lab   palette: %s   recenter: left menu (or R)   quit: hold left menu 1.5 s (or Esc, q)\n" % palette.get("label", "?")
	text += "%.0f fps   frame %.1f ms (worst %.1f ms)\n" % [1.0 / max(avg, 0.0001), avg * 1000.0, worst * 1000.0]
	var hp := camera.global_position
	text += "head   %+6.1f %+6.1f %+6.1f cm\n" % [hp.x * 100, hp.y * 100, hp.z * 100]
	for side in ["left", "right"]:
		var h: Dictionary = hands[side]
		var c: XRController3D = h["controller"]
		var p := c.global_position
		var v: Vector3 = h["velocity"]
		var trig := c.get_float("trigger")
		var grip := c.get_float("grip")
		text += "%-5s  %-4s %+6.1f %+6.1f %+6.1f cm  %4.2f m/s  trig %.2f grip %.2f%s\n" % [
			side, _confidence(c), p.x * 100, p.y * 100, p.z * 100, v.length(), trig, grip,
			"  holding" if h["held"] != null else ""]
	if record != null:
		text += "recording   B/Y marks a bad moment: %d marked%s\n" % [
			marker_count, ("  (last " + last_marker + ")") if last_marker != "" else ""]
	panel.text = text
