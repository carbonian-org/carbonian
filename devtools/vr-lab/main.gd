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
var gun_mode := false        # X toggles: a foam dart gun in each hand, targets at random places
var targets: Array[StaticBody3D] = []
var darts: Array[RigidBody3D] = []
var shots := 0
var hits := 0
var shots_log: FileAccess    # VR_LAB_RECORD: each shot, its aim error and whether it hit
const TARGET_COUNT := 5
const AUTO_RATE := 12.0      # darts a second per hand with the trigger held, in automatic
const MAX_DARTS := 2000      # the oldest go first beyond it
var auto_fire := false       # A (right) toggles, in gun mode
const TARGET_STAGES := [1.5, 2.5, 4.0, 6.0, 10.0]  # m: Y (left) steps through them, in gun mode
var target_stage := 1
var trigger_held := {"left": false, "right": false}
var next_shot_at := {"left": 0.0, "right": 0.0}
const DART_SPEED := 28.0     # m/s: with full gravity it drops ~6 cm over 3 m
const DART_LIFE := 60.0     # s: darts stay this long (a stress test for Godot's physics and rendering)
const DART_GRAVITY := 1.0
const DART_MASS := 0.03       # kg: heavy enough to knock the desk's blocks (0.2 kg) about
const SIGHT_ZERO := 3.0      # m: where the iron sights meet the dart's path
const SIGHT_HEIGHT := 0.035  # m: the sight line over the bore
var menu_down_at := -1.0     # the left menu button: a press recenters, held 1.5 s quits
const MENU_HOLD_QUIT := 1.5
var last_marker := ""


func _ready() -> void:
	_load_palette()
	_build_environment()
	_build_room()
	_build_rig()
	_build_veil()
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


# The lab comes in from black and goes out to black (the home fades in after it): a black veil in front of the
# eyes, its alpha tweened.
const FADE_IN_S := 0.4
const FADE_OUT_S := 0.3
var veil_mat: StandardMaterial3D
var veil: MeshInstance3D
var quitting := false


func _build_veil() -> void:
	veil_mat = StandardMaterial3D.new()
	veil_mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	veil_mat.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	veil_mat.no_depth_test = true
	veil_mat.render_priority = 127
	veil_mat.albedo_color = Color(0, 0, 0, 1)
	var quad := QuadMesh.new()
	quad.size = Vector2(4, 4)
	veil = MeshInstance3D.new()
	veil.mesh = quad
	veil.material_override = veil_mat
	veil.position = Vector3(0, 0, -0.2)
	veil.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	camera.add_child(veil)
	var tw := create_tween()
	tw.tween_interval(0.15)   # the first frames, while the session settles
	tw.tween_property(veil_mat, "albedo_color:a", 0.0, FADE_IN_S)
	tw.tween_callback(func(): veil.visible = false)


func quit_lab(reason: String) -> void:
	if quitting:
		return
	quitting = true
	if veil_mat == null:
		_quit_now(reason)
		return
	veil.visible = true
	var tw := create_tween()
	tw.tween_property(veil_mat, "albedo_color:a", 1.0, FADE_OUT_S)
	tw.tween_callback(_quit_now.bind(reason))


func _quit_now(reason: String) -> void:
	# The record is flushed and the OpenXR session ended cleanly (the runtime keeps no half-dead client); the
	# line on stdout tells vr-record.sh it was a clean quit.
	print("[vr-lab] quit: %s" % reason)
	if record != null:
		record.flush()
		markers.flush()
	if shots_log != null:
		shots_log.flush()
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
	shots_log = FileAccess.open(dir.path_join("shots.csv"), FileAccess.WRITE)
	if shots_log != null:
		shots_log.store_line("unix_s,hand,ox,oy,oz,dx,dy,dz,aim_error_deg,target,hit,hit_offset_m")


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
	// the floor darker than the palette's background; the grid only a hint of where things are, the axes a little more
	vec3 base = base_color.rgb * 0.45;
	vec3 c = mix(base, line_color.rgb, grid * fade * 0.2);
	ALBEDO = mix(c, accent_color.rgb, ax * fade * 0.3);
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


# The gaze (XR_EXT_eye_gaze_interaction; Carbonian's runtime turns it with the mouse, vr.conf gaze): a thin ray
# and a dot where it meets something, to try it.
var gaze: XRController3D
var gaze_dot: MeshInstance3D
var gaze_cast: RayCast3D


