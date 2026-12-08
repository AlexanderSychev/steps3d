declare extern type MeshEditor with
  --[[
    Получить общее количество вершин в сетке.
    Значение можно использовать для итерации по вершинам.
  ]]
  function get_vertices_count(self): number
  --[[
    Получить список __треугольных__ полигонов сетки: список "троек" индексов вершин, каждая из которых образует полигон.
    Значение можно использовать для итерации по полигонам. __Движок поддерживает только треугольные полигоны!__
  ]]
  function get_triangles(self): {{number}}
  --[[
    Изменить позицию вершины в системе координат полигональной сетке.
    @param index Индекс вершины
    @param x Новая позиция по оси X в системе координат сетки
    @param y Новая позиция по оси Y в системе координат сетки
    @param z Новая позиция по оси Z в системе координат сетки
    @return Возвращает булево значение, равное `true`, если позиция действительно изменилась.
  ]]
  function set_position(self, index: number, x: number, y: number, z: number): boolean
  --[[
    "Подвинуть" вершину на заданный вектор.
    @param index Индекс вершины
    @param dx Смещение по оси X в системе координат сетки
    @param dy Смещение по оси Y в системе координат сетки
    @param dz Смещение по оси Z в системе координат сетки
    @return Возвращает булево значение, равное `true`, если позиция действительно изменилась.
  ]]
  function move_position(self, index: number, dx: number, dy: number, dz: number): boolean
  --[[
    Изменить текстурные координаты вершины.
    @param index Индекс вершины
    @param u Новая текстурная координата по оси U
    @param v Новая текстурная координата по оси V
    @return Возвращает булево значение, равное `true`, если текстурные координаты действительно изменились.
  ]]
  function set_texture_coords(self, index: number, u: number, v: number): boolean
  --[[
    "Подвинуть" текстурные координаты вершины на заданный вектор.
    @param index Индекс вершины
    @param du Смещение по оси U
    @param dv Смещение по оси V
    @return Возвращает булево значение, равное `true`, если текстурные координаты действительно изменились.
  ]]
  function move_texture_coords(self, index: number, du: number, dv: number): boolean
end

--[[ Сетка полигонов ]]
declare extern type Mesh extends Pivot with
  --[[
    Создать узел сцены, использующий эту же сетку полигонов.
    Позволяет дублировать одинаковые сетки без выделения лишней памяти.
  ]]
  function fork(self, material: Material?): Mesh
  --[[
    Изменить сетку с использованием редактора.
    @param editor Функция-редактор, получающая объект `MeshEditor` для точечного изменения сетки
  ]]
  function update(self, editor: (MeshEditor) -> ()): ()
end

--[[ "Подсказка" для рендерера, как будет использоваться сетка ]]
declare extern type MeshUsageHint with
end

export type MeshModule = {
  --[[
    Создать квадрат
    @param material Материал квадрата (необязательно)
    @param width Ширина квадрата (необязательно)
    @param height Высота квадрата (необязательно)
    @param usage_hint Подсказка для рендерера, как будет использоваться сетка (необязательно)
  ]]
  new_quad: (material: Material?, width: number?, height: number?, usage_hint: MeshUsageHint?) -> Mesh,
  --[[
    Создать куб
    @param material Материал куба
    @param width Ширина квадрата (необязательно)
    @param height Высота квадрата (необязательно)
    @param depth Глубина квадрата (необязательно)
    @param usage_hint Подсказка для рендерера, как будет использоваться сетка (необязательно)
  ]]
  new_cube: (
    material: Material?,
    width: number?,
    height: number?,
    depth: number?,
    usage_hint: MeshUsageHint?
  ) -> Mesh,
  --[[
    Создать сферу
    @param radius Радиус сферы
    @param rings Количество колец (по широте)
    @param sectors Количество секторов (по долготе)
    @param material Материал сферы (необязательно)
    @param usage_hint Подсказка для рендерера, как будет использоваться сетка (необязательно)
  ]]
  new_sphere: (radius: number, rings: number, sector: number, material: Material?, usage_hint: MeshUsageHint?) -> Mesh,
  --[[
    Создать тор
    @param major_radius Радиус тора
    @param minor_radius Радиус трубы тора
    @param rings Количество колец (по широте)
    @param sides Количество сторон трубы тора
    @param material Материал тора (необязательно)
    @param usage_hint Подсказка для рендерера, как будет использоваться сетка (необязательно)
  ]]
  new_torus: (
    major_radius: number,
    minor_radius: number,
    rings: number,
    sides: number,
    material: Material?,
    usage_hint: MeshUsageHint?
  ) -> Mesh,
  --[[
    Создать конус
    @param radius Радиус основания конуса
    @param height Высота конуса
    @param sectors Количество секторов (по окружности)
    @param material Материал конуса (необязательно)
    @param usage_hint Подсказка для рендерера, как будет использоваться сетка (необязательно)
  ]]
  new_cone: (radius: number, height: number, sectors: number, material: Material?, usage_hint: MeshUsageHint?) -> Mesh,
  --[[
    Создать цилиндр
    @param radius Радиус цилиндра
    @param height Высота цилиндра
    @param sectors Количество секторов (по окружности)
    @param material Материал цилиндра (необязательно)
    @param usage_hint Подсказка для рендерера, как будет использоваться сетка (необязательно)
  ]]
  new_cylinder: (radius: number, height: number, sectors: number, material: Material?, usage_hint: MeshUsageHint?) -> Mesh,
  --[[
    "Подсказка" для рендерера, как будет использоваться сетка.
    Значения **непрозрачны** для Lua, не пытайтесь заменить их литералами.
  ]]
  MeshUsageHint: {
    --[[ Сетка создается один раз и больше не меняется ]]
    Static: MeshUsageHint,
    --[[ Геометрическая сетка может меняться часто ]]
    Dynamic: MeshUsageHint,
  },
}
