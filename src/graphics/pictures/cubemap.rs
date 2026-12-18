use super::super::revision::Revision;
use super::mipmapping::MipMappedTextureGenerator;
use getset::CopyGetters;
use image::GenericImageView;
use image::{DynamicImage, ImageReader, imageops::FilterType};
use palette::Srgba;
use simple_error::{SimpleResult, bail, simple_error};
use std::fs::read as read_sync;
use std::io::Cursor;
use std::path::Path;
use strum::{EnumCount, VariantArray};
use tokio::{fs::read as read_async, task::spawn_blocking, try_join};

/// Грани кубической текстуры
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord, VariantArray, EnumCount)]
#[repr(usize)]
pub enum CubemapTextureFace {
    /// Передняя (направление +Z)
    Front = 0,
    /// Задняя (направление -Z)
    Back = 1,
    /// Верхняя (направление +Y)
    Up = 2,
    /// Нижняя (направление -Y)
    Down = 3,
    /// Левая (направление -X)
    Left = 4,
    /// Правая (направление +X)
    Right = 5,
}
impl CubemapTextureFace {
    /// Получить индекс грани
    pub const fn index(self) -> usize {
        self as usize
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
}

/// Параметры для создания кубической текстуры из изображений
pub type CubemapTexturePictureParams<P> = CubemapTextureParams<P>;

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
        let (front, back, up, down, left, right) = try_join!(
            read_async(params.front),
            read_async(params.back),
            read_async(params.up),
            read_async(params.down),
            read_async(params.left),
            read_async(params.right),
        )
        .map_err(|err| simple_error!(err.to_string()))?;

        let params = CubemapTextureBytesParams {
            front,
            back,
            up,
            down,
            left,
            right,
        };

        spawn_blocking(move || Self::try_from_bytes(params, maybe_filter))
            .await
            .map_err(|err| simple_error!("Cubemap preparation task failed: {}", err.to_string()))?
    }

    /// Создать кубическую текстуру из набора файлов
    pub fn try_from_files<P: AsRef<Path>>(
        params: CubemapTextureParams<P>,
        maybe_filter: Option<FilterType>,
    ) -> SimpleResult<Self> {
        let (front, back, up, down, left, right) = (
            read_sync(params.front).map_err(|err| simple_error!(err.to_string()))?,
            read_sync(params.back).map_err(|err| simple_error!(err.to_string()))?,
            read_sync(params.up).map_err(|err| simple_error!(err.to_string()))?,
            read_sync(params.down).map_err(|err| simple_error!(err.to_string()))?,
            read_sync(params.left).map_err(|err| simple_error!(err.to_string()))?,
            read_sync(params.right).map_err(|err| simple_error!(err.to_string()))?,
        );

        let params = CubemapTextureBytesParams {
            front,
            back,
            up,
            down,
            left,
            right,
        };

        Self::try_from_bytes(params, maybe_filter)
    }

    /// Создать кубическую текстуру из набора байтов
    pub fn try_from_bytes(
        params: CubemapTextureBytesParams,
        maybe_filter: Option<FilterType>,
    ) -> SimpleResult<Self> {
        let filter = maybe_filter.unwrap_or(FilterType::Lanczos3);

        // Чтение изображений
        let read_picture = |bytes: Vec<u8>| -> SimpleResult<DynamicImage> {
            let reader = ImageReader::new(Cursor::new(bytes))
                .with_guessed_format()
                .map_err(|err| simple_error!(err.to_string()))?;
            reader
                .decode()
                .map_err(|err| simple_error!(err.to_string()))
        };
        let front = read_picture(params.front)?;
        let back = read_picture(params.back)?;
        let up = read_picture(params.up)?;
        let down = read_picture(params.down)?;
        let left = read_picture(params.left)?;
        let right = read_picture(params.right)?;

        // Валидация размеров
        let test_dimensions = |front: &DynamicImage,
                               other: &DynamicImage,
                               name: &'static str|
         -> SimpleResult<()> {
            if front.dimensions() != other.dimensions() {
                bail!(
                    "The dimensions of the image of the {} face must match the dimensions of the front face",
                    name
                );
            }
            Ok(())
        };
        if front.width() != front.height() {
            bail!("A cube texture must be square: its width must equal its height");
        }
        test_dimensions(&front, &back, "back")?;
        test_dimensions(&front, &up, "up")?;
        test_dimensions(&front, &down, "down")?;
        test_dimensions(&front, &left, "left")?;
        test_dimensions(&front, &right, "right")?;

        // Берем размер текстуры с безопасным преобразованием типов и проверяем его на переполнение
        let size = usize::try_from(front.width()).map_err(|err| simple_error!(err.to_string()))?;
        let _ = size
            .checked_mul(size)
            .ok_or_else(|| simple_error!("Pixels count overflow"))?;

        // Генерируем MIP-уровни
        let generate_mip_levels = |picture: DynamicImage| {
            MipMappedTextureGenerator::Image(picture).generate_mip_levels(size, size, filter)
        };
        let pixels = [
            generate_mip_levels(front),
            generate_mip_levels(back),
            generate_mip_levels(up),
            generate_mip_levels(down),
            generate_mip_levels(left),
            generate_mip_levels(right),
        ];

        Ok(Self {
            revision: Revision::new(),
            filter,
            size,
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
