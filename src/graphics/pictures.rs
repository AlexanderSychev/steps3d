//! Работа с изображениями

use super::revision::Revision;
use getset::{CopyGetters, Getters};
use image::{DynamicImage, ImageReader, Rgba, RgbaImage, imageops::FilterType};
use palette::Srgba;
use simple_error::{SimpleResult, simple_error};
use std::path::Path;

/// Изображение в памяти
#[derive(Debug, Clone, CopyGetters, Getters)]
pub struct Picture {
    /// Версия текстуры ("поднимается" при каждом изменении)
    #[getset(get_copy = "pub with_prefix")]
    revision: Revision,
    /// Ширина в пикселях
    #[getset(get_copy = "pub with_prefix")]
    width: usize,
    /// Высота в пикселях
    #[getset(get_copy = "pub with_prefix")]
    height: usize,
    /// Пиксели
    #[getset(skip)]
    pixels: Vec<Srgba<u8>>,
}
impl Picture {
    /// Попробовать создать изображение заданного размера.
    /// Можно задать цвет заливки (черный по-умолчанию).
    pub fn try_new(
        width: usize,
        height: usize,
        maybe_fill: Option<Srgba<u8>>,
    ) -> SimpleResult<Picture> {
        if width == 0 {
            return Err(simple_error!("Zero width is not allowed"));
        }
        if height == 0 {
            return Err(simple_error!("Zero height is not allowed"));
        }

        // Безопасный подсчет общего числа пикселей
        let count = width
            .checked_mul(height)
            .ok_or_else(|| simple_error!("Pixels count overflow"))?;
        let pixels = vec![maybe_fill.unwrap_or(Srgba::new(0, 0, 0, 255)); count];
        Ok(Picture {
            revision: Revision::new(),
            width,
            height,
            pixels,
        })
    }

    /// Создать текстуру из "сырого" набора пикселей
    pub fn try_from_raw(width: usize, height: usize, pixels: Vec<Srgba<u8>>) -> SimpleResult<Self> {
        if width == 0 || height == 0 {
            return Err(simple_error!("Texture dimensions must be positive"));
        }
        let expected = width
            .checked_mul(height)
            .ok_or_else(|| simple_error!("Pixels count overflow"))?;
        if pixels.len() != expected {
            return Err(simple_error!("Pixels buffer size mismatch"));
        }
        Ok(Self {
            revision: Revision::new(),
            width,
            height,
            pixels,
        })
    }

    /// Попробовать создать изображение из файла
    pub fn try_from_file<P: AsRef<Path>>(path: P) -> SimpleResult<Picture> {
        let reader = ImageReader::open(path).map_err(|err| simple_error!(err.to_string()))?;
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

        let rgba = picture.to_rgba8();
        let pixels = rgba
            .pixels()
            .map(|p| Srgba::new(p[0], p[1], p[2], p[3]))
            .collect();

        Ok(Picture {
            revision: Revision::new(),
            width,
            height,
            pixels,
        })
    }

    /// Получить число пикселей изображения
    pub fn get_pixels_count(&self) -> usize {
        self.pixels.len()
    }

    /// Получить пиксели для чтения
    pub fn get_pixels(&self) -> &[Srgba<u8>] {
        self.pixels.as_slice()
    }

    /// Установить новый цвет пикселя по координатам.
    /// Возвращает булево значение, равное `true`, если пиксель действительно изменился.
    pub fn set_pixel(&mut self, x: usize, y: usize, color: Srgba<u8>) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }

        let index = y * self.width + x;
        if self.pixels[index] != color {
            self.pixels[index] = color;
            self.revision.bump();
            true
        } else {
            false
        }
    }
}

/// Генератор MIP-уровней
#[derive(Debug, Clone)]
enum MipMappedTextureGenerator {
    /// Исходное изображение во внутреннем формате пакета "image"
    Image(DynamicImage),
    /// Исходное изображение в виде массива пикселей
    Pixels(Vec<Srgba<u8>>),
}
impl MipMappedTextureGenerator {
    /// Сгенерировать MIP-уровни из исходного изображения
    fn generate_mip_levels(
        &self,
        width: usize,
        height: usize,
        filter: FilterType,
    ) -> Vec<Vec<Srgba<u8>>> {
        let mut current_picture = match self {
            MipMappedTextureGenerator::Image(image) => image.clone(),
            MipMappedTextureGenerator::Pixels(pixels) => {
                DynamicImage::from(RgbaImage::from_fn(width as u32, height as u32, |x, y| {
                    let index = y * (width as u32) + x;
                    let color = pixels[index as usize];
                    Rgba::<u8>::from([color.red, color.green, color.blue, color.alpha])
                }))
            }
        };
        let mut pixels: Vec<Vec<Srgba<u8>>> = match self {
            MipMappedTextureGenerator::Image(image) => {
                let rgba = image.clone().to_rgba8();
                let origin = rgba
                    .pixels()
                    .map(|p| Srgba::new(p[0], p[1], p[2], p[3]))
                    .collect();
                vec![origin]
            }
            MipMappedTextureGenerator::Pixels(pixels) => vec![pixels.clone()],
        };

        // Если исходное изображение уже единичного размера, то MIP-уровни не нужны
        if current_picture.width() == 1 && current_picture.height() == 1 {
            return pixels;
        }

        loop {
            let next_width = (current_picture.width() / 2).max(1);
            let next_height = (current_picture.height() / 2).max(1);

            let next_level = current_picture.resize_exact(next_width, next_height, filter);
            let next_rgba = next_level.to_rgba8();
            let next_pixels = next_rgba
                .pixels()
                .map(|p| Srgba::new(p[0], p[1], p[2], p[3]))
                .collect();
            pixels.push(next_pixels);
            current_picture = next_level;

            // Если оба размера стали единичным, то этот MIP-уровень последний
            if next_width == 1 && next_height == 1 {
                break;
            }
        }

        pixels
    }
}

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
    ) -> SimpleResult<MipMappedTexture> {
        let filter = maybe_filter.unwrap_or(FilterType::Lanczos3);
        let reader = ImageReader::open(path).map_err(|err| simple_error!(err.to_string()))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn color(red: u8, green: u8, blue: u8) -> Srgba<u8> {
        Srgba::new(red, green, blue, 255)
    }

    fn new_mip_texture(width: usize, height: usize, fill: Srgba<u8>) -> MipMappedTexture {
        let picture = Picture::try_new(width, height, Some(fill)).unwrap();
        MipMappedTexture::try_from_picture(picture, Some(FilterType::Lanczos3)).unwrap()
    }

    #[test]
    fn picture_set_pixel_reports_changes_and_updates_revision() {
        let original = color(0, 0, 0);
        let replacement = color(255, 0, 0);
        let mut picture = Picture::try_new(2, 2, Some(original)).unwrap();

        assert!(picture.set_pixel(1, 0, replacement));
        assert_eq!(picture.get_pixels()[1], replacement);
        assert_eq!(u64::from(picture.get_revision()), 1);
    }

    #[test]
    fn picture_set_pixel_noop_and_out_of_bounds_do_not_update_revision() {
        let original = color(0, 0, 0);
        let mut picture = Picture::try_new(2, 2, Some(original)).unwrap();

        assert!(!picture.set_pixel(0, 0, original));
        assert!(!picture.set_pixel(2, 0, color(255, 0, 0)));
        assert!(!picture.set_pixel(0, 2, color(255, 0, 0)));
        assert_eq!(u64::from(picture.get_revision()), 0);
        assert!(picture.get_pixels().iter().all(|pixel| *pixel == original));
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
