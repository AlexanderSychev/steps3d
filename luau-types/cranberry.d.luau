--[[ Любой объект сцены ]]
export type SceneNode = Pivot | Mesh | Camera | Light

--[[ Интерфейс API движка ]]
export type Cranberry = {
  --[[
    Приостановить выполнение и уступить управление планировщику
    @param seconds Конечное время паузы в секундах, не более 60 (допускаются дробные числа). Отрицательные значения считаются нулём.
  ]]
	wait: (seconds: number) -> (),
  --[[
    Задать фоновое освещение
    @param color Цвет
  ]]
	set_ambient_color: (color: Color) -> (),
  --[[ Дополнительные утилиты ]]
  utils: UtilsModule,
  --[[
    Запустить независимую фоновую корутину (задачу)
    @param callback Функция с циклом поведения объекта
  ]]
  spawn: (callback: () -> ()) -> (),
  --[[ Остановить приложение ]]
  quit: () -> (),
  --[[ Утилиты для устроств ввода ]]
  input: InputModule,
  --[[ Опорная точка ]]
  Pivot: PivotModule,
  --[[ Полигональная сетка ]]
  Mesh: MeshModule,
  --[[ Статические методы для объектов типа `Camera` ]]
  Camera: CameraModule,
  --[[ Статические методы для объектов типа `Light` ]]
  Light: LightModule,
  --[[ Статические методы для объектов типа `Color` ]]
  Color: ColorModule,
  --[[ Статические методы для объектов типа `Texture` ]]
  Texture: TextureModule,
  --[[ Статические методы для объектов типа `Material` ]]
  Material: MaterialModule
}

--[[ API движка ]]
declare cranberry: Cranberry
