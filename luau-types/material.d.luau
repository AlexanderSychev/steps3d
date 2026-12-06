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

--[[ Материал ]]
declare extern type Material with
  --[[ Базовый цвет ]]
  base_color: Color
  --[[ Текстура ]]
  diffuse_texture: Texture?
end

--[[ Модуль для работы с текстурами ]]
export type TextureModule = {
  --[[
    Загрузить текстуру из файла
    @param path Путь до файла текстуры
  ]]
  new_from_file: (path: string) -> Texture
}

--[[ Модуль для работы с материалами ]]
export type MaterialModule = {
  --[[
    Создать новый материал
    @param color Цвет
    @param texture Текстура
  ]]
  new: (color: Color?, texture: Texture?) -> Material
}
