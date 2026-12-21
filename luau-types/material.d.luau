--[[ Фильтр мипмаппинга ]]
declare extern type MipmapFilter with
end

--[[ Назначение текстуры ]]
declare extern type TexturePurpose with
end

--[[ Изменямый пиксель (для метода `bulk_set_pixel` класса `Texture`) ]]
export type BulkSetPixelItem = {
  --[[ Координата пикселя по ширине ]]
  x: number,
  --[[ Координата пикселя по высоте ]]
  y: number,
  --[[ Новый цвет пикселя ]]
  color: Color,
}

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
  --[[
    Перекрасить пиксель текстуры. Вызовет перерасчет MIP-уровней.
    @param x Координата пикселя по ширине
    @param y Координата пикселя по высоте
    @param color Новый цвет пикселя

    @return Булево значение, равное `true`, если пиксель действительно изменился
  ]]--
  function set_pixel(self, x: number, y: number, color: Color): boolean
  --[[
    Перекрасить несколько пикселей текстуры.
    Метод предпочтителен для массовой перекраски, так как вызовет перерасчет MIP-уровней только один раз.

    @param pixels Массив пикселей для перекраски

    @return Булево значение, равное `true`, если хотя бы один пиксель действительно изменился
  ]]--
  function bulk_set_pixel(self, pixels: {BulkSetPixelItem}): boolean
end

--[[
  Материал поверхности.
  Базовый цвет умножается на diffuse-текстуру; отражение cubemap смешивается
  с освещённым albedo отдельно и управляется reflection_strength.
]]
declare extern type Material with
  --[[ Базовый цвет поверхности (белый по-умолчанию) ]]
  base_color: Color
  --[[ Diffuse-текстура; при отсутствии используется белая текстура ]]
  diffuse_texture: Texture?
  --[[ Кубическая текстура окружения ]]
  cubemap: Cubemap?
  --[[ Включить планарное зеркальное отражение ]]
  mirror: boolean
  --[[ Множитель яркости планарного отражения, от 0 до 1 ]]
  mirror_multiplier: number
  --[[ Сила отражения cubemap от 0 до 1 (0 по-умолчанию) ]]
  reflection_strength: number
  --[[ Оттенок отражения cubemap (белый по-умолчанию; alpha не используется) ]]
  reflection_tint: Color
  --[[ Прозрачность planar-зеркала; общий шейдер поверхности пока её не использует ]]
  opacity: number
  --[[ Цвет блика Блинна—Фонга (белый по-умолчанию) ]]
  specular_color: Color
  --[[ Множитель яркости блика, >= 0 (0.5 по-умолчанию) ]]
  specular_strength: number
  --[[ Резкость блика, в Lua ограничивается диапазоном 2..256 (32 по-умолчанию) ]]
  shininess: number
end

type NewMaterialOptions = {
  --[[ Базовый цвет ]]
  base_color: Color?,
  --[[ Текстура ]]
  diffuse_texture: Texture?,
  --[[ Кубическая текстура ]]
  cubemap: Cubemap?,
  --[[ Флаг зеркального отражения ]]
  mirror: boolean?,
  --[[ Множитель яркости планарного отражения, от 0 до 1 (1.0 по-умолчанию) ]]
  mirror_multiplier: number?,
  --[[ Сила отражения cubemap от 0 до 1 (0 по-умолчанию) ]]
  reflection_strength: number?,
  --[[ Оттенок отражения cubemap (белый по-умолчанию) ]]
  reflection_tint: Color?,
  --[[ Прозрачность planar-зеркала (1.0 по-умолчанию) ]]
  opacity: number?,
  --[[ Цвет блика Блинна—Фонга (белый по-умолчанию) ]]
  specular_color: Color?,
  --[[ Множитель яркости блика, >= 0 (0.5 по-умолчанию) ]]
  specular_strength: number?,
  --[[ Резкость блика, ограничивается диапазоном 2..256 (32 по-умолчанию) ]]
  shininess: number?,
};

--[[ Кубическая текстура ]]
declare extern type Cubemap with
end

--[[ Параметры конструктора новой кубической текстуры ]]
export type NewCubemapParams = {
  --[[ Путь к файлу текстуры передней грани ]]
  front: string,
  --[[ Путь к файлу текстуры задней грани ]]
  back: string,
  --[[ Путь к файлу текстуры верхней грани ]]
  up: string,
  --[[ Путь к файлу текстуры нижней грани ]]
  down: string,
  --[[ Путь к файлу текстуры левой грани ]]
  left: string,
  --[[ Путь к файлу текстуры правой грани ]]
  right: string,
  --[[ Фильтр мипмаппинга ]]
  filter: MipmapFilter?,
}

--[[ Статические методы кубической текстуры ]]
export type CubemapModule = {
  --[[ Загрузить новую кубическую текстуру ]]
  new: (params: NewCubemapParams) -> Cubemap,
};

--[[ Фильтр мипмаппинга ]]
export type MipmapFilterModule = {
  --[[ Ближайший пиксель ]]
  Nearest: MipmapFilter,
  --[[ Линейная интерполяция ]]
  Triangle: MipmapFilter,
  --[[ Кубический фильтр ]]
  CatmullRom: MipmapFilter,
  --[[ Гаус ]]
  Gaussian: MipmapFilter,
  --[[ Lanczos with window 3 ]]
  Lanczos3: MipmapFilter,
}

--[[ Назначение текстуры ]]
export type TexturePurposeModule = {
  --[[ Обычная текстура с цветами ]]
  Color: TexturePurpose,
  --[[ Текстура с картой фонового затенения ]]
  Ambient: TexturePurpose,
  --[[ Текстура с картой смещения ]]
  Displacement: TexturePurpose,
  --[[ Текстура с картой нормалей ]]
  Normal: TexturePurpose,
  --[[ Текстура с картой отражений ]]
  Specular: TexturePurpose,
};

--[[ Модуль для работы с текстурами ]]
export type TextureModule = {
  --[[
    Загрузить текстуру из файла
    @param path Путь до файла текстуры
    @param filter Фильтр для построения MIP-уровней (Lanczos3 по умолчанию)
    @param purpose Предназначение текстуры
  ]]
  new_from_file: (path: string, filter: MipmapFilter?, purpose: TexturePurpose?) -> Texture,
  --[[
    Создать "пустую" текстуру
    @param width Ширина в пикселях
    @param height Высота в пикселях
    @param fill Цвет заливки (черный по-умолчанию)
    @param filter Фильтр для построения MIP-уровней (Lanczos3 по умолчанию)
  ]]
  new: (width: number, height: number, fill: Color?, filter: MipmapFilter?, purpose: TexturePurpose?) -> Texture,
}

--[[ Модуль для работы с материалами ]]
export type MaterialModule = {
  --[[
    Создать новый материал из параметров цвета, текстур, отражения и бликов.
  ]]
  new: (options: NewMaterialOptions?) -> Material
}
