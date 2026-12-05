-- local cranberry = require("cranberry")

print("Cranberry Engine (Luau + Tokio) запущен!")

-- Через 1.5 секунды асинхронно грузим текстуру и спавним летающий куб прямо в живую сцену!
cranberry.wait(1.5)
local tex = cranberry.load_texture("./resources/textures/sides.png")
local hero_cube = cranberry.spawn_cube(tex, 255, 220, 180)
hero_cube:set_position(0.0, 1.3, 4.5)

-- Бесконечный цикл логики объекта в фоновом потоке (60 тиков/сек)
local t = 0.0
while true do
    t += 0.016
    local y = 1.3 + math.sin(t * 2.5) * 0.35
    local x = math.cos(t * 1.5) * 1.2

    hero_cube:set_position(x, y, 4.5)
    hero_cube:turn(0.02, 0.04, 0.01)

    -- Плавно пульсируем фоновым светом
    local pulse = 0.06 + (math.sin(t * 2.0) + 1.0) * 0.05
    cranberry.set_ambient_color(pulse, 0.05, 0.12)

    cranberry.wait(0.016)
end
