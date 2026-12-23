//! Работа с контейнером KTX2

use getset::CopyGetters;
use ktx2::Reader;
use palette::Srgba;
use simple_error::{SimpleError, SimpleResult, bail, simple_error};

const KTX2_MAGIC: [u8; 12] = [
    0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
];
const RGBA8_BYTES_PER_PIXEL: usize = 4;

/// Проверить, что заголовок соответствует поддерживаемому профилю KTX2.
fn validate_header(header: &ktx2::Header) -> SimpleResult<(usize, usize, usize)> {
    if header.format != Some(ktx2::Format::R8G8B8A8_UNORM) {
        bail!(
            "Unsupported KTX2 format: {:?}; expected R8G8B8A8_UNORM",
            header.format
        );
    }
    if header.type_size != 1 {
        bail!(
            "Unsupported KTX2 type size: {}; expected 1",
            header.type_size
        );
    }
    if header.pixel_width == 0 || header.pixel_height == 0 {
        bail!("Unsupported KTX2 texture dimension: expected non-zero 2D dimensions");
    }
    if header.pixel_depth != 0 || header.layer_count != 0 || header.face_count != 1 {
        bail!(
            "Unsupported KTX2 texture layout: expected one 2D image (depth 0, layers 0, faces 1), got depth {}, layers {}, faces {}",
            header.pixel_depth,
            header.layer_count,
            header.face_count
        );
    }
    if !matches!(
        header.supercompression_scheme,
        None | Some(ktx2::SupercompressionScheme::Zstandard)
    ) {
        bail!(
            "Unsupported KTX2 supercompression: {:?}",
            header.supercompression_scheme
        );
    }

    let width = usize::try_from(header.pixel_width).map_err(SimpleError::from)?;
    let height = usize::try_from(header.pixel_height).map_err(SimpleError::from)?;
    let max_dimension = width.max(height);
    let max_mip_levels =
        usize::try_from(usize::BITS - max_dimension.leading_zeros()).map_err(SimpleError::from)?;
    let level_count = usize::try_from(header.level_count.max(1)).map_err(SimpleError::from)?;
    if level_count > max_mip_levels {
        bail!(
            "Invalid KTX2 mip level count: {} levels for {}x{} texture (maximum {})",
            level_count,
            width,
            height,
            max_mip_levels
        );
    }

    Ok((width, height, level_count))
}

fn expected_level_byte_len(width: usize, height: usize) -> SimpleResult<usize> {
    width
        .checked_mul(height)
        .and_then(|pixel_count| pixel_count.checked_mul(RGBA8_BYTES_PER_PIXEL))
        .ok_or_else(|| simple_error!("KTX2 mip level byte length overflow"))
}

fn validate_level_size(
    level_num: usize,
    width: usize,
    height: usize,
    uncompressed_byte_length: u64,
    data_len: Option<usize>,
) -> SimpleResult<usize> {
    let expected_byte_len = expected_level_byte_len(width, height)?;
    let expected_byte_len_u64 = u64::try_from(expected_byte_len).map_err(SimpleError::from)?;
    if uncompressed_byte_length != expected_byte_len_u64 {
        bail!(
            "Invalid KTX2 mip level #{} uncompressed size: {} bytes; expected {} for {}x{} RGBA8",
            level_num,
            uncompressed_byte_length,
            expected_byte_len,
            width,
            height
        );
    }
    if let Some(data_len) = data_len
        && data_len != expected_byte_len
    {
        bail!(
            "Invalid KTX2 mip level #{} data size: {} bytes; expected {}",
            level_num,
            data_len,
            expected_byte_len
        );
    }
    Ok(expected_byte_len)
}

/// Проверить, является ли принятный набор байт KTX2-контейнером
pub fn is_ktx2(data: &[u8]) -> bool {
    data.starts_with(&KTX2_MAGIC)
}

/// Контейнер KTX2 с предварительно рассчитанными MIP-уровнями
#[derive(Debug, CopyGetters)]
pub struct Ktx2Container {
    /// Ширина в пикселях
    #[getset(get_copy = "pub with_prefix")]
    width: usize,
    /// Высота в пикселях
    #[getset(get_copy = "pub with_prefix")]
    height: usize,
    /// Пиксели по MIP-уровням (от оригинального размера к минимальному)
    #[getset(skip)]
    pixels: Vec<Vec<Srgba<u8>>>,
}
impl TryFrom<&[u8]> for Ktx2Container {
    type Error = SimpleError;

