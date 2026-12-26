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
  --[[ Назначение текстуры ]]
  purpose: TexturePurpose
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
  Базовый цвет умножается на diffuse-текстуру. Поддерживаются карты AO,
  смещения вершин, нормалей, metallic-roughness, свечения и блика;
  отражение cubemap смешивается с освещённым albedo отдельно.
]]
declare extern type Material with
  --[[ Базовый цвет поверхности (белый по-умолчанию) ]]
  base_color: Color
  --[[ Diffuse-текстура; при отсутствии используется белая текстура ]]
  diffuse_texture: Texture?
  --[[ Карта фонового затенения (AO); линейные данные ]]
  ambient_map: Texture?
  --[[ Сила AO в диапазоне 0..1 (1 по умолчанию) ]]
  ambient_strength: number
  --[[ Карта смещения вершин по локальной нормали; линейные данные ]]
  displacement_map: Texture?
  --[[ Амплитуда смещения в единицах модели (0.05 по умолчанию; неотрицательная) ]]
  displacement_scale: number
  --[[ Карта нормалей в касательном пространстве; линейные данные ]]
  normal_map: Texture?
  --[[ Множитель рельефа normal map (1 по умолчанию) ]]
  normal_scale: number
  --[[ Карта силы блика; красный канал или alpha glTF ]]
  specular_map: Texture?
  --[[ Карта цвета блика KHR_materials_specular (RGB sRGB) ]]
  specular_color_map: Texture?
  --[[ Применять RGB-множитель specular_color_factor ]]
  has_specular_color_map: boolean
  --[[ Факторы металличности (0) и шероховатости (1), диапазон 0..1 ]]
  metallic_factor: number
  roughness_factor: number
  --[[ Карта metallic-roughness glTF: metalness в B, roughness в G ]]
  metallic_roughness_map: Texture?
  --[[ Цвет собственного свечения в линейном пространстве ]]
  emissive_color: Vector3D
  --[[ Карта собственного свечения (sRGB) ]]
  emissive_map: Texture?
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
  --[[ Карта фонового затенения ]]
  ambient_map: Texture?,
  --[[ Сила AO в диапазоне 0..1 ]]
  ambient_strength: number?,
  --[[ Карта смещения вершин по локальной нормали (линейные данные) ]]
  displacement_map: Texture?,
  --[[ Амплитуда смещения в единицах модели (0.05 по умолчанию; неотрицательная) ]]
  displacement_scale: number?,
  --[[ Карта нормалей в касательном пространстве (линейные данные) ]]
  normal_map: Texture?,
  --[[ Множитель рельефа normal map ]]
  normal_scale: number?,
  --[[ Карта силы блика; красный канал или alpha glTF ]]
  specular_map: Texture?,
  --[[ Карта цвета блика KHR_materials_specular (RGB sRGB) ]]
  specular_color_map: Texture?,
  --[[ Применять RGB-множитель specular_color_factor ]]
  has_specular_color_map: boolean?,
  --[[ Факторы металличности и шероховатости в диапазоне 0..1 ]]
  metallic_factor: number?,
  roughness_factor: number?,
  --[[ Карта metallic-roughness glTF: metalness в B, roughness в G ]]
  metallic_roughness_map: Texture?,
  --[[ Цвет собственного свечения (Vector3D, линейное пространство) ]]
  emissive_color: Vector3D?,
  --[[ Карта собственного свечения (sRGB) ]]
  emissive_map: Texture?,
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

--[[ Обозначение грани куба для разметки кубической карты: "+x", "-x", "+y", "-y", "+z", "-z" (также принимаются "PX", "NX", "PY", "NY", "PZ", "NZ") ]]
export type CubemapFaceAxis = string

--[[ Разметка граней кубической карты: какой файл-роль на какую грань куба помещается ]]
export type NewCubemapLayout = {
  --[[ Грань куба для файла передней грани ]]
  front: CubemapFaceAxis,
  --[[ Грань куба для файла задней грани ]]
  back: CubemapFaceAxis,
  --[[ Грань куба для файла верхней грани ]]
  up: CubemapFaceAxis,
  --[[ Грань куба для файла нижней грани ]]
  down: CubemapFaceAxis,
  --[[ Грань куба для файла левой грани ]]
  left: CubemapFaceAxis,
  --[[ Грань куба для файла правой грани ]]
  right: CubemapFaceAxis,
}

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
  --[[ Разметка граней кубической карты (по умолчанию — стандартная: front = +Z, back = -Z, up = +Y, down = -Y, left = -X, right = +X) ]]
  layout: NewCubemapLayout?,
}

--[[ Дополнительные настройки для скайбокса ]]
export type SetSkyboxOptions = {
  --[[ Цвет оттенка скайбокса (белый по умолчанию) ]]
  tint: Color?,
  --[[ Интенсивность (`1.0` по умолчанию) ]]
  intensity: number?,
}

--[[ Статические методы кубической текстуры ]]
export type CubemapModule = {
  --[[ Загрузить новую кубическую текстуру ]]
  new: (params: NewCubemapParams) -> Cubemap,
  --[[ Установить кубическую текстуру в качестве скайбокса (nil — отключить скайбокс) ]]
  set_skybox: (cubemap: Cubemap?, options: SetSkyboxOptions?) -> (),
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
  --[[ Линейная metallic-roughness карта glTF (metalness в B, roughness в G) ]]
  MetallicRoughness: TexturePurpose,
};

--[[ Дополнительные опции для конструктора `cranberry.Texture.new_from_file` ]]
export type TextureNewFromFileOptions = {
  --[[ Фильтр для построения MIP-уровней (Lanczos3 по умолчанию) ]]
  filter: MipmapFilter?,
  --[[ Предназначение текстуры ]]
  purpose: TexturePurpose?,
};

--[[ Дополнительные опции для конструктора `cranberry.Texture.new` ]]
export type TextureNewOptions = {
  --[[ Цвет заливки (черный по-умолчанию) ]]
  fill: Color?,
  --[[ Фильтр для построения MIP-уровней (`cranberry.MipmapFilter.Lanczos3` по умолчанию) ]]
  filter: MipmapFilter?,
  --[[ Предназначение текстуры (`cranberry.TexturePurpose.Color` по умолчанию) ]]
  purpose: TexturePurpose?,
};

--[[ Модуль для работы с текстурами ]]
export type TextureModule = {
  --[[
    Загрузить текстуру из файла
    @param path Путь до файла текстуры
    @param options Дополнительные настройки
  ]]
  new_from_file: (path: string, options: TextureNewFromFileOptions?) -> Texture,
  --[[
    Создать "пустую" текстуру
    @param width Ширина в пикселях
    @param height Высота в пикселях
    @param options Дополнительные настройки
  ]]
  new: (width: number, height: number, options: TextureNewOptions?) -> Texture,
}

--[[ Модуль для работы с материалами ]]
export type MaterialModule = {
  --[[
    Создать новый материал из параметров цвета, карт текстур, отражения и бликов.
  ]]
  new: (options: NewMaterialOptions?) -> Material,
  --[[ Создать новый материал по JSON-схеме из файла ]]
  new_from_file: (filepath: string, filter: MipmapFilter?) -> Material,
}
