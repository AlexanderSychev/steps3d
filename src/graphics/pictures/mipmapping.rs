//! Работа с MIP-уровнями

use image::{DynamicImage, Rgba, RgbaImage, imageops::FilterType};
use palette::Srgba;
use rayon::prelude::*;
use std::sync::OnceLock;

/// Минимальное количество пикселей для параллельной генерации MIP-уровней
const PARALLEL_MIPMAP_MIN_PIXELS: usize = 256 * 256;

/// Минимальный размер блока пикселей для параллельной обработки
const PARALLEL_RESIZE_CHUNK_PIXELS: usize = 4096;

/// Максимальное количество потоков для параллельной генерации MIP-уровней
const MAX_MIPMAP_RAYON_THREADS: usize = 8;

/// Пул потоков для параллельной генерации MIP-уровней
static MIPMAP_RAYON_POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();

/// Получить пул потоков для параллельной генерации MIP-уровней.
fn mipmap_rayon_pool() -> Option<&'static rayon::ThreadPool> {
    MIPMAP_RAYON_POOL
        .get_or_init(|| {
            // Оставляем ядро рендереру и ядро вызывающему spawn_blocking потоку.
            let worker_count = std::thread::available_parallelism()
                .map(|count| count.get().saturating_sub(2).min(MAX_MIPMAP_RAYON_THREADS))
                .unwrap_or(0);
            if worker_count == 0 {
                return None;
            }

            rayon::ThreadPoolBuilder::new()
                .num_threads(worker_count)
                .thread_name(|index| format!("mipmap-rayon-{index}"))
                .build()
                .ok()
        })
        .as_ref()
}

