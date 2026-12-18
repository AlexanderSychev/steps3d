//! Текстуры

use super::super::revision::Revision;
use super::mipmapping::MipMappedTextureGenerator;
use super::picture::Picture;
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

/// Текстура с предварительно рассчитанными MIP-уровнями
#[derive(Debug, Clone)]
pub struct MipMappedTexture {
    /// Версия текстуры ("поднимается" при каждом изменении)
    revision: Revision,
    /// Ширина в пикселях
    width: usize,
    /// Высота в пикселях
    height: usize,
    /// Фильтр, используемый при создании MIP-уровней
    filter: FilterType,
    /// Пиксели по MIP-уровням (от оригинального размера к минимальному)
    pixels: Vec<Vec<Srgba<u8>>>,
}
impl TryFrom<Picture> for MipMappedTexture {
    type Error = simple_error::SimpleError;

    fn try_from(picture: Picture) -> SimpleResult<Self> {
        Self::try_from_picture(picture, None)
    }
}
impl MipMappedTexture {
    /// Сделать копию базового (0-го) MIP-уровня и параметров для фоновой обработки
    pub fn clone_base_for_update(&self) -> (usize, usize, FilterType, Revision, Vec<Srgba<u8>>) {
        (
            self.width,
            self.height,
            self.filter,
            self.revision,
            self.pixels[0].clone(),
        )
    }

    /// Посчитать новые MIP-уровни вне блокировки сцены (вызывать в spawn_blocking)
    pub fn compute_updated_mips(
        width: usize,
        height: usize,
        filter: FilterType,
        mut base_pixels: Vec<Srgba<u8>>,
        updates: &[(usize, usize, Srgba<u8>)],
    ) -> Option<Vec<Vec<Srgba<u8>>>> {
        if updates.is_empty() {
            return None;
        }

        let mut changed = false;
        for &(x, y, color) in updates {
            if x < width && y < height {
                let idx = y * width + x;
                if base_pixels[idx] != color {
                    base_pixels[idx] = color;
                    changed = true;
                }
            }
        }

        if !changed {
            return None;
        }

        let mips = MipMappedTextureGenerator::Pixels(base_pixels)
            .generate_mip_levels(width, height, filter);
        Some(mips)
    }

    /// Применить заранее посчитанные MIP-уровни.
    /// Возвращает `Err`, если текстуру успели изменить параллельно (несовпадение ревизий).
    pub fn apply_computed_mips(
        &mut self,
        expected_revision: Revision,
        new_mips: Vec<Vec<Srgba<u8>>>,
    ) -> SimpleResult<()> {
        if self.revision != expected_revision {
            return Err(simple_error!(
                "Texture was modified concurrently while computing mips"
            ));
        }

        self.pixels = new_mips;
        self.revision.bump();
        Ok(())
    }

    /// Создать текстуру из изображения
    pub fn try_from_picture(
        picture: Picture,
        maybe_filter: Option<FilterType>,
    ) -> SimpleResult<Self> {
        let filter = maybe_filter.unwrap_or(FilterType::Lanczos3);
        let pixels = MipMappedTextureGenerator::Pixels(picture.get_pixels().to_vec())
            .generate_mip_levels(picture.get_width(), picture.get_height(), filter);
        Ok(MipMappedTexture {
            revision: Revision::new(),
            width: picture.get_width(),
            height: picture.get_height(),
            filter,
            pixels,
        })
    }

    /// Создать текстуру из файла с автоматическим созданием MIP-уровней
    pub fn try_from_file<P: AsRef<Path>>(
        path: P,
        maybe_filter: Option<FilterType>,
    ) -> SimpleResult<Self> {
        let bytes = read_sync(path).map_err(|err| simple_error!(err.to_string()))?;
        Self::try_from_bytes(&bytes, maybe_filter)
    }