    fn try_from(value: &[u8]) -> Result<Self, Self::Error> {
        let reader = Reader::new(value).map_err(SimpleError::from)?;

        let header = reader.header();

        let (width, height, expected_level_count) = validate_header(&header)?;

        let mut decompressor =
            if header.supercompression_scheme == Some(ktx2::SupercompressionScheme::Zstandard) {
                Some(zstd::bulk::Decompressor::new().map_err(SimpleError::from)?)
            } else {
                None
            };

        let mut pixels = Vec::with_capacity(expected_level_count);
        let mut level_num = 0;
        for level in reader.levels() {
            let level_width = (width >> level_num).max(1);
            let level_height = (height >> level_num).max(1);
            let expected_byte_len = validate_level_size(
                level_num,
                level_width,
                level_height,
                level.uncompressed_byte_length,
                header
                    .supercompression_scheme
                    .is_none()
                    .then_some(level.data.len()),
            )?;

            let pixel_count = expected_byte_len / RGBA8_BYTES_PER_PIXEL;
            let mut level_pixels: Vec<Srgba<u8>> = bytemuck::allocation::zeroed_vec(pixel_count);

            match header.supercompression_scheme {
                Some(ktx2::SupercompressionScheme::Zstandard) => {
                    let dest_bytes: &mut [u8] = bytemuck::cast_slice_mut(&mut level_pixels);
                    let decompressor = decompressor.as_mut().ok_or_else(|| {
                        simple_error!("Missing Zstandard decompressor for KTX2 level")
                    })?;
                    let written = decompressor
                        .decompress_to_buffer(level.data, dest_bytes)
                        .map_err(SimpleError::from)?;
                    if written != dest_bytes.len() {
                        bail!(
                            "Unexpected decompressed size: {} != {}",
                            written,
                            dest_bytes.len()
                        );
                    }
                }
                None => {
                    let src_pixels: &[Srgba<u8>] = bytemuck::try_cast_slice(level.data)
                        .map_err(|err| simple_error!(err.to_string()))?;
                    level_pixels.copy_from_slice(src_pixels);
                }
                other => bail!("Unsupported supercompression: {:?}", other),
            }

            pixels.push(level_pixels);
            level_num += 1;
        }
        if level_num != expected_level_count {
            bail!(
                "Invalid KTX2 mip level count: found {}, expected {}",
                level_num,
                expected_level_count
            );
        }

        Ok(Self {
            width,
            height,
            pixels,
        })
    }
}
impl Ktx2Container {
    /// Извлечь пиксели из контейнера
    pub fn into_pixels(self) -> Vec<Vec<Srgba<u8>>> {
        self.pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(
        format: Option<ktx2::Format>,
        width: u32,
        height: u32,
        depth: u32,
        layers: u32,
        faces: u32,
        levels: u32,
        supercompression_scheme: Option<ktx2::SupercompressionScheme>,
    ) -> ktx2::Header {
        ktx2::Header {
            format,
            type_size: 1,
            pixel_width: width,
            pixel_height: height,
            pixel_depth: depth,
            layer_count: layers,
            face_count: faces,
            level_count: levels,
            supercompression_scheme,
            index: ktx2::Index {
                dfd_byte_offset: 0,
                dfd_byte_length: 0,
                kvd_byte_offset: 0,
                kvd_byte_length: 0,
                sgd_byte_offset: 0,
                sgd_byte_length: 0,
            },
        }
    }

    fn valid_header() -> ktx2::Header {
        header(
            Some(ktx2::Format::R8G8B8A8_UNORM),
            8,
            4,
            0,
            0,
            1,
            4,
            Some(ktx2::SupercompressionScheme::Zstandard),
        )
    }

    #[test]
    fn accepts_supported_two_dimensional_rgba8_profile() {
        assert_eq!(validate_header(&valid_header()).unwrap(), (8, 4, 4));
    }

    #[test]
    fn rejects_unsupported_format_and_layout() {
        let mut unsupported_format = valid_header();
        unsupported_format.format = Some(ktx2::Format::R8G8B8A8_SRGB);
        assert!(validate_header(&unsupported_format).is_err());

        let mut unsupported_type_size = valid_header();
        unsupported_type_size.type_size = 4;
        assert!(validate_header(&unsupported_type_size).is_err());

        let mut unsupported_depth = valid_header();
        unsupported_depth.pixel_depth = 1;
        assert!(validate_header(&unsupported_depth).is_err());

        let mut unsupported_layers = valid_header();
        unsupported_layers.layer_count = 1;
        assert!(validate_header(&unsupported_layers).is_err());

        let mut unsupported_faces = valid_header();
        unsupported_faces.face_count = 6;
        assert!(validate_header(&unsupported_faces).is_err());

        let mut unsupported_supercompression = valid_header();
        unsupported_supercompression.supercompression_scheme =
            Some(ktx2::SupercompressionScheme::ZLIB);
        assert!(validate_header(&unsupported_supercompression).is_err());
    }

    #[test]
    fn rejects_invalid_mip_counts_and_zero_dimensions() {
        let mut too_many_levels = valid_header();
        too_many_levels.level_count = 5;
        assert!(validate_header(&too_many_levels).is_err());

        let mut zero_width = valid_header();
        zero_width.pixel_width = 0;
        assert!(validate_header(&zero_width).is_err());

        let mut zero_height = valid_header();
        zero_height.pixel_height = 0;
        assert!(validate_header(&zero_height).is_err());
    }

    #[test]
    fn allows_ktx_implicit_single_mip_level() {
        let mut one_level = valid_header();
        one_level.level_count = 0;
        assert_eq!(validate_header(&one_level).unwrap(), (8, 4, 1));
    }

    #[test]
    fn validates_exact_level_sizes_and_rejects_mismatches() {
        assert_eq!(validate_level_size(0, 8, 4, 128, Some(128)).unwrap(), 128);
        assert!(validate_level_size(0, 8, 4, 127, Some(128)).is_err());
        assert!(validate_level_size(0, 8, 4, 128, Some(127)).is_err());
    }

    #[test]
    fn rejects_level_size_overflow() {
        assert!(expected_level_byte_len(usize::MAX, 2).is_err());
    }

    #[test]
    fn rejects_truncated_container_without_panicking() {
        assert!(Ktx2Container::try_from(&[][..]).is_err());
        assert!(Ktx2Container::try_from(&KTX2_MAGIC[..]).is_err());
    }
}
