--[[ Сетка полигонов ]]
declare extern type Mesh extends Pivot with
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
