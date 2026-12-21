-- resources/scripts/main.luau

local BLACK = cranberry.Color.new(0, 0, 0)
local WHITE = cranberry.Color.new(255, 255, 255)

local Key = cranberry.input.KeyboardButton
local Logger = cranberry.utils.Logger

Logger.debug("Cranberry Engine: инициализация сцены из Luau...")

local cubemap = cranberry.Cubemap.new({
  back = "./resources/textures/nebular/back.jpg",
  down = "./resources/textures/nebular/down.jpg",
  front = "./resources/textures/nebular/front.jpg",
  left = "./resources/textures/nebular/left.jpg",
  right = "./resources/textures/nebular/right.jpg",
  up = "./resources/textures/nebular/up.jpg",
});


-- 1. Ресурсы и материалы

-- Материал ящика
local crate_tex = cranberry.Texture.new_from_file("./resources/textures/crate/color.png", {
  purpose = cranberry.TexturePurpose.Color
})
local crate_ambient = cranberry.Texture.new_from_file("./resources/textures/crate/ambient.png", {
  purpose = cranberry.TexturePurpose.Ambient
})
local crate_displacement = cranberry.Texture.new_from_file("./resources/textures/crate/displacement.png", {
  purpose = cranberry.TexturePurpose.Displacement
})
local crate_normal = cranberry.Texture.new_from_file("./resources/textures/crate/normal.png", {
  purpose = cranberry.TexturePurpose.Normal
})
local crate_specular = cranberry.Texture.new_from_file("./resources/textures/crate/specular.png", {
  purpose = cranberry.TexturePurpose.Specular
})
local crate_mat = cranberry.Material.new({
  diffuse_texture = crate_tex,
  ambient_map = crate_ambient,
  displacement_map = crate_displacement,
  normal_map = crate_normal,
  specular_map = crate_specular
})

-- Материал кирпичной стены
local brick_color = cranberry.Texture.new_from_file("./resources/textures/brown-dirt-brick-wall/color.png")
local brick_ambient = cranberry.Texture.new_from_file("./resources/textures/brown-dirt-brick-wall/ambient.png", {
  purpose = cranberry.TexturePurpose.Ambient
})
local brick_displacement = cranberry.Texture.new_from_file("./resources/textures/brown-dirt-brick-wall/displacement.png", {
  purpose = cranberry.TexturePurpose.Displacement
})
local brick_normal = cranberry.Texture.new_from_file("./resources/textures/brown-dirt-brick-wall/normal.png", {
  purpose = cranberry.TexturePurpose.Normal
})
local brick_specular = cranberry.Texture.new_from_file("./resources/textures/brown-dirt-brick-wall/specular.png", {
  purpose = cranberry.TexturePurpose.Specular
})
local brick_mat = cranberry.Material.new({
  diffuse_texture = brick_color,
  ambient_map = brick_ambient,
  displacement_map = brick_displacement,
  normal_map = brick_normal,
  specular_map = brick_specular,
  displacement_scale = 0.04,
  specular_strength = 0.8,
  shininess = 128
});

local floor_mat = cranberry.Material.new({
  base_color = cranberry.Color.new(180, 175, 165),
  mirror = true,
  mirror_multiplier = 0.7
})

local sphere_mat = cranberry.Material.new({
  -- base_color = cranberry.Color.new(140, 210, 255),
  cubemap = cubemap,
  reflection_strength = 0.95,
  reflection_tint = cranberry.Color.new(230, 220, 128),
})
local hero_mat = cranberry.Material.new({
  base_color = cranberry.Color.new(255, 255, 180),
  diffuse_texture = crate_tex,
  ambient_map = crate_ambient,
  displacement_map = crate_displacement,
  normal_map = crate_normal,
  specular_map = crate_specular
})

local checkerboard_texture = cranberry.Texture.new(2, 2, {
  fill = WHITE
})
local checkerboard_material = cranberry.Material.new({
  diffuse_texture = checkerboard_texture,
})

-- 2. Геометрия сцены
local checkerboard_cube = cranberry.Mesh.new_cube(checkerboard_material)
checkerboard_cube:set_position(0.0, 0.0, 10.0)

local brick_cube = cranberry.Mesh.new_cube(brick_mat, 2, 2, 2);
brick_cube:set_position(5.0, 0.0, 10.0)

local cube = cranberry.Mesh.new_cube(crate_mat)
cube:set_position(0.0, 0.0, 5.0)

local floor = cranberry.Mesh.new_quad(floor_mat, 10.0, 10.0)
floor:set_position(0.0, -1.2, 5.0)
floor:rotate(math.rad(90.0), 0.0, 0.0)

local sphere = cranberry.Mesh.new_sphere(0.6, 24, 32, sphere_mat)
sphere:set_position(-1.8, -0.4, 5.5)

local torus = cranberry.Mesh.new_torus(0.55, 0.2, 32, 16, crate_mat)
torus:set_position(1.8, -0.3, 5.5)

-- 3. Освещение
local dir_light = cranberry.Light.new({
	type = "directional",
	intensity = 0.4,
	color = cranberry.Color.new(255, 240, 210),
})
dir_light:rotate(math.rad(35.0), math.rad(45.0), 0.0)

local point_light = cranberry.Light.new({
	type = "point",
	intensity = 4.0,
	range = 8.0,
	color = cranberry.Color.new(80, 180, 255),
})
point_light:set_position(-2.0, 1.0, 3.5)

