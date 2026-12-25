use super::super::revision::Revision;
use super::ktx2_container::{Ktx2ColorSpace, Ktx2Container, is_ktx2};
use super::mipmapping::MipMappedTextureGenerator;
use getset::CopyGetters;
use image::{ImageReader, imageops::FilterType};
use palette::Srgba;
use serde::{Deserialize, Deserializer, de::Error as DeError};
use simple_error::{SimpleError, SimpleResult, bail, simple_error};
use std::fs::read as read_sync;
use std::io::Cursor;
use std::path::Path;
use strum::{EnumCount, VariantArray};
use tokio::{fs::read as read_async, task::spawn_blocking, try_join};

/// Роли граней кубической текстуры (имена, под которыми грани задаются в API).
///
/// Направления в комментариях соответствуют стандартной разметке
/// [`CubemapLayout::new_standard`]; фактическое размещение роли на грани куба
/// задаётся разметкой [`CubemapLayout`].
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord, VariantArray, EnumCount)]
#[repr(usize)]
pub enum CubemapTextureFace {
    /// Передняя (стандартно +Z)
    Front = 0,
    /// Задняя (стандартно -Z)
    Back = 1,
    /// Верхняя (стандартно +Y)
    Up = 2,
    /// Нижняя (стандартно -Y)
    Down = 3,
    /// Левая (стандартно -X)
    Left = 4,
    /// Правая (стандартно +X)
    Right = 5,
}
impl CubemapTextureFace {
    /// Получить индекс грани
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Получить противоположную роль (`front` ↔ `back`, `up` ↔ `down`, `left` ↔ `right`)
    pub const fn opposite(self) -> Self {
        match self {
            Self::Front => Self::Back,
            Self::Back => Self::Front,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Грань куба (направление в пространстве), на которую помещается изображение роли.
///
/// Значения соответствуют граням `GL_TEXTURE_CUBE_MAP_*`.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum CubemapFaceAxis {
    /// +X
    PositiveX,
    /// -X
    NegativeX,
    /// +Y
    PositiveY,
    /// -Y
    NegativeY,
    /// +Z
    PositiveZ,
    /// -Z
    NegativeZ,
}
impl CubemapFaceAxis {
    /// Получить противоположную грань куба
    pub const fn opposite(self) -> Self {
        match self {
            Self::PositiveX => Self::NegativeX,
            Self::NegativeX => Self::PositiveX,
            Self::PositiveY => Self::NegativeY,
            Self::NegativeY => Self::PositiveY,
            Self::PositiveZ => Self::NegativeZ,
            Self::NegativeZ => Self::PositiveZ,
        }
    }

    /// Разобрать обозначение оси: `"+x"`, `"-x"`, `"+y"`, `"-y"`, `"+z"`, `"-z"`.
    ///
    /// Дополнительно принимаются короткие формы `"px"`, `"nx"`, `"py"`, `"ny"`, `"pz"`, `"nz"`
    /// и обозначения без знака (`"x"`, `"y"`, `"z"` — как положительные оси). Регистр не важен.
    pub fn try_from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "+x" | "x" | "px" => Some(Self::PositiveX),
            "-x" | "nx" => Some(Self::NegativeX),
            "+y" | "y" | "py" => Some(Self::PositiveY),
            "-y" | "ny" => Some(Self::NegativeY),
            "+z" | "z" | "pz" => Some(Self::PositiveZ),
            "-z" | "nz" => Some(Self::NegativeZ),
            _ => None,
        }
    }
}

