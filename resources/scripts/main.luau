-- resources/scripts/main.luau

local BLACK = cranberry.Color.new(0, 0, 0);
local WHITE = cranberry.Color.new(0, 0, 0);

local Key = cranberry.input.KeyboardButton
local deg2rad = cranberry.utils.degrees_to_radians

local function wait_for_gpu()
  while true do
    local status = cranberry.utils.get_gpu_init_status()

    if status.state == "ready" then
      return
    elseif status.state == "failed" then
      error(table.concat(status.errors, "\n"))
    end

    cranberry.wait(0.016)
  end
end

cranberry.utils.Logger.debug("Cranberry Engine: инициализация сцены из Luau...")

-- 1. Загружаем текстуры и создаём материалы
local crate_tex = cranberry.Texture.new_from_file("./resources/textures/crate.png")
local crate_mat = cranberry.Material.new(nil, crate_tex)

local floor_text = cranberry.Texture.new_from_file("./resources/textures/brown-dirt-brick-wall.png")
local floor_mat = cranberry.Material.new(cranberry.Color.new(180, 175, 165), floor_text)

local sphere_mat = cranberry.Material.new(cranberry.Color.new(140, 210, 255), nil)

local hero_mat = cranberry.Material.new(cranberry.Color.new(255, 255, 180), crate_tex)

-- "Моргающая" шахматная текстура
local checkerboard_texure = cranberry.Texture.new(2, 2, cranberry.Color.new(255, 255, 255))
local checkerboard_material = cranberry.Material.new(nil, checkerboard_texure)

-- Функция перерисовки моргающей текстуры
local function redraw_checkerboard_texure(mirror: boolean)
  checkerboard_texure:bulk_set_pixel({
    {
      x = 0,
      y = 0,
      color = if mirror then WHITE else BLACK,
    },
    {
      x = 1,
      y = 0,
      color = if mirror then BLACK else WHITE,
    },
    {
      x = 0,
      y = 1,
      color = if mirror then WHITE else BLACK,
    },
    {
      x = 1,
      y = 1,
      color = if mirror then BLACK else WHITE,
    },
  })
end
redraw_checkerboard_texure(false)

-- Счетчик и функция обновления моргающей текстуры
local checkboard_counter = cranberry.utils.RingCounter.new(600);
local function switch_checkerboard_texture()
  checkboard_counter:increment()
  if checkboard_counter.current == 300 then
    cranberry.utils.Logger.debug("Frame #300, redraw texture")
    redraw_checkerboard_texure(false)
    wait_for_gpu()
  elseif checkboard_counter.current == 600 then
    cranberry.utils.Logger.debug("Frame #600, redraw texture")
    redraw_checkerboard_texure(true)
    wait_for_gpu()
  end
end

-- Создаем куб с "моргающей" текстурой
local checkboard_cube = cranberry.Mesh.new_cube(checkerboard_material)
checkboard_cube:set_position(0.0, 0.0, 10.0)

-- 2. Создаём геометрию сцены
local cube = cranberry.Mesh.new_cube(crate_mat)
cube:set_position(0.0, 0.0, 5.0)

local floor = cranberry.Mesh.new_quad(floor_mat, 10.0, 10.0)
floor:set_position(0.0, -1.2, 5.0)
floor:rotate(deg2rad(90.0), 0.0, 0.0)

local sphere = cranberry.Mesh.new_sphere(0.6, 24, 32, sphere_mat)
sphere:set_position(-1.8, -0.4, 5.5)

local torus = cranberry.Mesh.new_torus(0.55, 0.2, 32, 16, crate_mat)
torus:set_position(1.8, -0.3, 5.5)

-- 3. Настраиваем освещение (направленный, точечный и прожектор)
local dir_light = cranberry.Light.new({
	type = "directional",
	intensity = 0.4,
	color = cranberry.Color.new(255, 240, 210),
})
dir_light:rotate(deg2rad(35.0), deg2rad(45.0), 0.0)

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
	inner_angle = deg2rad(20.0),
	outer_angle = deg2rad(35.0),
	color = cranberry.Color.new(255, 90, 90),
})
spot_light:set_position(2.2, 0.5, 3.5)
spot_light:rotate(0.0, deg2rad(-45.0), 0.0)

-- 4. Создаём и активируем камеру
local camera = cranberry.Camera.new({
	field_of_view = deg2rad(60.0),
	active = true,
})

local camera_yaw = 0.0
local camera_pitch = 0.0
local MOUSE_SENSITIVITY = 0.0025
local MAX_PITCH = deg2rad(89.0)

-- Вспомогательная функция для пульсации фонового света
local function get_pulse_red(time: number): number
	return math.round((0.06 + (math.sin(time * 2.0) + 1.0) * 0.05) * 255)
end

-- 5. Главный цикл сцены в фоновом потоке
local elapsed = 0.0
local hero_cube: Mesh? = nil
local pulse_color = cranberry.Color.new(get_pulse_red(0.0), 13, 38)

-- 6. Точка, вокруг которой будет крутиться куб
local orbit_pivot = cranberry.Pivot.new()
orbit_pivot:set_position(0.0, 1.3, 4.5)

-- 6. Ждем готовности GPU
wait_for_gpu()

local last_time = cranberry.utils.time()

while true do
  switch_checkerboard_texture()

  local now = cranberry.utils.time()
	local dt = math.min(now - last_time, 0.1) -- защита от скачков dt
	last_time = now
	elapsed += dt

	-- Выход по Escape
	if cranberry.input.is_key_pressed(Key.Escape) then
		cranberry.quit()
		break
	end

	-- Вращение центрального куба
	cube:turn(0.5 * dt, 0.8 * dt, 0.0)

	-- Поворот камеры мышью
	local mouse_delta = cranberry.input.consume_mouse_delta()
	if mouse_delta.x ~= 0 or mouse_delta.y ~= 0 then
		camera_yaw += mouse_delta.x * MOUSE_SENSITIVITY
		camera_pitch = math.clamp(camera_pitch + mouse_delta.y * MOUSE_SENSITIVITY, -MAX_PITCH, MAX_PITCH)
		camera:rotate(-camera_pitch, -camera_yaw, 0.0)
	end

	-- Перемещение камеры (WASD + Space / LShift)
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

	-- Через 1.5 секунды клонируем куб через fork() без повторной загрузки геометрии!
	if elapsed >= 1.5 and hero_cube == nil then
		hero_cube = cube:fork(hero_mat)
    -- Так-то проверка не особо нужна, но Luau требует
    if hero_cube ~= nil then
      hero_cube:set_parent(orbit_pivot)
      hero_cube:set_position(1.2, 0.0, 0.0)
    end
	end

  -- Вращаем только пивот — куб автоматически летит по орбите вокруг него
  orbit_pivot:turn(0.0, 1.5 * dt, 0.0)

	if hero_cube ~= nil then
		local y = 1.3 + math.sin(elapsed * 2.5) * 0.35
		local x = math.cos(elapsed * 1.5) * 1.2
		hero_cube:set_position(x, y, 4.5)
		hero_cube:turn(1.2 * dt, 2.4 * dt, 0.6 * dt)
	end

	-- Пульсация фонового освещения
	pulse_color.red = get_pulse_red(elapsed)
	cranberry.set_ambient_color(pulse_color)

	cranberry.wait(0.016)
end