func _build_gaze() -> void:
	gaze = XRController3D.new()
	gaze.tracker = "/user/eyes_ext"
	gaze.pose = "default"
	origin.add_child(gaze)
	var ray := MeshInstance3D.new()
	var cyl := CylinderMesh.new()
	cyl.top_radius = 0.001
	cyl.bottom_radius = 0.001
	cyl.height = RAY_LENGTH
	ray.mesh = cyl
	ray.rotation_degrees = Vector3(-90, 0, 0)
	ray.position = Vector3(0, -0.05, -RAY_LENGTH / 2.0 - 0.3)   # a little under the eyes, from 30 cm ahead
	ray.material_override = _material("highlight", true)
	gaze.add_child(ray)
	gaze_cast = RayCast3D.new()
	gaze_cast.target_position = Vector3(0, 0, -RAY_LENGTH)
	gaze.add_child(gaze_cast)
	gaze_dot = MeshInstance3D.new()
	var mk := SphereMesh.new()
	mk.radius = 0.02
	mk.height = 0.04
	gaze_dot.mesh = mk
	gaze_dot.material_override = _material("highlight", true)
	gaze_dot.visible = false
	add_child(gaze_dot)


var gaze_logged_at := 0.0


func _update_gaze() -> void:
	# once a second on stdout: whether the runtime gives a gaze, and where it points (yaw and pitch, degrees)
	var now := Time.get_ticks_msec() / 1000.0
	if now - gaze_logged_at >= 1.0:
		gaze_logged_at = now
		var f := -gaze.global_transform.basis.z
		print("[vr-lab] gaze: tracked %s, yaw %.1f, pitch %.1f" % [gaze.get_has_tracking_data(),
			rad_to_deg(atan2(-f.x, -f.z)), rad_to_deg(asin(clampf(f.y, -1.0, 1.0)))])
	gaze_dot.visible = gaze.get_has_tracking_data() and gaze_cast.is_colliding()
	if gaze_dot.visible:
		gaze_dot.global_position = gaze_cast.get_collision_point()