/// Разметка кубической карты: какой файл-роль на какую грань куба помещается.
///
/// Разметка описывает раскладку набора изображений (диаграмму, прилагаемую к
/// скайбоксу): например, для набора, где `front` — это грань +X, `right` — грань +Z,
/// а `up` — грань +Y, разметка будет `[+X, -X, +Y, -Y, -Z, +Z]` для ролей
/// `[front, back, up, down, left, right]`.
///
/// Ориентация пикселей внутри грани берётся из изображения как есть, поэтому
/// разметка должна соответствовать исходной раскладке набора. Допустимы любые
/// разметки, сохраняющие противоположные пары ролей (`front`/`back`, `up`/`down`,
/// `left`/`right`), в том числе зеркальные (отражение по осям).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CubemapLayout {
    /// Направление грани для каждой роли (индекс — [`CubemapTextureFace::index`])
    directions: [CubemapFaceAxis; CubemapTextureFace::COUNT],
}
impl CubemapLayout {
    /// Создать стандартную разметку движка:
    /// `front` = +Z, `back` = -Z, `up` = +Y, `down` = -Y, `left` = -X, `right` = +X.
    pub const fn new_standard() -> Self {
        Self {
            directions: [
                CubemapFaceAxis::PositiveZ,
                CubemapFaceAxis::NegativeZ,
                CubemapFaceAxis::PositiveY,
                CubemapFaceAxis::NegativeY,
                CubemapFaceAxis::NegativeX,
                CubemapFaceAxis::PositiveX,
            ],
        }
    }

    /// Создать разметку из направлений граней в порядке ролей
    /// `[front, back, up, down, left, right]`.
    ///
    /// Проверяет, что все шесть граней куба используются ровно один раз и что
    /// противоположные роли размещены на противоположных гранях.
    pub fn try_new(directions: [CubemapFaceAxis; CubemapTextureFace::COUNT]) -> SimpleResult<Self> {
        // Все шесть граней куба должны быть заняты ровно по одному разу
        for (index, axis) in directions.iter().enumerate() {
            if directions[..index].contains(axis) {
                bail!("Cubemap layout uses cube face {:?} more than once", axis);
            }
        }

        // Противоположные роли должны попадать на противоположные грани куба
        for face in CubemapTextureFace::VARIANTS {
            let opposite = face.opposite();
            if face.index() >= opposite.index() {
                continue;
            }
            let axis = directions[face.index()];
            let opposite_axis = directions[opposite.index()];
            if axis.opposite() != opposite_axis {
                bail!(
                    "Cubemap layout must place {:?} and {:?} on opposite cube faces (got {:?} and {:?})",
                    face,
                    opposite,
                    axis,
                    opposite_axis
                );
            }
        }

        Ok(Self { directions })
    }

    /// Получить направление грани куба для роли
    pub fn get_direction(&self, face: CubemapTextureFace) -> CubemapFaceAxis {
        self.directions[face.index()]
    }
}
impl Default for CubemapLayout {
    fn default() -> Self {
        Self::new_standard()
    }
}
impl<'de> Deserialize<'de> for CubemapLayout {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct LayoutConfig {
            front: String,
            back: String,
            up: String,
            down: String,
            left: String,
            right: String,
        }

        let config = LayoutConfig::deserialize(deserializer)?;
        let parse = |role: &str, value: &str| -> Result<CubemapFaceAxis, D::Error> {
            CubemapFaceAxis::try_from_str(value).ok_or_else(|| {
                D::Error::custom(format!(
                    "invalid cube face axis for \"{role}\": \"{value}\" (expected \"+x\", \"-x\", \"+y\", \"-y\", \"+z\" or \"-z\")"
                ))
            })
        };
        let directions = [
            parse("front", &config.front)?,
            parse("back", &config.back)?,
            parse("up", &config.up)?,
            parse("down", &config.down)?,
            parse("left", &config.left)?,
            parse("right", &config.right)?,
        ];
        CubemapLayout::try_new(directions).map_err(DeError::custom)
    }
}

/// Параметры для создания кубической текстуры
pub struct CubemapTextureParams<P> {
    /// Передняя грань
    pub front: P,
    /// Задняя грань
    pub back: P,
    /// Верхняя грань
    pub up: P,
    /// Нижняя грань
    pub down: P,
    /// Левая грань
    pub left: P,
    /// Правая грань
    pub right: P,
    /// Разметка граней: на какую грань куба помещается каждая роль
    pub layout: CubemapLayout,
}

