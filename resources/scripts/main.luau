-- resources/scripts/main.luau

local Key = cranberry.input.KeyboardButton
local Logger = cranberry.utils.Logger

Logger.debug("Cranberry Engine: инициализация сцены из Luau...")

cranberry.physics.set_gravity(0.0, -9.8, 0.0)

local cubemap = cranberry.Cubemap.new({
  back = "./resources/textures/twilight/back.ktx2",
  down = "./resources/textures/twilight/down.ktx2",
  front = "./resources/textures/twilight/front.ktx2",
  left = "./resources/textures/twilight/left.ktx2",
  right = "./resources/textures/twilight/right.ktx2",
  up = "./resources/textures/twilight/up.ktx2",
  -- Раскладка набора twilight: front = PX, back = NX, up = PY, down = NY, left = NZ, right = PZ
  layout = {
    front = "+x",
    back = "-x",
    up = "+y",
    down = "-y",
    left = "-z",
    right = "+z",
  },
});

-- Установить кубическую текстуру в качестве "неба"
cranberry.Cubemap.set_skybox(cubemap, {
  tint = cranberry.Color.new(194, 194, 255),
  intensity = 0.5,
})

-- 1. Ресурсы и материалы

---------------
-- Материалы --
---------------

-- Ящик
local timer = cranberry.utils.ExecutionTimer.new("load crate material")
local crate_material = cranberry.Material.new_from_file("./resources/textures/crate/material.json")
timer:finish()

-- Кирпичи
Logger.info("load bricks material")
timer = cranberry.utils.ExecutionTimer.new("load bricks material")
local brick_material = cranberry.Material.new_from_file("./resources/textures/brick-reclaimed-running/material.json")
timer:finish()

-- Газон
Logger.info("load grass material")
timer = cranberry.utils.ExecutionTimer.new("load grass material")
local grass_material = cranberry.Material.new_from_file("./resources/textures/grass-patchy-ground/material.json")
timer:finish()

-- Кубическое псевдоотражение
local cubemap_material = cranberry.Material.new({
  -- base_color = cranberry.Color.new(140, 210, 255),
  cubemap = cubemap,
  reflection_strength = 0.95,
  reflection_tint = cranberry.Color.new(230, 220, 128),
})

-- Зеркало
local mirror_material = cranberry.Material.new({
  mirror = true,
  mirror_multiplier = 0.95
});

---------------
-- Геометрия --
---------------

-- Земля
local ground_size = 30.0
local ground = cranberry.Mesh.new_quad(grass_material, ground_size, ground_size)
ground:set_position(0.0, -1.5, 5.0)
ground:rotate(math.rad(90.0), 0.0, 0.0)
ground:update(function (editor)
  editor:set_texture_coords(1, 0.0, ground_size)
  editor:set_texture_coords(2, ground_size, ground_size)
  editor:set_texture_coords(3, ground_size, 0.0)
end)

-- Ящики
local crates = {};
crates[1] = cranberry.Mesh.new_cube(crate_material);
crates[1]:set_position(-5, -1, 5)
for i = 2, 5 do
  crates[i] = crates[1]:fork();
  crates[i]:set_position(2 * i - 5, -1, 5)
end

-- Сфера
local sphere = cranberry.Mesh.new_sphere(0.6, 24, 32, cubemap_material)
sphere:set_position(0, -0.75, 3.0)

-- Стена
local wall_size = 15
local wall = cranberry.Mesh.new_cube(brick_material, wall_size, wall_size, wall_size / 5)
wall:set_position(0, 0.5 * wall_size - 1.5, 10)

-- Фонарный столб (.gltf-модель)
cranberry.utils.spawn(function()
  local lantern_model = cranberry.Pivot.new_from_gltf("./resources/models/Lantern.glb")
  local lantern = lantern_model.roots[1]
  lantern:set_position(-3.0, -1.625, 3.0)
  lantern:set_scale(0.125, 0.125, 0.125)
end)

-- Зеркало
local mirror = cranberry.Mesh.new_quad(mirror_material, 3.0, 3.0)
mirror:set_position(7.0, 0.0, 3.0)
mirror:rotate(0.0, math.rad(90.0), 0.0)

---------------
-- Освещение --
---------------

-- Солнце (бесконечно удаленный источник)
local dir_light = cranberry.Light.new({
	type = "directional",
	intensity = 0.4,
	color = cranberry.Color.new(255, 240, 210),
})
dir_light:rotate(math.rad(-35.0), math.rad(-45.0), 0.0)

-- Прожектор (синий)
local spot_light = cranberry.Light.new({
	type = "spot",
	intensity = 4.0,
	range = 8.0,
	inner_angle = math.rad(30.0),
	outer_angle = math.rad(60.0),
	color = cranberry.Color.new(80, 180, 255),
})
spot_light:set_position(-1.0, 1.0, 5.0)
spot_light:rotate(math.rad(-90.0), 0.0, 0.0)

-- Точечный источник (оранжевый)
local point_light = cranberry.Light.new({
	type = "point",
	intensity = 4.0,
	range = 8.0,
	color = cranberry.Color.new(227, 137, 59),
})
point_light:set_position(3.0, 1.0, 5.0)

------------
-- Камера --
------------

local camera = cranberry.Camera.new({
	field_of_view = math.rad(60.0),
	active = true,
})

----------------------------------
-- Пульсация фонового освещения --
----------------------------------

cranberry.utils.spawn(function()
	local pulse_color = cranberry.Color.new(15, 13, 38)
	while true do
		local t = cranberry.utils.time()
		pulse_color.red = math.round((0.06 + (math.sin(t * 2.0) + 1.0) * 0.05) * 255)
		cranberry.set_ambient_color(pulse_color)
		cranberry.utils.wait_frame()
	end
end)

--------------------------------
--  Ввод и управление камерой --
--------------------------------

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

  cranberry.physics.update_state()

  cranberry.utils.wait_frame()
end