func _build_rig() -> void:
	origin = XROrigin3D.new()
	add_child(origin)
	camera = XRCamera3D.new()
	camera.position = Vector3(0, 1.2, 0)
	origin.add_child(camera)
	_build_gaze()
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

		var gun := _build_gun()
		gun.visible = false
		c.add_child(gun)

		hands[side] = {"controller": c, "ray": ray, "marker": marker, "cast": cast, "touch": touch, "gun": gun,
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

# vr.conf's eye_height (the head's height over the floor, seated: 135cm by default; the user's file wins)
func eye_height() -> float:
	var h := 1.35
	for path in ["/etc/carbonian/vr.conf", OS.get_environment("HOME") + "/.config/carbonian/vr.conf"]:
		var f := FileAccess.open(path, FileAccess.READ)
		if f == null:
			continue
		while not f.eof_reached():
			var w := f.get_line().strip_edges().split(" ", false)
			if w.size() >= 2 and w[0] == "eye_height":
				var v := w[1]
				if v.ends_with("cm"):
					h = v.trim_suffix("cm").to_float() / 100.0
				elif v.ends_with("m"):
					h = v.trim_suffix("m").to_float()
	return clampf(h, 0.8, 2.2)


func recenter() -> void:
	# The desk (and its objects and the panel) in front of the head, where it looks, ~45 cm below the eyes (a desk
	# for someone seated), whatever the tracking origin is (the stage origin can be a sensor, not the seat).
	# the room raised or lowered so the head is eye_height above the floor (vr.conf; seated: 135 cm)
	origin.position.y += eye_height() - camera.global_transform.origin.y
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
	if pressed and button == "by_button" and gun_mode and side == "left":
		target_stage = (target_stage + 1) % TARGET_STAGES.size()
		for t in targets:
			_place_target(t)
		_update_panel()
		return
	if pressed and button == "by_button":
		mark(side)
		return
	if pressed and button == "ax_button" and side == "left":
		set_gun_mode(not gun_mode)
		return
	var h: Dictionary = hands[side]
	if gun_mode and pressed and button == "ax_button" and side == "right":
		auto_fire = not auto_fire
		_update_panel()
		return
	if gun_mode and button in ["trigger_click", "trigger"]:
		trigger_held[side] = pressed
		if pressed:
			fire(side)
			next_shot_at[side] = Time.get_ticks_msec() / 1000.0 + 1.0 / AUTO_RATE
		return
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
	_update_gaze()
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
	_update_darts(delta)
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
	if gun_mode:
		text += "darts in scene: %d   " % darts.size()
		text += "darts: %d hits / %d shots (%.0f%%)   %s (A)   targets at %.1f m (Y)   X: back to pointing\n" % [
			hits, shots, 100.0 * hits / max(shots, 1), "AUTOMATIC" if auto_fire else "single shot",
			TARGET_STAGES[target_stage]]
	else:
		text += "X: dart guns and targets\n"
	if record != null:
		text += "recording   B/Y marks a bad moment: %d marked%s\n" % [
			marker_count, ("  (last " + last_marker + ")") if last_marker != "" else ""]
	panel.text = text

# --- dart guns and targets -------------------------------------------------------------------------------------------

func _build_gun() -> Node3D:
	# The aim pose's -Z is where it points: the barrel runs along it, the grip hangs below.
	var gun := Node3D.new()
	var body := MeshInstance3D.new()
	var bb := BoxMesh.new()
	bb.size = Vector3(0.035, 0.05, 0.16)
	body.mesh = bb
	body.position = Vector3(0, 0, -0.05)
	body.material_override = _material("surface_2")
	gun.add_child(body)
	var barrel := MeshInstance3D.new()
	var bc := CylinderMesh.new()
	bc.top_radius = 0.012
	bc.bottom_radius = 0.012
	bc.height = 0.12
	barrel.mesh = bc
	barrel.rotation_degrees = Vector3(-90, 0, 0)
	barrel.position = Vector3(0, 0.005, -0.17)
	barrel.material_override = _material("color3")
	gun.add_child(barrel)
	var grip := MeshInstance3D.new()
	var gb := BoxMesh.new()
	gb.size = Vector3(0.03, 0.09, 0.035)
	grip.mesh = gb
	grip.position = Vector3(0, -0.06, 0.0)
	grip.rotation_degrees = Vector3(15, 0, 0)
	grip.material_override = _material("muted")
	gun.add_child(grip)
	_build_sights(gun)
	return gun


func _build_sights(gun: Node3D) -> void:
	# Iron sights: a rear notch (two posts) and a front post, zeroed at SIGHT_ZERO: the line over them meets the
	# dart's path there, the sight line being SIGHT_HEIGHT over the bore and the dart falling on the way.
	var t := SIGHT_ZERO / DART_SPEED
	var drop := 0.5 * 9.8 * DART_GRAVITY * t * t
	var rear_z := 0.0
	var front_z := -0.215
	var bore_y := 0.005
	var rear_top := bore_y + SIGHT_HEIGHT
	# The line from the rear notch to the point of impact at SIGHT_ZERO (below the bore line by `drop`).
	var slope := (rear_top - (bore_y - drop)) / (SIGHT_ZERO - rear_z)
	var front_top := rear_top - slope * (rear_z - front_z)
	for x in [-0.006, 0.006]:
		var post := MeshInstance3D.new()
		var pb := BoxMesh.new()
		pb.size = Vector3(0.004, 0.012, 0.004)
		post.mesh = pb
		post.position = Vector3(x, rear_top - 0.006, rear_z)
		post.material_override = _material("foreground")
		gun.add_child(post)
	var base := MeshInstance3D.new()
	var bb := BoxMesh.new()
	bb.size = Vector3(0.016, 0.006, 0.006)
	base.mesh = bb
	base.position = Vector3(0, rear_top - 0.015, rear_z)
	base.material_override = _material("foreground")
	gun.add_child(base)
	var front := MeshInstance3D.new()
	var fb := BoxMesh.new()
	var front_h := front_top - (bore_y + 0.012)
	fb.size = Vector3(0.003, front_h, 0.003)
	front.mesh = fb
	front.position = Vector3(0, front_top - front_h / 2.0, front_z)
	front.material_override = _material("foreground")
	gun.add_child(front)
	var dot := MeshInstance3D.new()
	var dm := SphereMesh.new()
	dm.radius = 0.0025
	dm.height = 0.005
	dot.mesh = dm
	dot.position = Vector3(0, front_top, front_z)
	dot.material_override = _material("highlight", true)
	gun.add_child(dot)


func set_gun_mode(on: bool) -> void:
	gun_mode = on
	for side in hands:
		var h: Dictionary = hands[side]
		(h["gun"] as Node3D).visible = on
		(h["ray"] as Node3D).visible = not on
		(h["marker"] as Node3D).visible = false
		(h["cast"] as RayCast3D).enabled = not on
		if on and h["held"] != null:
			_release(side)
	trigger_held = {"left": false, "right": false}
	if on:
		shots = 0
		hits = 0
		for i in TARGET_COUNT:
			var t := _build_target()
			targets.append(t)
			add_child(t)
			_place_target(t)
	else:
		for t in targets:
			t.queue_free()
		targets.clear()
		for d in darts:
			d.queue_free()
		darts.clear()
	_update_panel()


func _build_target() -> StaticBody3D:
	# A disc facing the shooter: red rim, white ring, red centre; 24 cm across.
	var t := StaticBody3D.new()
	t.set_meta("target", true)
	var shape := CollisionShape3D.new()
	var cyl := CylinderShape3D.new()
	cyl.radius = 0.12
	cyl.height = 0.02
	shape.shape = cyl
	shape.rotation_degrees = Vector3(90, 0, 0)
	t.add_child(shape)
	var rings := [[0.12, "color1"], [0.08, "color15"], [0.035, "color1"]]
	for i in rings.size():
		var m := MeshInstance3D.new()
		var cm := CylinderMesh.new()
		cm.top_radius = rings[i][0]
		cm.bottom_radius = rings[i][0]
		cm.height = 0.02 + i * 0.002
		m.mesh = cm
		m.rotation_degrees = Vector3(90, 0, 0)
		m.material_override = _material(rings[i][1], i == 2)
		t.add_child(m)
	return t


func _place_target(t: StaticBody3D) -> void:
	# In front of the seat at the stage's distance (+-15%), spread wider the farther, between knee and above-head
	# height (higher and wider far away), not on another one.
	var frame := workspace.global_transform
	var dist: float = TARGET_STAGES[target_stage]
	var spread := 0.6 * dist
	for attempt in 20:
		var local := Vector3(randf_range(-spread, spread), randf_range(0.6, 1.2 + 0.25 * dist),
			-dist * randf_range(0.85, 1.15))
		var p := frame * local
		var clear := true
		for other in targets:
			if other != t and other.is_inside_tree() and other.global_position.distance_to(p) < 0.5:
				clear = false
		if clear or attempt == 19:
			t.global_position = p
			break
	var eye := camera.global_position
	t.look_at(Vector3(eye.x, t.global_position.y, eye.z), Vector3.UP)


func fire(side: String) -> void:
	var h: Dictionary = hands[side]
	var c: XRController3D = h["controller"]
	var muzzle: Transform3D = c.global_transform * Transform3D(Basis(), Vector3(0, 0.005, -0.24))
	var dir := -c.global_transform.basis.z.normalized()

	var dart := RigidBody3D.new()
	dart.mass = DART_MASS
	# Darts do not collide with darts (layer 2, not in their mask): thousands of pairs for nothing.
	dart.collision_layer = 2
	dart.collision_mask = 1
	dart.gravity_scale = DART_GRAVITY
	dart.continuous_cd = true
	dart.contact_monitor = true
	dart.max_contacts_reported = 1
	dart.set_meta("born", Time.get_ticks_msec() / 1000.0)
	dart.set_meta("side", side)
	var shape := CollisionShape3D.new()
	var cap := CapsuleShape3D.new()
	cap.radius = 0.008
	cap.height = 0.07
	shape.shape = cap
	shape.rotation_degrees = Vector3(90, 0, 0)
	dart.add_child(shape)
	var body := MeshInstance3D.new()
	var cm := CapsuleMesh.new()
	cm.radius = 0.008
	cm.height = 0.07
	body.mesh = cm
	body.rotation_degrees = Vector3(90, 0, 0)
	body.material_override = _material("color3")
	dart.add_child(body)
	var tip := MeshInstance3D.new()
	var tm := SphereMesh.new()
	tm.radius = 0.01
	tm.height = 0.02
	tip.mesh = tm
	tip.position = Vector3(0, 0, -0.035)
	tip.material_override = _material("color1")
	dart.add_child(tip)
	add_child(dart)
	dart.global_transform = muzzle
	dart.linear_velocity = dir * DART_SPEED + (h["velocity"] as Vector3)
	dart.body_entered.connect(_on_dart_hit.bind(dart))
	darts.append(dart)
	shots += 1
	# One kick per 100 ms per hand at most: on automatic a pulse per dart (12/s) flooded the controllers' radio.
	var now := Time.get_ticks_msec() / 1000.0
	if now - float(h.get("last_kick", 0.0)) >= 0.1:
		h["last_kick"] = now
		c.trigger_haptic_pulse("haptic", 0.0, 0.6, 0.04, 0.0)

	# The aim error: the angle between where the gun points and the nearest target's centre (no ballistics),
	# the tracking's share of a miss.
	var best := 180.0
	var best_i := -1
	for i in targets.size():
		var to := (targets[i].global_position - muzzle.origin).normalized()
		var a := rad_to_deg(acos(clamp(dir.dot(to), -1.0, 1.0)))
		if a < best:
			best = a
			best_i = i
	dart.set_meta("aim_error", best)
	dart.set_meta("aim_target", best_i)
	dart.set_meta("origin", muzzle.origin)
	dart.set_meta("dir", dir)


func _on_dart_hit(other: Node, dart: RigidBody3D) -> void:
	if dart.has_meta("done"):
		return
	dart.set_meta("done", true)
	# One report per dart: resting darts keep touching the floor, and each contact came here (with the panel
	# and the log rewritten), hundreds a frame with a few hundred darts down: 347 ms a frame at 1000.
	dart.set_deferred("contact_monitor", false)
	var hit := other is StaticBody3D and other.has_meta("target")
	var offset := -1.0
	if hit:
		hits += 1
		var t := other as StaticBody3D
		# Off the centre in the target's plane (the dart stops with its middle a few cm before the face).
		var rel := dart.global_position - t.global_position
		var normal := t.global_transform.basis.z.normalized()
		offset = (rel - normal * rel.dot(normal)).length()
		# The dart sticks; the target moves elsewhere a moment later.
		dart.freeze = true
		var tw := create_tween()
		tw.tween_interval(0.35)
		tw.tween_callback(_place_target.bind(t))
		var c: XRController3D = hands[dart.get_meta("side")]["controller"]
		c.trigger_haptic_pulse("haptic", 0.0, 1.0, 0.08, 0.0)
	_log_shot(dart, hit, targets.find(other) if hit else -1, offset)


func _log_shot(dart: RigidBody3D, hit: bool, target: int, offset: float) -> void:
	if shots_log == null:
		return
	var o: Vector3 = dart.get_meta("origin")
	var d: Vector3 = dart.get_meta("dir")
	shots_log.store_line("%.6f,%s,%.4f,%.4f,%.4f,%.4f,%.4f,%.4f,%.3f,%d,%d,%.4f" % [Time.get_unix_time_from_system(),
		dart.get_meta("side"), o.x, o.y, o.z, d.x, d.y, d.z, dart.get_meta("aim_error"),
		target if hit else dart.get_meta("aim_target"), 1 if hit else 0, offset])


func _update_darts(_delta: float) -> void:
	if gun_mode and auto_fire:
		var t := Time.get_ticks_msec() / 1000.0
		for side in trigger_held:
			if trigger_held[side] and t >= next_shot_at[side]:
				fire(side)
				next_shot_at[side] = max(next_shot_at[side] + 1.0 / AUTO_RATE, t - 0.5 / AUTO_RATE)
	while darts.size() > MAX_DARTS:
		var old: RigidBody3D = darts.pop_front()
		if is_instance_valid(old):
			if not old.has_meta("done"):
				old.set_meta("done", true)
				_log_shot(old, false, -1, -1.0)
			old.queue_free()
	# Darts leave along the barrel; setting their transform here would undo the physics step.
	var now := Time.get_ticks_msec() / 1000.0
	for i in range(darts.size() - 1, -1, -1):
		var d := darts[i]
		if not is_instance_valid(d):
			darts.remove_at(i)
			continue
		# A dart at rest is frozen: no longer simulated (they used to stay active, every one every step).
		if not d.freeze and now - float(d.get_meta("born")) > 0.5 and d.linear_velocity.length() < 0.05 \
				and d.angular_velocity.length() < 0.1:
			d.freeze = true
		if now - float(d.get_meta("born")) > DART_LIFE or d.global_position.y < -2.0:
			if not d.has_meta("done"):
				d.set_meta("done", true)
				_log_shot(d, false, -1, -1.0)
			d.queue_free()
			darts.remove_at(i)
			continue