/// Параметры для создания кубической текстуры из байтов
pub type CubemapTextureBytesParams = CubemapTextureParams<Vec<u8>>;

/// Текстура кубической карты (6 граней), каждая грань — MIP-текстура.
#[derive(Debug, Clone, CopyGetters)]
pub struct CubemapTexture {
    /// Версия текстуры ("поднимается" при каждом изменении)
    #[getset(get_copy = "pub with_prefix")]
    revision: Revision,
    /// Размер стороны текстуры в пикселях. В кубических текстура ширина и высота должны быть равными.
    #[getset(get_copy = "pub with_prefix")]
    size: usize,
    /// Фильтр, используемый при создании MIP-уровней
    #[getset(get_copy = "pub with_prefix")]
    filter: FilterType,
    /// Разметка граней: на какую грань куба помещается каждая роль
    #[getset(get_copy = "pub with_prefix")]
    layout: CubemapLayout,
    /// Пиксели всех граней по MIP-уровням
    #[getset(skip)]
    pixels: [Vec<Vec<Srgba<u8>>>; CubemapTextureFace::COUNT],
}
impl CubemapTexture {
    /// Создать кубическую текстуру из набора файлов асинхронно
    pub async fn try_from_files_async<P: AsRef<Path>>(
        params: CubemapTextureParams<P>,
        maybe_filter: Option<FilterType>,
    ) -> SimpleResult<Self> {
        let layout = params.layout;
        let (front, back, up, down, left, right) = try_join!(
            read_async(params.front),
            read_async(params.back),
            read_async(params.up),
            read_async(params.down),
            read_async(params.left),
            read_async(params.right),
        )
        .map_err(SimpleError::from)?;

        let params = CubemapTextureBytesParams {
            front,
            back,
            up,
            down,
            left,
            right,
            layout,
        };

        spawn_blocking(move || Self::try_from_bytes(params, maybe_filter))
            .await
            .map_err(SimpleError::from)?
    }

    /// Создать кубическую текстуру из набора файлов
    pub fn try_from_files<P: AsRef<Path>>(
        params: CubemapTextureParams<P>,
        maybe_filter: Option<FilterType>,
    ) -> SimpleResult<Self> {
        let layout = params.layout;
        let (front, back, up, down, left, right) = (
            read_sync(params.front).map_err(SimpleError::from)?,
            read_sync(params.back).map_err(SimpleError::from)?,
            read_sync(params.up).map_err(SimpleError::from)?,
            read_sync(params.down).map_err(SimpleError::from)?,
            read_sync(params.left).map_err(SimpleError::from)?,
            read_sync(params.right).map_err(SimpleError::from)?,
        );

        let params = CubemapTextureBytesParams {
            front,
            back,
            up,
            down,
            left,
            right,
            layout,
        };

        Self::try_from_bytes(params, maybe_filter)
    }

