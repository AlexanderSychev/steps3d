//! Работа с контейнером KTX2

use getset::CopyGetters;
use ktx2::Reader;
use palette::Srgba;
use simple_error::{SimpleError, SimpleResult, bail, simple_error};

const KTX2_MAGIC: [u8; 12] = [
    0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
];
const RGBA8_BYTES_PER_PIXEL: usize = 4;

/// Цветовое пространство данных KTX2-текстуры
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ktx2ColorSpace {
    /// Линейные данные: формат `R8G8B8A8_UNORM`, transfer function `linear`
    Linear,
    /// Цветовые данные в sRGB: формат `R8G8B8A8_SRGB`, transfer function `sRGB`
    Srgb,
}
impl Ktx2ColorSpace {
    /// Определить цветовое пространство по формату заголовка.
    fn from_header(header: &ktx2::Header) -> SimpleResult<Self> {
        match header.format {
            Some(ktx2::Format::R8G8B8A8_UNORM) => Ok(Self::Linear),
            Some(ktx2::Format::R8G8B8A8_SRGB) => Ok(Self::Srgb),
            format => bail!(
                "Unsupported KTX2 format: {:?}; expected R8G8B8A8_UNORM or R8G8B8A8_SRGB",
                format
            ),
        }
    }

    /// Ожидаемая DFD transfer function для цветового пространства.
    fn expected_transfer_function(self) -> ktx2::TransferFunction {
        match self {
            Self::Linear => ktx2::TransferFunction::Linear,
            Self::Srgb => ktx2::TransferFunction::SRGB,
        }
    }
}

/// Проверить, что DFD transfer function соответствует формату текстуры.
fn validate_transfer_function(
    color_space: Ktx2ColorSpace,
    transfer_function: Option<ktx2::TransferFunction>,
) -> SimpleResult<()> {
    let expected = color_space.expected_transfer_function();
    if transfer_function != Some(expected) {
        bail!(
            "Unsupported KTX2 transfer function: {:?}; expected {:?} for {:?}",
            transfer_function,
            expected,
            color_space
        );
    }
    Ok(())
}

/// Проверить, что заголовок соответствует поддерживаемому профилю KTX2.
fn validate_header(header: &ktx2::Header) -> SimpleResult<(usize, usize, usize, Ktx2ColorSpace)> {
    let color_space = Ktx2ColorSpace::from_header(header)?;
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

    Ok((width, height, level_count, color_space))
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
    /// Цветовое пространство данных текстуры
    #[getset(get_copy = "pub with_prefix")]
    color_space: Ktx2ColorSpace,
    /// Пиксели по MIP-уровням (от оригинального размера к минимальному)
    #[getset(skip)]
    pixels: Vec<Vec<Srgba<u8>>>,
}
impl TryFrom<&[u8]> for Ktx2Container {
    type Error = SimpleError;

