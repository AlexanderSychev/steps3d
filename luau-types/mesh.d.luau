--[[ Сетка полигонов ]]
declare extern type Mesh with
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
    Создать узел сцены, использующий эту же сетку полигонов.
    Позволяет дублировать одинаковые сетки без выделения лишней памяти.
  ]]
  function fork(self, material: Material?): Mesh
end

export type MeshModule = {
  --[[
    Создать квадрат
    @param material Материал квадрата (необязательно)
    @param width Ширина квадрата (необязательно)
    @param height Высота квадрата (необязательно)
  ]]
  new_quad: (material: Material?, width: number?, height: number?) -> Mesh,
  --[[
    Создать куб
    @param material Материал куба
  ]]
  new_cube: (material: Material?) -> Mesh,
  --[[
    Создать сферу
    @param radius Радиус сферы
    @param rings Количество колец (по широте)
    @param sectors Количество секторов (по долготе)
    @param material Материал сферы (необязательно)
  ]]
  new_sphere: (radius: number, rings: number, sector: number, material: Material?) -> Mesh,
  --[[
    Создать тор
    @param major_radius Радиус тора
    @param minor_radius Радиус трубы тора
    @param rings Количество колец (по широте)
    @param sides Количество сторон трубы тора
    @param material Материал тора (необязательно)
  ]]
  new_torus: (
    major_radius: number,
    minor_radius: number,
    rings: number,
    sides: number,
    material: Material?
  ) -> Mesh,
  --[[
    Создать конус
    @param radius Радиус основания конуса
    @param height Высота конуса
    @param sectors Количество секторов (по окружности)
    @param material Материал конуса (необязательно)
  ]]
  new_cone: (radius: number, height: number, sectors: number, material: Material?) -> Mesh,
  --[[
    Создать цилиндр
    @param radius Радиус цилиндра
    @param height Высота цилиндра
    @param sectors Количество секторов (по окружности)
    @param material Материал цилиндра (необязательно)
  ]]
  new_cylinder: (radius: number, height: number, sectors: number, material: Material?) -> Mesh,
}
