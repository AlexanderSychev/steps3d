-- Простые табличные типы

--[[ Двухмерный вектор ]]
export type Vector2D = {
  --[[ Координата по оси X ]]
  x: number,
  --[[ Координата по оси Y ]]
  y: number,
}

--[[ Трехмерный вектор ]]
export type Vector3D = {
  --[[ Координата по оси X ]]
  x: number,
  --[[ Координата по оси Y ]]
  y: number,
  --[[ Координата по оси Z ]]
  z: number,
}

-- Устройства ввода

--[[ Кнопки мыши ]]
export type MouseButton = {
  Left: number,
  Middle: number,
  Right: number,
  X1: number,
  X2: number,
}

--[[ Клавиши клавиатуры ]]
export type KeyboardButton = {
  -- Буквы
  A: number,
  B: number,
  C: number,
  D: number,
  E: number,
  F: number,
  G: number,
  H: number,
  I: number,
  J: number,
  K: number,
  L: number,
  M: number,
  N: number,
  O: number,
  P: number,
  Q: number,
  R: number,
  S: number,
  T: number,
  U: number,
  V: number,
  W: number,
  X: number,
  Y: number,
  Z: number,
  -- Цифры верхнего ряда
  Num0: number,
  Num1: number,
  Num2: number,
  Num3: number,
  Num4: number,
  Num5: number,
  Num6: number,
  Num7: number,
  Num8: number,
  Num9: number,
  -- Управляющие клавиши и модификаторы
  Escape: number,
  Space: number,
  Return: number,
  Tab: number,
  Backspace: number,
  LShift: number,
  RShift: number,
  LCtrl: number,
  RCtrl: number,
  LAlt: number,
  RAlt: number,
  Up: number,
  Down: number,
  Left: number,
  Right: number,
  F1: number,
  F2: number,
  F3: number,
  F4: number,
  F5: number,
  F6: number,
  F7: number,
  F8: number,
  F9: number,
  F10: number,
  F11: number,
  F12: number,
}

--[[ Модуль устройств ввода ]]
export type InputModule = {
  --[[ SDL-коды кнопок мыши ]]
  MouseButton: MouseButton,
  --[[ SDL-коды клавиш клавиатуры ]]
  KeyboardButton: KeyboardButton,
  --[[ Получить изменения координат мыши ]]
  consume_mouse_delta: () -> Vector2D,
  --[[
    Проверить, нажата ли клавиша
    @param code Код клавишы (из `cranberry.input.MouseButton`)
  ]]
  is_key_pressed: (code: number) -> boolean,
  --[[
    Проверить, нажата ли кнопка мыши
    @param code Код кнопки (из `cranberry.input.MouseButton`)
  ]]
  is_mouse_button_pressed: (code: number) -> boolean,
}

--[[ Цвет ]]
declare extern type Color with
  --[[ Красная компонента (целое число от 0 до 255) ]]
  red: number
  --[[ Зеленая компонента (целое число от 0 до 255) ]]
  green: number
  --[[ Синяя компонента (целое число от 0 до 255) ]]
  blue: number
  --[[ Альфа-компонента (целое число от 0 до 255) ]]
  alpha: number
end

--[[ Текстура (с MIP-уровнями) ]]
declare extern type Texture with
  --[[ Ширина текстуры в пикселях. Только для чтения. ]]
  width: number
  --[[ Высота текстуры в пикселях. Только для чтения. ]]
  height: number
  --[[ Количество пикселей. Только для чтения. ]]
  pixels_count: number
  --[[ Количество MIP-уровней. Только для чтения. ]]
  mip_levels_count: number
  --[[ Перекрасить пиксель текстуры. Вызовет перерасчет MIP-уровней. ]]--
  function set_pixel(self, x: number, y: number, color: Color): ()
end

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

--[[ Материал ]]
declare extern type Material with
  --[[ Базовый цвет ]]
  base_color: Color
  --[[ Текстура ]]
  diffuse_texture: Texture?
end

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

--[[ Интерфейс API движка ]]
export type Cranberry = {
  --[[
    Приостановить выполнение
    @param seconds Время паузы в секундах (допускаются дробные числа)
  ]]
	wait: (seconds: number) -> (),
  --[[
    Задать фоновое освещение
    @param color Цвет
  ]]
	set_ambient_color: (color: Color) -> (),
  --[[ Дополнительные утилиты ]]
  utils: {
    --[[
      Перевести градусы в радианы
      @param degrees Значение угла в градусах
    ]]
    degrees_to_radians: (degrees: number) -> number,
    --[[
      Перевести радианы в градусы
      @param radians Значение угла в радианах
    ]]
    radians_to_degrees: (radians: number) -> number,
  },
  --[[ Остановить приложение ]]
  quit: () -> (),
  --[[ Утилиты для устроств ввода ]]
  input: InputModule,
  --[[ Полигональная сетка ]]
  Mesh: MeshModule,
  --[[ Статические методы для объектов типа `Camera` ]]
  Camera: {
    --[[
      Создать камеру
      @param params Параметры камеры
    ]]
    new: (params: CameraCreateParams?) -> Camera,
  },
  --[[ Статические методы для объектов типа `Light` ]]
  Light: {
    new: (params: LightParams) -> Light,
  },
  --[[ Статические методы для объектов типа `Color` ]]
  Color: {
    --[[
      Статический метод-конструктор
      @param red Красная компонента (целое число от 0 до 255)
      @param green Зеленая компонента (целое число от 0 до 255)
      @param blue Синяя компонента (целое число от 0 до 255)
      @param alpha Альфа-компонента (целое число от 0 до 255). Необязательно, по умолчанию 255.
    ]]
    new: (red: number, green: number, blue: number, alpha: number?) -> Color
  },
  --[[ Статические методы для объектов типа `Texture` ]]
  Texture: {
    --[[
      Загрузить текстуру из файла
      @param path Путь до файла текстуры
    ]]
    new_from_file: (path: string) -> Texture
  },
  --[[ Статические методы для объектов типа `Material` ]]
  Material: {
    --[[
      Создать новый материал
      @param color Цвет
      @param texture Текстура
    ]]
    new: (color: Color?, texture: Texture?) -> Material
  }
}

--[[ API движка ]]
declare cranberry: Cranberry
