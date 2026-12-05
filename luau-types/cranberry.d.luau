-- types/cranberry.d.luau

declare extern type TextureId with
end

--[[ Трехмерный вектор ]]
export type Vector3D = {
  --[[ Координата по оси X ]]
  x: number,
  --[[ Координата по оси Y ]]
  y: number,
  --[[ Координата по оси Z ]]
  z: number,
}

--[[ Узел сцены ]]
declare extern type SceneNode with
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
end

--[[ Интерфейс API движка ]]
export type Cranberry = {
  --[[
    Приостановить выполнение
    @param seconds Время паузы в секундах (допускаются дробные числа)
  ]]
	wait: (seconds: number) -> (),
  --[[
    Задать фоновое освещение
    @param r Красная компонента (целое число от 0 до 255)
    @param g Зеленая компонента (целое число от 0 до 255)
    @param b Синяя компонента (целое число от 0 до 255)
  ]]
	set_ambient_color: (r: number, g: number, b: number) -> (),
  --[[
    Загрузить текстуру из файла
    @param path Путь до файла текстуры
    @return Идентификатор загруженной текстуры
  ]]
	load_texture: (path: string) -> TextureId,
  --[[
    Создать куб в сцене
    @param [text] Идентификатор текстуры
    @param r Красная компонента цвета куба (целое число от 0 до 255)
    @param g Зеленая компонента цвета куба (целое число от 0 до 255)
    @param b Синяя компонента цвета куба (целое число от 0 до 255)
  ]]
	spawn_cube: (texture: TextureId?, r: number?, g: number?, b: number?) -> SceneNode,
}

--[[ API движка ]]
declare cranberry: Cranberry