    /// Создать кубическую текстуру из набора байтов
    pub fn try_from_bytes(
        params: CubemapTextureBytesParams,
        maybe_filter: Option<FilterType>,
    ) -> SimpleResult<Self> {
        let filter = maybe_filter.unwrap_or(FilterType::Lanczos3);
        let layout = params.layout;

        // Чтение изображений
        let read_picture = |bytes: Vec<u8>| -> SimpleResult<(usize, usize, Vec<Vec<Srgba<u8>>>)> {
            if is_ktx2(&bytes) {
                let container = Ktx2Container::try_from(bytes.as_slice())?;
                if container.get_color_space() != Ktx2ColorSpace::Srgb {
                    bail!(
                        "Cubemap KTX2 texture must use sRGB color space, got {:?}",
                        container.get_color_space()
                    );
                }

                Ok((
                    container.get_width(),
                    container.get_height(),
                    Vec::from(container.into_pixels()),
                ))
            } else {
                let reader = ImageReader::new(Cursor::new(bytes))
                    .with_guessed_format()
                    .map_err(SimpleError::from)?;
                let picture = reader.decode().map_err(SimpleError::from)?;

                // Берем высоту и ширину с безопасным преобразованием типов
                let width = usize::try_from(picture.width()).map_err(SimpleError::from)?;
                let height = usize::try_from(picture.height()).map_err(SimpleError::from)?;

                // Безопасный подсчет общего числа пикселей для проверки на переполнение
                let _ = width
                    .checked_mul(height)
                    .ok_or_else(|| simple_error!("Pixels count overflow"))?;

                // Генерируем MIP-уровни
                let pixels = MipMappedTextureGenerator::Image(picture)
                    .generate_mip_levels(width, height, filter);

                Ok((width, height, pixels))
            }
        };
        let front = read_picture(params.front)?;
        let back = read_picture(params.back)?;
        let up = read_picture(params.up)?;
        let down = read_picture(params.down)?;
        let left = read_picture(params.left)?;
        let right = read_picture(params.right)?;

        // Валидация размеров
        let test_dimensions = |front: &(usize, usize, Vec<Vec<Srgba<u8>>>),
                               other: &(usize, usize, Vec<Vec<Srgba<u8>>>),
                               name: &'static str|
         -> SimpleResult<()> {
            if front.0 != other.0 || front.1 != other.1 {
                bail!(
                    "The dimensions of the image of the {} face must match the dimensions of the front face",
                    name
                );
            }
            Ok(())
        };
        if front.0 != front.1 {
            bail!("A cube texture must be square: its width must equal its height");
        }
        test_dimensions(&front, &back, "back")?;
        test_dimensions(&front, &up, "up")?;
        test_dimensions(&front, &down, "down")?;
        test_dimensions(&front, &left, "left")?;
        test_dimensions(&front, &right, "right")?;

        // Берем размер текстуры с безопасным преобразованием типов и проверяем его на переполнение
        let _ = front
            .0
            .checked_mul(front.0)
            .ok_or_else(|| simple_error!("Pixels count overflow"))?;

        let pixels = [front.2, back.2, up.2, down.2, left.2, right.2];

        Ok(Self {
            revision: Revision::new(),
            filter,
            layout,
            size: front.0,
            pixels,
        })
    }

    /// Получить число пикселей текстуры
    pub fn get_pixels_count(&self) -> usize {
        // Все грани имеют одинаковый размер,
        // достаточно получить длину первого MIP-уровня
        // первой (фронтальной) грани
        self.pixels[0][0].len()
    }

    /// Получить число MIP-уровней текстуры
    pub fn get_mip_levels_count(&self) -> usize {
        // Все грани имеют одинаковый размер,
        // достаточно получить длину MIP-уровней
        // первой (фронтальной) грани
        self.pixels[0].len()
    }

