//! Базовое изображение

use super::super::revision::Revision;
use getset::{CopyGetters, Getters};
use image::ImageReader;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn color(red: u8, green: u8, blue: u8) -> Srgba<u8> {
        Srgba::new(red, green, blue, 255)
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
}
