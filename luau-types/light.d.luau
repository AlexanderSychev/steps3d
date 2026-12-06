--[[ Параметры направленного источника света ]]
export type DirectionalLightParams = {
  --[[ Тип источника света ]]
  type: "directional",
  --[[ Интенсивность ]]
  intensity: number?,
  --[[ Интенсивность ]]
  color: Color?,
}

--[[ Параметры точечного источника света ]]
export type PointLightParams = {
  --[[ Тип источника света ]]
  type: "point",
  --[[ Интенсивность ]]
  intensity: number?,
  --[[ Радиус затухания ]]
  range: number?,
  --[[ Интенсивность ]]
  color: Color?,
}

--[[ Параметры прожектора ]]
export type SpotLightParams = {
  --[[ Тип источника света ]]
  type: "spot",
  --[[ Интенсивность ]]
  intensity: number?,
  --[[ Радиус затухания ]]
  range: number?,
  --[[ **Полный** угол внутреннего "конуса" (в радианах) ]]
  inner_angle: number?,
  --[[ **Полный** угол внешнего "конуса" (в радианах) ]]
  outer_angle: number?,
  --[[ Цвет ]]
  color: Color?,
}

--[[ Параметры источника света ]]
export type LightParams = DirectionalLightParams | PointLightParams | SpotLightParams

--[[ Источник света ]]
declare extern type Light with
  --[[ Тип источника света. Только для чтения. ]]
  type: "directional" | "point" | "spot"
  --[[ Интенсивность ]]
  intensity: number
  --[[ Цвет ]]
  color: Color
  --[[ Радиус затухания. Только для прожектора и точечного источника. ]]
  range: number
  --[[ **Полный** угол внутреннего "конуса" (в радианах). Только для прожектора. ]]
  inner_angle: number
  --[[ **Полный** угол внешнего "конуса" (в радианах). Только для прожектора ]]
  outer_angle: number
  --[[
    Получить позицию в глобальной системе координат
    @return Позицию узла сцены (объект типа `Vector3D`)
  ]]
  function get_position(self): Vector3D
  --[[
    Задать позицию в глобальной системе координат
    @param x Позиция по оси X
    @param y Позиция по оси Y
    @param z Позиция по оси Z
  ]]
  function set_position(self, x: number, y: number, z: number): ()
  --[[
    Переместить объект на заданный вектор в локальной системе координат (т.е. с учетом ориентации)
    @param x Смещение по оси X
    @param y Смещение по оси Y
    @param z Смещение по оси Z
  ]]
  function translate_local(self, x: number, y: number, z: number): ()
  --[[
    Переместить объект на заданный вектор в глобальной системе координат (т.е. без учета ориентации)
    @param x Смещение по оси X
    @param y Смещение по оси Y
    @param z Смещение по оси Z
  ]]
  function translate_global(self, x: number, y: number, z: number): ()
  --[[
    Задать углы поворота объекта (все углы задаются в радианах)
    @param x Поворот по оси X (он же тангаж, он же "pitch")
    @param y Поворот по оси Y (он же рыскание, он же "yaw")
    @param z Поворот по оси Z (он же крен, он же "roll")
  ]]
  function rotate(self, x: number, y: number, z: number): ()
  --[[
    Повернуть объект на заданные углы относительно текущей ориентации
    @param x Поворот по оси X (он же тангаж, он же "pitch")
    @param y Поворот по оси Y (он же рыскание, он же "yaw")
    @param z Поворот по оси Z (он же крен, он же "roll")
  ]]
  function turn(self, x: number, y: number, z: number): ()
end

--[[ Модуль источников света ]]
export type LightModule = {
  --[[
    Добавить новый источник света
    @param params Параметры источника света
  ]]
  new: (params: LightParams) -> Light,
}
