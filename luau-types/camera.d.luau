--[[ Параметры функции-конструктора камеры ]]
export type CameraCreateParams = {
  --[[ Угол обзора в радианах ]]
  field_of_view: number?,
  --[[ Ближняя плоскость отсечения ]]
  near: number?,
  --[[ Дальняя плоскость отсечения ]]
  far: number?,
  --[[ Сделать камеру активной ]]
  active: boolean?,
}

--[[ Камера ]]
declare extern type Camera with
  --[[ Угол обзора в радианах ]]
  field_of_view: number
  --[[ Ближняя плоскость отсечения ]]
  near: number
  --[[ Дальняя плоскость отсечения ]]
  far: number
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
  --[[ Сделать камеру текущей ]]
  function activate(self): ()
end

--[[ Модуль для работы с камерами ]]
export type CameraModule = {
  --[[
    Создать камеру
    @param params Параметры камеры
  ]]
  new: (params: CameraCreateParams?) -> Camera,
}
