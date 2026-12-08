--[[
  Опорная точка ("pivot"). Не содержит никаких GPU-данных,
  но позволяет привязывать к себе другие узлы сцены,
  Становясь для них центром локальной системы координат.
  Другие объекты являются, в некотором роде, подклассами опорной точки,
  реализуя ее интерфейс.
]]
declare extern type Pivot with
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
  --[[
    Задать масштаб объекта по осям локальной системы координат
    @param x Масштаб по оси X
    @param y Масштаб по оси Y
    @param z Масштаб по оси Z
  ]]
  function set_scale(self, x: number, y: number, z: number): ()
  --[[
    Увеличить масштаб по осям локальной системы координат сложением
    @param x Слагаемое по оси X
    @param y Слагаемое по оси Y
    @param z Слагаемое по оси Z
  ]]
  function increase(self, x: number, y: number, z: number): ()
  --[[
    Увеличить масштаб по осям локальной системы координат умножением
    @param x Множитель по оси X
    @param y Множитель по оси Y
    @param z Множитель по оси Z
  ]]
  function grow(self, x: number, y: number, z: number): ()
  --[[
    Назначить или сбросить родительский узел (передайте nil для отвязки)
    @param parent Родительский объект сцены или nil
  ]]
  function set_parent(self, parent: Pivot?): ()
  --[[
    Получить родительский узел (в виде Pivot) или nil, если узел корневой
  ]]
  function get_parent(self): Pivot?
  --[[
    Удалить узел из сцены вместе со всеми его дочерними потомками
  ]]
  function destroy(self): ()
end

--[[ Модуль опорных точек ]]
export type PivotModule = {
  --[[ Создать опорную точку ]]
  new: () -> Pivot,
  --[[
    Создать узел сцены из .gltf-файла
    @param file Путь до файла
    @param filter Фильтр для MIP-уровней текстуры (Lanczos3 по умолчанию)
  ]]
  new_from_gltf: (file: string, filter: MipmapFilter?) -> { roots: {Pivot} },
}