    /// Получить пиксели для грани и MIP-уровня
    pub fn get_pixels(&self, face: CubemapTextureFace, level: usize) -> SimpleResult<&[Srgba<u8>]> {
        let pixels = self.pixels[face.index()]
            .get(level)
            .ok_or(simple_error!("Unknown MIP-level: {}", level))?;
        Ok(pixels.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_axis(value: &str) -> CubemapFaceAxis {
        CubemapFaceAxis::try_from_str(value).expect("axis must be valid")
    }

    fn parse_layout(
        front: &str,
        back: &str,
        up: &str,
        down: &str,
        left: &str,
        right: &str,
    ) -> CubemapLayout {
        CubemapLayout::try_new([
            parse_axis(front),
            parse_axis(back),
            parse_axis(up),
            parse_axis(down),
            parse_axis(left),
            parse_axis(right),
        ])
        .expect("layout must be valid")
    }

    #[test]
    fn default_layout_matches_engine_convention() {
        let layout = CubemapLayout::default();

        assert_eq!(
            layout.get_direction(CubemapTextureFace::Front),
            CubemapFaceAxis::PositiveZ
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Back),
            CubemapFaceAxis::NegativeZ
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Up),
            CubemapFaceAxis::PositiveY
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Down),
            CubemapFaceAxis::NegativeY
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Left),
            CubemapFaceAxis::NegativeX
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Right),
            CubemapFaceAxis::PositiveX
        );
    }

    #[test]
    fn twilight_layout_matches_provided_diagram() {
        // Раскладка набора twilight: front = PX, back = NX, up = PY, down = NY, left = NZ, right = PZ
        let layout = parse_layout("+x", "-x", "+y", "-y", "-z", "+z");

        assert_eq!(
            layout.get_direction(CubemapTextureFace::Front),
            CubemapFaceAxis::PositiveX
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Back),
            CubemapFaceAxis::NegativeX
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Up),
            CubemapFaceAxis::PositiveY
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Down),
            CubemapFaceAxis::NegativeY
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Left),
            CubemapFaceAxis::NegativeZ
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Right),
            CubemapFaceAxis::PositiveZ
        );
    }

    #[test]
    fn mirrored_layout_is_allowed() {
        // Отражение по X относительно стандартной разметки (left и right меняются местами)
        let layout = parse_layout("+z", "-z", "+y", "-y", "+x", "-x");

        assert_eq!(
            layout.get_direction(CubemapTextureFace::Left),
            CubemapFaceAxis::PositiveX
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Right),
            CubemapFaceAxis::NegativeX
        );
    }

    #[test]
    fn layout_rejects_duplicate_cube_faces() {
        let result = CubemapLayout::try_new([
            CubemapFaceAxis::PositiveX,
            CubemapFaceAxis::NegativeX,
            CubemapFaceAxis::PositiveY,
            CubemapFaceAxis::NegativeY,
            CubemapFaceAxis::PositiveX,
            CubemapFaceAxis::NegativeZ,
        ]);

        assert!(result.is_err());
    }

    #[test]
    fn layout_rejects_non_opposite_role_pairs() {
        let result = CubemapLayout::try_new([
            CubemapFaceAxis::PositiveX,
            CubemapFaceAxis::PositiveY,
            CubemapFaceAxis::PositiveZ,
            CubemapFaceAxis::NegativeY,
            CubemapFaceAxis::NegativeX,
            CubemapFaceAxis::NegativeZ,
        ]);

        assert!(result.is_err());
    }

    #[test]
    fn axis_parsing_accepts_signed_prefix_and_bare_forms() {
        assert_eq!(parse_axis("+x"), CubemapFaceAxis::PositiveX);
        assert_eq!(parse_axis("-x"), CubemapFaceAxis::NegativeX);
        assert_eq!(parse_axis("PY"), CubemapFaceAxis::PositiveY);
        assert_eq!(parse_axis("ny"), CubemapFaceAxis::NegativeY);
        assert_eq!(parse_axis("+z"), CubemapFaceAxis::PositiveZ);
        assert_eq!(parse_axis("NZ"), CubemapFaceAxis::NegativeZ);
        assert_eq!(parse_axis("x"), CubemapFaceAxis::PositiveX);
        assert_eq!(CubemapFaceAxis::try_from_str("q"), None);
    }

    #[test]
    fn layout_deserializes_from_named_axes() {
        let json = r#"{
            "front": "+x",
            "back": "-x",
            "up": "+y",
            "down": "-y",
            "left": "-z",
            "right": "+z"
        }"#;
        let layout: CubemapLayout = serde_json::from_str(json).unwrap();

        assert_eq!(
            layout.get_direction(CubemapTextureFace::Front),
            CubemapFaceAxis::PositiveX
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Right),
            CubemapFaceAxis::PositiveZ
        );
    }

    #[test]
    fn layout_deserialization_rejects_invalid_axis() {
        let json = r#"{
            "front": "+x",
            "back": "-x",
            "up": "+y",
            "down": "-y",
            "left": "-z",
            "right": "q"
        }"#;

        assert!(serde_json::from_str::<CubemapLayout>(json).is_err());
    }
}