local spot_light = cranberry.Light.new({
	type = "spot",
	intensity = 6.0,
	range = 10.0,
	inner_angle = math.rad(20.0),
	outer_angle = math.rad(35.0),
	color = cranberry.Color.new(255, 90, 90),
})
spot_light:set_position(2.2, 0.5, 3.5)
spot_light:rotate(0.0, math.rad(-45.0), 0.0)

-- 4. Камера
local camera = cranberry.Camera.new({
	field_of_view = math.rad(60.0),
	active = true,
})

-- === ПОТОК 1: Моргающая шахматная текстура ===
cranberry.utils.spawn(function()
	local function redraw(mirror: boolean)
		checkerboard_texture:bulk_set_pixel({
			{ x = 0, y = 0, color = if mirror then WHITE else BLACK },
			{ x = 1, y = 0, color = if mirror then BLACK else WHITE },
			{ x = 0, y = 1, color = if mirror then BLACK else WHITE },
			{ x = 1, y = 1, color = if mirror then WHITE else BLACK },
		})
	end

	local mirror = false
	while true do
		redraw(mirror)
		mirror = not mirror
		cranberry.wait(2.5)
	end
end)

-- === ПОТОК 2: Вращение центрального куба ===
cranberry.utils.spawn(function()
	local last_time = cranberry.utils.time()
	while true do
		local now = cranberry.utils.time()
		local dt = math.min(now - last_time, 0.1)
		last_time = now

		cube:turn(0.5 * dt, 0.8 * dt, 0.0)
		cranberry.utils.wait_frame()
	end
end)

-- === ПОТОК 3: Отложенный спавн и орбита второго куба ===
cranberry.utils.spawn(function()
	cranberry.wait(1.5)

	local orbit_pivot = cranberry.Pivot.new()
	orbit_pivot:set_position(0.0, 1.3, 4.5)

	local hero_cube = cube:fork(hero_mat)
	hero_cube:set_parent(orbit_pivot)
	hero_cube:set_position(1.2, 0.0, 0.0)

	local last_time = cranberry.utils.time()
	local elapsed = 0.0
	while true do
		local now = cranberry.utils.time()
		local dt = math.min(now - last_time, 0.1)
		last_time = now
		elapsed += dt

		orbit_pivot:turn(0.0, 1.5 * dt, 0.0)
		hero_cube:set_position(1.2, math.sin(elapsed * 2.5) * 0.35, 0.0)
		hero_cube:turn(1.2 * dt, 2.4 * dt, 0.6 * dt)

		cranberry.utils.wait_frame()
	end
end)

-- === ПОТОК 4: Пульсация фонового освещения ===
cranberry.utils.spawn(function()
	local pulse_color = cranberry.Color.new(15, 13, 38)
	while true do
		local t = cranberry.utils.time()
		pulse_color.red = math.round((0.06 + (math.sin(t * 2.0) + 1.0) * 0.05) * 255)
		cranberry.set_ambient_color(pulse_color)
		cranberry.utils.wait_frame()
	end
end)

-- Резиновая уточка (.gltf-модель)
-- cranberry.utils.spawn(function()
--   local duck_model = cranberry.Pivot.new_from_gltf("./resources/models/Duck.glb")
--   local duck = duck_model.roots[1]
--   duck:set_position(0.0, 0.0, 8.0)
-- end)

-- Фонарный столб (.gltf-модель)
cranberry.utils.spawn(function()
  local lantern_model = cranberry.Pivot.new_from_gltf("./resources/models/Lantern.glb")
  local lantern = lantern_model.roots[1]
  lantern:set_position(-3.0, -1.2, 3.0)
  lantern:set_scale(0.125, 0.125, 0.125)
end)

-- === ГЛАВНЫЙ ЦИКЛ: Ввод и управление камерой ===
local camera_yaw = 0.0
local camera_pitch = 0.0
local MOUSE_SENSITIVITY = 0.0025
local MAX_PITCH = math.rad(89.0)
local last_time = cranberry.utils.time()

while true do
	local now = cranberry.utils.time()
	local dt = math.min(now - last_time, 0.1)
	last_time = now

	if cranberry.input.is_key_pressed(Key.Escape) then
		cranberry.quit()
		break
	end

	local mouse_delta = cranberry.input.consume_mouse_delta()
	if mouse_delta.x ~= 0 or mouse_delta.y ~= 0 then
		camera_yaw += mouse_delta.x * MOUSE_SENSITIVITY
		camera_pitch = math.clamp(camera_pitch + mouse_delta.y * MOUSE_SENSITIVITY, -MAX_PITCH, MAX_PITCH)
		camera:rotate(-camera_pitch, -camera_yaw, 0.0)
	end

	local move_speed = 5.0 * dt
	local dx, dy, dz = 0.0, 0.0, 0.0

	if cranberry.input.is_key_pressed(Key.W) then dz += move_speed end
	if cranberry.input.is_key_pressed(Key.S) then dz -= move_speed end
	if cranberry.input.is_key_pressed(Key.A) then dx -= move_speed end
	if cranberry.input.is_key_pressed(Key.D) then dx += move_speed end
	if cranberry.input.is_key_pressed(Key.Space) then dy += move_speed end
	if cranberry.input.is_key_pressed(Key.LShift) then dy -= move_speed end

	if dx ~= 0.0 or dy ~= 0.0 or dz ~= 0.0 then
		camera:translate_local(dx, dy, dz)
	end

  cranberry.utils.wait_frame()
end
