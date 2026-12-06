-- local cranberry = require("cranberry")

print("Cranberry Engine (Luau + Tokio) запущен!")

-- Через 1.5 секунды асинхронно грузим текстуру и спавним летающий куб прямо в живую сцену!
cranberry.wait(1.5)
local tex = cranberry.Texture.new_from_file("./resources/textures/sides.png")
local mat = cranberry.Material.new(cranberry.Color.new(255, 255, 180), tex)
local hero_cube = cranberry.Mesh.new_cube(mat)
hero_cube:set_position(0.0, 1.3, 4.5)

--[[ Посчитать красную компоненту цвета от времени ]]
local function get_pulse_red(t: number): number
  return math.round((0.06 + (math.sin(t * 2.0) + 1.0) * 0.05) * 255)
end

-- Бесконечный цикл логики объекта в фоновом потоке (60 тиков/сек)
local t = 0.0
local pulse_color = cranberry.Color.new(get_pulse_red(t), 13, 38);
while true do
  t += 0.016
  local y = 1.3 + math.sin(t * 2.5) * 0.35
  local x = math.cos(t * 1.5) * 1.2

  hero_cube:set_position(x, y, 4.5)
  hero_cube:turn(0.02, 0.04, 0.01)

  -- Плавно пульсируем фоновым светом
  pulse_color.red = get_pulse_red(t)
  cranberry.set_ambient_color(pulse_color)

  cranberry.wait(0.016)
end