/// Генератор MIP-уровней
#[derive(Debug, Clone)]
pub enum MipMappedTextureGenerator {
    /// Исходное изображение во внутреннем формате пакета "image"
    Image(DynamicImage),
    /// Исходное изображение в виде массива пикселей
    Pixels(Vec<Srgba<u8>>),
}
impl MipMappedTextureGenerator {
    /// Сгенерировать MIP-уровни из исходного изображения.
    pub fn generate_mip_levels(
        &self,
        width: usize,
        height: usize,
        filter: FilterType,
    ) -> Vec<Vec<Srgba<u8>>> {
        if filter == FilterType::Lanczos3 {
            let parallelizable = match self {
                Self::Pixels(pixels) => pixels.len() >= PARALLEL_MIPMAP_MIN_PIXELS,
                Self::Image(image) => {
                    let is_eight_bit = matches!(
                        image,
                        DynamicImage::ImageLuma8(_)
                            | DynamicImage::ImageLumaA8(_)
                            | DynamicImage::ImageRgb8(_)
                            | DynamicImage::ImageRgba8(_)
                    );
                    is_eight_bit
                        && (image.width() as usize).saturating_mul(image.height() as usize)
                            >= PARALLEL_MIPMAP_MIN_PIXELS
                }
            };

            if parallelizable && let Some(pool) = mipmap_rayon_pool() {
                let base_pixels = match self {
                    Self::Pixels(pixels) => pixels.clone(),
                    Self::Image(image) => image
                        .to_rgba8()
                        .pixels()
                        .map(|pixel| Srgba::new(pixel[0], pixel[1], pixel[2], pixel[3]))
                        .collect(),
                };
                return pool.install(|| generate_lanczos3_mip_levels(&base_pixels, width, height));
            }
        }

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

/// Веса
#[derive(Debug)]
struct LanczosAxisWeights {
    first_source_indices: Vec<usize>,
    offsets: Vec<usize>,
    weights: Vec<f32>,
}

/// Вычислить веса разделяемых Lanczos3 по одной оси
fn lanczos3_axis_weights(source_size: u32, target_size: u32) -> LanczosAxisWeights {
    let ratio = source_size as f32 / target_size as f32;
    let sample_ratio = if ratio < 1.0 { 1.0 } else { ratio };
    let source_support = 3.0 * sample_ratio;

    let mut first_source_indices = Vec::with_capacity(target_size as usize);
    let mut offsets = Vec::with_capacity(target_size as usize + 1);
    let mut weights = Vec::new();
    offsets.push(0);

    for output_coordinate in 0..target_size {
        let input_coordinate = (output_coordinate as f32 + 0.5) * ratio;
        let left = ((input_coordinate - source_support).floor() as i64)
            .clamp(0, i64::from(source_size) - 1) as u32;
        let right = ((input_coordinate + source_support).ceil() as i64)
            .clamp(i64::from(left) + 1, i64::from(source_size)) as u32;
        let input_coordinate = input_coordinate - 0.5;

        first_source_indices.push(left as usize);
        let weight_start = weights.len();
        let mut weight_sum = 0.0;
        for source_coordinate in left..right {
            let weight =
                lanczos3_kernel((source_coordinate as f32 - input_coordinate) / sample_ratio);
            weights.push(weight);
            weight_sum += weight;
        }
        for weight in &mut weights[weight_start..] {
            *weight /= weight_sum;
        }
        offsets.push(weights.len());
    }

    LanczosAxisWeights {
        first_source_indices,
        offsets,
        weights,
    }
}

fn lanczos3_kernel(value: f32) -> f32 {
    fn sinc(value: f32) -> f32 {
        let angle = value * std::f32::consts::PI;
        if value == 0.0 {
            1.0
        } else {
            angle.sin() / angle
        }
    }

    if value.abs() < 3.0 {
        sinc(value) * sinc(value / 3.0)
    } else {
        0.0
    }
}

/// Уменьшить RGBA8-изображение тем же separable Lanczos3, что и в image 0.25,
/// распараллеливая независимые выходные пиксели без изменения порядка накопления.
pub fn resize_lanczos3_rgba_parallel(
    source: &[Srgba<u8>],
    source_width: usize,
    source_height: usize,
    target_width: usize,
    target_height: usize,
) -> Vec<Srgba<u8>> {
    let vertical_weights = lanczos3_axis_weights(source_height as u32, target_height as u32);
    let intermediate_len = source_width * target_height;
    let mut intermediate = vec![[0.0_f32; 4]; intermediate_len];

    intermediate
        .par_chunks_mut(PARALLEL_RESIZE_CHUNK_PIXELS)
        .enumerate()
        .for_each(|(chunk_index, chunk)| {
            let first_output_index = chunk_index * PARALLEL_RESIZE_CHUNK_PIXELS;
            for (chunk_offset, output_pixel) in chunk.iter_mut().enumerate() {
                let output_index = first_output_index + chunk_offset;
                let output_y = output_index / source_width;
                let output_x = output_index % source_width;
                let weight_start = vertical_weights.offsets[output_y];
                let weight_end = vertical_weights.offsets[output_y + 1];
                let first_source_y = vertical_weights.first_source_indices[output_y];
                let mut channels = [0.0_f32; 4];

                for (sample_offset, &weight) in vertical_weights.weights[weight_start..weight_end]
                    .iter()
                    .enumerate()
                {
                    let source_index = (first_source_y + sample_offset) * source_width + output_x;
                    let source_pixel = source[source_index];
                    channels[0] += f32::from(source_pixel.red) * weight;
                    channels[1] += f32::from(source_pixel.green) * weight;
                    channels[2] += f32::from(source_pixel.blue) * weight;
                    channels[3] += f32::from(source_pixel.alpha) * weight;
                }

                *output_pixel = channels;
            }
        });

    let horizontal_weights = lanczos3_axis_weights(source_width as u32, target_width as u32);
    let output_len = target_width * target_height;
    let mut output = vec![Srgba::new(0, 0, 0, 0); output_len];

    output
        .par_chunks_mut(PARALLEL_RESIZE_CHUNK_PIXELS)
        .enumerate()
        .for_each(|(chunk_index, chunk)| {
            let first_output_index = chunk_index * PARALLEL_RESIZE_CHUNK_PIXELS;
            for (chunk_offset, output_pixel) in chunk.iter_mut().enumerate() {
                let output_index = first_output_index + chunk_offset;
                let output_y = output_index / target_width;
                let output_x = output_index % target_width;
                let weight_start = horizontal_weights.offsets[output_x];
                let weight_end = horizontal_weights.offsets[output_x + 1];
                let first_source_x = horizontal_weights.first_source_indices[output_x];
                let mut channels = [0.0_f32; 4];

                for (sample_offset, &weight) in horizontal_weights.weights[weight_start..weight_end]
                    .iter()
                    .enumerate()
                {
                    let source_index = output_y * source_width + first_source_x + sample_offset;
                    let source_pixel = intermediate[source_index];
                    channels[0] += source_pixel[0] * weight;
                    channels[1] += source_pixel[1] * weight;
                    channels[2] += source_pixel[2] * weight;
                    channels[3] += source_pixel[3] * weight;
                }

                *output_pixel = Srgba::new(
                    channels[0].clamp(0.0, 255.0).round() as u8,
                    channels[1].clamp(0.0, 255.0).round() as u8,
                    channels[2].clamp(0.0, 255.0).round() as u8,
                    channels[3].clamp(0.0, 255.0).round() as u8,
                );
            }
        });

    output
}

fn generate_lanczos3_mip_levels(
    base_pixels: &[Srgba<u8>],
    width: usize,
    height: usize,
) -> Vec<Vec<Srgba<u8>>> {
    let mut levels = vec![base_pixels.to_vec()];
    let mut level_width = width;
    let mut level_height = height;

    while level_width != 1 || level_height != 1 {
        let next_width = (level_width / 2).max(1);
        let next_height = (level_height / 2).max(1);
        let next_level = resize_lanczos3_rgba_parallel(
            levels.last().expect("base MIP level exists"),
            level_width,
            level_height,
            next_width,
            next_height,
        );
        levels.push(next_level);
        level_width = next_width;
        level_height = next_height;
    }

    levels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba_pixels(image: &RgbaImage) -> Vec<Srgba<u8>> {
        image
            .pixels()
            .map(|pixel| Srgba::new(pixel[0], pixel[1], pixel[2], pixel[3]))
            .collect()
    }

    fn varied_rgba_pixels(width: usize, height: usize) -> Vec<Srgba<u8>> {
        (0..width * height)
            .map(|index| {
                let index = index as u32;
                Srgba::new(
                    index.wrapping_mul(37) as u8,
                    index.wrapping_mul(73).wrapping_add(11) as u8,
                    index.wrapping_mul(109).wrapping_add(29) as u8,
                    index.wrapping_mul(53).wrapping_add(7) as u8,
                )
            })
            .collect()
    }

    fn reference_lanczos3_mip_levels(mut current: DynamicImage) -> Vec<Vec<Srgba<u8>>> {
        let mut levels = vec![rgba_pixels(&current.to_rgba8())];
        while current.width() != 1 || current.height() != 1 {
            let width = (current.width() / 2).max(1);
            let height = (current.height() / 2).max(1);
            current = current.resize_exact(width, height, FilterType::Lanczos3);
            levels.push(rgba_pixels(&current.to_rgba8()));
        }
        levels
    }

    fn reference_lanczos3_resize(
        pixels: &[Srgba<u8>],
        width: usize,
        height: usize,
        target_width: usize,
        target_height: usize,
    ) -> Vec<Srgba<u8>> {
        let source = RgbaImage::from_fn(width as u32, height as u32, |x, y| {
            let pixel = pixels[(y as usize) * width + x as usize];
            Rgba::from([pixel.red, pixel.green, pixel.blue, pixel.alpha])
        });
        rgba_pixels(
            &DynamicImage::ImageRgba8(source)
                .resize_exact(
                    target_width as u32,
                    target_height as u32,
                    FilterType::Lanczos3,
                )
                .to_rgba8(),
        )
    }

    #[test]
    fn parallel_lanczos3_resize_matches_image_crate_for_various_dimensions() {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();

        for (width, height) in [(1, 1), (1, 17), (19, 1), (31, 27), (257, 263)] {
            let base_pixels = varied_rgba_pixels(width, height);
            let base_image = RgbaImage::from_fn(width as u32, height as u32, |x, y| {
                let pixel = base_pixels[(y as usize) * width + x as usize];
                Rgba::from([pixel.red, pixel.green, pixel.blue, pixel.alpha])
            });
            let expected_levels =
                reference_lanczos3_mip_levels(DynamicImage::ImageRgba8(base_image));
            let pixel_levels = MipMappedTextureGenerator::Pixels(base_pixels.clone())
                .generate_mip_levels(width, height, FilterType::Lanczos3);
            assert_eq!(pixel_levels, expected_levels);

            let mut current_pixels = base_pixels;
            let mut current_width = width;
            let mut current_height = height;

            while current_width != 1 || current_height != 1 {
                let target_width = (current_width / 2).max(1);
                let target_height = (current_height / 2).max(1);
                let parallel = pool.install(|| {
                    resize_lanczos3_rgba_parallel(
                        &current_pixels,
                        current_width,
                        current_height,
                        target_width,
                        target_height,
                    )
                });
                let reference = reference_lanczos3_resize(
                    &current_pixels,
                    current_width,
                    current_height,
                    target_width,
                    target_height,
                );
                assert_eq!(
                    parallel, reference,
                    "Lanczos3 mismatch for {current_width}x{current_height} -> {target_width}x{target_height}"
                );

                current_pixels = parallel;
                current_width = target_width;
                current_height = target_height;
            }
        }
    }

    #[test]
    fn parallel_lanczos3_dynamic_images_match_the_sequential_reference() {
        let (width, height) = (257, 256);
        let rgba_pixels = varied_rgba_pixels(width, height);
        let rgba = RgbaImage::from_fn(width as u32, height as u32, |x, y| {
            let pixel = rgba_pixels[(y as usize) * width + x as usize];
            Rgba::from([pixel.red, pixel.green, pixel.blue, pixel.alpha])
        });
        let rgb = image::RgbImage::from_fn(width as u32, height as u32, |x, y| {
            let pixel = rgba.get_pixel(x, y);
            image::Rgb([pixel[0], pixel[1], pixel[2]])
        });
        let gray = image::GrayImage::from_fn(width as u32, height as u32, |x, y| {
            image::Luma([rgba.get_pixel(x, y)[0]])
        });
        let gray_alpha = image::GrayAlphaImage::from_fn(width as u32, height as u32, |x, y| {
            let pixel = rgba.get_pixel(x, y);
            image::LumaA([pixel[0], pixel[3]])
        });

        for image in [
            DynamicImage::ImageRgba8(rgba),
            DynamicImage::ImageRgb8(rgb),
            DynamicImage::ImageLuma8(gray),
            DynamicImage::ImageLumaA8(gray_alpha),
        ] {
            let expected = reference_lanczos3_mip_levels(image.clone());
            let actual = MipMappedTextureGenerator::Image(image.clone()).generate_mip_levels(
                width,
                height,
                FilterType::Lanczos3,
            );
            assert_eq!(actual, expected, "mismatch for {:?}", image.color());
        }
    }
}