    fn try_from(value: &[u8]) -> Result<Self, Self::Error> {
        let reader = Reader::new(value).map_err(SimpleError::from)?;

        let header = reader.header();

        let (width, height, expected_level_count, color_space) = validate_header(&header)?;
        validate_transfer_function(color_space, reader.transfer_function())?;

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
            color_space,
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

/// Создать минимальный валидный KTX2-контейнер с одним MIP-уровнем (для тестов).
#[cfg(test)]
pub(crate) fn make_test_ktx2(format: ktx2::Format) -> Vec<u8> {
    let width = 2u32;
    let height = 2u32;
    let pixels = vec![0u8; (width * height * RGBA8_BYTES_PER_PIXEL as u32) as usize];
    let (basic_dfd, _) = ktx2::dfd::Basic::from_format(format).unwrap();
    let dfd_block = ktx2::dfd::Block::Basic(basic_dfd).to_vec();
    let dfd_len = 4 + dfd_block.len();
    let dfd_offset = ktx2::Header::LENGTH + ktx2::LevelIndex::LENGTH;
    let data_offset = dfd_offset + dfd_len;
    let header = ktx2::Header {
        format: Some(format),
        type_size: 1,
        pixel_width: width,
        pixel_height: height,
        pixel_depth: 0,
        layer_count: 0,
        face_count: 1,
        level_count: 1,
        supercompression_scheme: None,
        index: ktx2::Index {
            dfd_byte_offset: dfd_offset as u32,
            dfd_byte_length: dfd_len as u32,
            kvd_byte_offset: 0,
            kvd_byte_length: 0,
            sgd_byte_offset: 0,
            sgd_byte_length: 0,
        },
    };
    let level_index = ktx2::LevelIndex {
        byte_offset: data_offset as u64,
        byte_length: pixels.len() as u64,
        uncompressed_byte_length: pixels.len() as u64,
    };

    let mut output = header.as_bytes().to_vec();
    output.extend_from_slice(&level_index.as_bytes());
    output.extend_from_slice(&(dfd_len as u32).to_le_bytes());
    output.extend_from_slice(&dfd_block);
    output.extend_from_slice(&pixels);
    output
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

    fn make_ktx2(
        width: u32,
        height: u32,
        levels: &[Vec<u8>],
        supercompression_scheme: Option<ktx2::SupercompressionScheme>,
    ) -> Vec<u8> {
        let format = ktx2::Format::R8G8B8A8_UNORM;
        let (basic_dfd, _) = ktx2::dfd::Basic::from_format(format).unwrap();
        let dfd_block = ktx2::dfd::Block::Basic(basic_dfd).to_vec();
        let dfd_len = 4 + dfd_block.len();
        let level_index_offset = ktx2::Header::LENGTH;
        let dfd_offset = level_index_offset + levels.len() * ktx2::LevelIndex::LENGTH;
        let image_data_offset = dfd_offset + dfd_len;
        let mut header = header(
            Some(format),
            width,
            height,
            0,
            0,
            1,
            levels.len() as u32,
            supercompression_scheme,
        );
        header.type_size = 1;
        header.index.dfd_byte_offset = dfd_offset as u32;
        header.index.dfd_byte_length = dfd_len as u32;

        let mut encoded_levels = Vec::with_capacity(levels.len());
        for level in levels {
            encoded_levels.push(match supercompression_scheme {
                Some(ktx2::SupercompressionScheme::Zstandard) => {
                    zstd::bulk::compress(level, 1).unwrap()
                }
                None => level.clone(),
                _ => panic!("test fixture only supports no compression or Zstandard"),
            });
        }

        let mut output = header.as_bytes().to_vec();
        let mut data_offset = image_data_offset;
        for (raw_level, encoded_level) in levels.iter().zip(&encoded_levels) {
            let level_index = ktx2::LevelIndex {
                byte_offset: data_offset as u64,
                byte_length: encoded_level.len() as u64,
                uncompressed_byte_length: raw_level.len() as u64,
            };
            output.extend_from_slice(&level_index.as_bytes());
            data_offset += encoded_level.len();
        }

        output.extend_from_slice(&(dfd_len as u32).to_le_bytes());
        output.extend_from_slice(&dfd_block);
        for encoded_level in encoded_levels {
            output.extend_from_slice(&encoded_level);
        }
        output
    }

    fn sample_levels() -> Vec<Vec<u8>> {
        vec![
            (0..32).map(|value| value as u8).collect(),
            (32..40).map(|value| value as u8).collect(),
            (40..44).map(|value| value as u8).collect(),
        ]
    }

    fn set_level_index(bytes: &mut [u8], level_num: usize, level_index: ktx2::LevelIndex) {
        let start = ktx2::Header::LENGTH + level_num * ktx2::LevelIndex::LENGTH;
        bytes[start..start + ktx2::LevelIndex::LENGTH].copy_from_slice(&level_index.as_bytes());
    }

    #[test]
    fn accepts_supported_two_dimensional_rgba8_profile() {
        assert_eq!(
            validate_header(&valid_header()).unwrap(),
            (8, 4, 4, Ktx2ColorSpace::Linear)
        );
    }

    #[test]
    fn accepts_srgb_format_with_matching_transfer_function() {
        let mut srgb_header = valid_header();
        srgb_header.format = Some(ktx2::Format::R8G8B8A8_SRGB);
        assert_eq!(
            validate_header(&srgb_header).unwrap(),
            (8, 4, 4, Ktx2ColorSpace::Srgb)
        );
        assert!(
            validate_transfer_function(Ktx2ColorSpace::Srgb, Some(ktx2::TransferFunction::SRGB))
                .is_ok()
        );
        assert!(
            validate_transfer_function(
                Ktx2ColorSpace::Linear,
                Some(ktx2::TransferFunction::Linear)
            )
            .is_ok()
        );
    }

    #[test]
    fn rejects_transfer_function_mismatch() {
        assert!(
            validate_transfer_function(Ktx2ColorSpace::Srgb, Some(ktx2::TransferFunction::Linear))
                .is_err()
        );
        assert!(
            validate_transfer_function(Ktx2ColorSpace::Linear, Some(ktx2::TransferFunction::SRGB))
                .is_err()
        );
        assert!(validate_transfer_function(Ktx2ColorSpace::Srgb, None).is_err());
        assert!(validate_transfer_function(Ktx2ColorSpace::Linear, None).is_err());
    }

    #[test]
    fn rejects_unsupported_format_and_layout() {
        let mut unsupported_format = valid_header();
        unsupported_format.format = Some(ktx2::Format::R8G8B8A8_SNORM);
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
        assert_eq!(
            validate_header(&one_level).unwrap(),
            (8, 4, 1, Ktx2ColorSpace::Linear)
        );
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

    #[test]
    fn parses_uncompressed_mip_chain_and_preserves_rgba_pixels() {
        let levels = sample_levels();
        let bytes = make_ktx2(4, 2, &levels, None);
        let texture = Ktx2Container::try_from(bytes.as_slice()).unwrap();

        assert_eq!(texture.get_color_space(), Ktx2ColorSpace::Linear);
        assert_eq!(texture.get_width(), 4);
        assert_eq!(texture.get_height(), 2);
        assert_eq!(texture.pixels.len(), 3);
        assert_eq!(texture.pixels[0][0], Srgba::new(0, 1, 2, 3));
        assert_eq!(texture.pixels[0][7], Srgba::new(28, 29, 30, 31));
        assert_eq!(texture.pixels[1][0], Srgba::new(32, 33, 34, 35));
        assert_eq!(texture.pixels[2][0], Srgba::new(40, 41, 42, 43));
    }

    #[test]
    fn parses_zstandard_compressed_mip_chain() {
        let levels = sample_levels();
        let bytes = make_ktx2(4, 2, &levels, Some(ktx2::SupercompressionScheme::Zstandard));
        let texture = Ktx2Container::try_from(bytes.as_slice()).unwrap();

        assert_eq!(texture.pixels.len(), levels.len());
        for (parsed, expected) in texture.pixels.iter().zip(levels) {
            assert_eq!(bytemuck::cast_slice::<Srgba<u8>, u8>(parsed), expected);
        }
    }

    #[test]
    fn rejects_invalid_uncompressed_level_size_without_panicking() {
        let mut bytes = make_ktx2(4, 2, &sample_levels(), None);
        let invalid_level = ktx2::LevelIndex {
            byte_offset: (ktx2::Header::LENGTH + 3 * ktx2::LevelIndex::LENGTH + 4 + 92) as u64,
            byte_length: 7,
            uncompressed_byte_length: 7,
        };
        set_level_index(&mut bytes, 0, invalid_level);

        assert!(Ktx2Container::try_from(bytes.as_slice()).is_err());
    }

    #[test]
    fn rejects_invalid_uncompressed_byte_length_before_allocating() {
        let mut bytes = make_ktx2(4, 2, &sample_levels(), None);
        let level_index_start = ktx2::Header::LENGTH;
        let uncompressed_len_offset = level_index_start + 16;
        bytes[uncompressed_len_offset..uncompressed_len_offset + 8]
            .copy_from_slice(&u64::MAX.to_le_bytes());

        assert!(Ktx2Container::try_from(bytes.as_slice()).is_err());
    }

    #[test]
    fn parses_srgb_container_and_exposes_color_space() {
        let bytes = make_test_ktx2(ktx2::Format::R8G8B8A8_SRGB);
        let texture = Ktx2Container::try_from(bytes.as_slice()).unwrap();

        assert_eq!(texture.get_color_space(), Ktx2ColorSpace::Srgb);
        assert_eq!(texture.get_width(), 2);
        assert_eq!(texture.get_height(), 2);
    }

    #[test]
    fn rejects_corrupt_zstandard_level_without_panicking() {
        let mut bytes = make_ktx2(
            4,
            2,
            &sample_levels(),
            Some(ktx2::SupercompressionScheme::Zstandard),
        );
        let invalid_level = ktx2::LevelIndex {
            byte_offset: bytes.len() as u64,
            byte_length: 1,
            uncompressed_byte_length: 32,
        };
        set_level_index(&mut bytes, 0, invalid_level);
        bytes.push(0);

        assert!(Ktx2Container::try_from(bytes.as_slice()).is_err());
    }
}