    /// Создать текстуру из набора байт с автоматическим созданием MIP-уровней
    pub fn try_from_bytes(bytes: &[u8], maybe_filter: Option<FilterType>) -> SimpleResult<Self> {
        let filter = maybe_filter.unwrap_or(FilterType::Lanczos3);
        let reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|err| simple_error!(err.to_string()))?;
        let picture = reader
            .decode()
            .map_err(|err| simple_error!(err.to_string()))?;

        // Берем высоту и ширину с безопасным преобразованием типов
        let width =
            usize::try_from(picture.width()).map_err(|err| simple_error!(err.to_string()))?;
        let height =
            usize::try_from(picture.height()).map_err(|err| simple_error!(err.to_string()))?;

        // Безопасный подсчет общего числа пикселей для проверки на переполнение
        let _ = width
            .checked_mul(height)
            .ok_or_else(|| simple_error!("Pixels count overflow"))?;

        // Генерируем MIP-уровни
        let pixels =
            MipMappedTextureGenerator::Image(picture).generate_mip_levels(width, height, filter);

        Ok(MipMappedTexture {
            revision: Revision::new(),
            width,
            height,
            filter,
            pixels,
        })
    }

    /// Получить ширину текстуры
    pub fn get_width(&self) -> usize {
        self.width
    }

    /// Получить высоту текстуры
    pub fn get_height(&self) -> usize {
        self.height
    }

    /// Получить число пикселей текстуры
    pub fn get_pixels_count(&self) -> usize {
        // Первый MIP-уровень это оригинальное изображение, его "длина" и будет числом пикселей
        self.pixels[0].len()
    }

    /// Получить число MIP-уровней текстуры
    pub fn get_mip_levels_count(&self) -> usize {
        self.pixels.len()
    }

    /// Установить новый цвет пикселя по координатам.
    /// Автоматически пересчитывает MIP-уровни, так что операция на самом деле довольно тяжелая.
    /// Возвращает булево значение, равное `true`, если пиксель действительно изменился.
    pub fn set_pixel(&mut self, x: usize, y: usize, color: Srgba<u8>) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }

        let index = y * self.width + x;
        if color != self.pixels[0][index] {
            let mut pixels = self.pixels[0].clone();
            pixels[index] = color;
            self.pixels = MipMappedTextureGenerator::Pixels(pixels).generate_mip_levels(
                self.width,
                self.height,
                self.filter,
            );
            self.revision.bump();
            true
        } else {
            false
        }
    }

    /// Установить новые цвета для нескольких пикселей.
    /// Данный метод предпочтителен для "массовых" перекрасок, так как пересчитывает MIP-уровни один раз.
    /// Возвращает булево значение, равное `true`, если хотя бы один пиксель действительно изменился.
    pub fn bulk_set_pixel(&mut self, updates: &[(usize, usize, Srgba<u8>)]) -> bool {
        if updates.len() == 0 {
            return false;
        }

        let mut pixels = self.pixels[0].clone();
        for &(x, y, color) in updates {
            if x < self.width && y < self.height {
                pixels[y * self.width + x] = color;
            }
        }
        if pixels == self.pixels[0] {
            return false;
        }

        self.pixels = MipMappedTextureGenerator::Pixels(pixels).generate_mip_levels(
            self.width,
            self.height,
            self.filter,
        );
        self.revision.bump();
        true
    }

    /// Получить пиксели для MIP-уровня
    pub fn get_pixels(&self, level: usize) -> SimpleResult<&[Srgba<u8>]> {
        let pixels = self
            .pixels
            .get(level)
            .ok_or(simple_error!("Unknown MIP-level: {}", level))?;
        Ok(pixels.as_slice())
    }

    /// Получить текущую версию текстуры
    pub fn get_revision(&self) -> Revision {
        self.revision
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use image::imageops::FilterType;
    use palette::Srgba;

    fn color(red: u8, green: u8, blue: u8) -> Srgba<u8> {
        Srgba::new(red, green, blue, 255)
    }

    fn new_mip_texture(width: usize, height: usize, fill: Srgba<u8>) -> MipMappedTexture {
        let picture = Picture::try_new(width, height, Some(fill)).unwrap();
        MipMappedTexture::try_from_picture(picture, Some(FilterType::Lanczos3)).unwrap()
    }

    #[test]
    fn mipmapped_set_pixel_rebuilds_mips_and_updates_revision() {
        let original = color(0, 0, 0);
        let replacement = color(255, 0, 0);
        let mut texture = new_mip_texture(4, 4, original);
        let mut expected_picture = Picture::try_new(4, 4, Some(original)).unwrap();
        assert!(expected_picture.set_pixel(1, 2, replacement));
        let expected_texture =
            MipMappedTexture::try_from_picture(expected_picture, Some(FilterType::Lanczos3))
                .unwrap();

        assert!(texture.set_pixel(1, 2, replacement));
        assert_eq!(u64::from(texture.get_revision()), 1);
        assert_eq!(
            texture.get_mip_levels_count(),
            expected_texture.get_mip_levels_count()
        );
        for level in 0..texture.get_mip_levels_count() {
            assert_eq!(
                texture.get_pixels(level).unwrap(),
                expected_texture.get_pixels(level).unwrap(),
                "unexpected pixels at MIP level {level}"
            );
        }
    }

    #[test]
    fn mipmapped_set_pixel_noop_and_out_of_bounds_do_not_update_revision() {
        let original = color(0, 0, 0);
        let mut texture = new_mip_texture(2, 2, original);

        assert!(!texture.set_pixel(0, 0, original));
        assert!(!texture.set_pixel(2, 0, color(255, 0, 0)));
        assert!(!texture.set_pixel(0, 2, color(255, 0, 0)));
        assert_eq!(u64::from(texture.get_revision()), 0);
        assert!(
            texture
                .get_pixels(0)
                .unwrap()
                .iter()
                .all(|pixel| *pixel == original)
        );
    }

    #[test]
    fn mipmapped_bulk_set_pixel_applies_updates_in_order_and_bumps_once() {
        let original = color(0, 0, 0);
        let first_update = color(255, 0, 0);
        let final_update = color(0, 255, 0);
        let other_update = color(0, 0, 255);
        let mut texture = new_mip_texture(2, 2, original);

        assert!(texture.bulk_set_pixel(&[
            (0, 0, first_update),
            (0, 0, final_update),
            (1, 1, other_update),
        ]));
        assert_eq!(texture.get_pixels(0).unwrap()[0], final_update);
        assert_eq!(texture.get_pixels(0).unwrap()[3], other_update);
        assert_eq!(u64::from(texture.get_revision()), 1);
    }

    #[test]
    fn mipmapped_bulk_set_pixel_returns_false_if_updates_net_to_no_change() {
        let original = color(0, 0, 0);
        let mut texture = new_mip_texture(2, 2, original);

        assert!(!texture.bulk_set_pixel(&[
            (0, 0, color(255, 0, 0)),
            (0, 0, original),
            (2, 0, color(0, 255, 0)),
        ]));
        assert_eq!(u64::from(texture.get_revision()), 0);
        assert!(
            texture
                .get_pixels(0)
                .unwrap()
                .iter()
                .all(|pixel| *pixel == original)
        );
    }

    #[test]
    fn mipmapped_bulk_set_pixel_empty_or_out_of_bounds_updates_are_noops() {
        let original = color(0, 0, 0);
        let mut texture = new_mip_texture(2, 2, original);

        assert!(!texture.bulk_set_pixel(&[]));
        assert!(!texture.bulk_set_pixel(&[(2, 0, color(255, 0, 0)), (0, 2, color(0, 255, 0)),]));
        assert_eq!(u64::from(texture.get_revision()), 0);
    }
}
