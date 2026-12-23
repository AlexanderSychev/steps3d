//! Работа с контейнером KTX2

use crate::utils::ExecutionTimer;
use getset::CopyGetters;
use ktx2::Reader;
use palette::Srgba;
use simple_error::{SimpleError, bail, simple_error};

const KTX2_MAGIC: [u8; 12] = [
    0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
];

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
        let timer = ExecutionTimer::new("[Ktx2Container] Initialize reader");
        let reader = Reader::new(value).map_err(SimpleError::from)?;
        timer.finish();

        let timer = ExecutionTimer::new("[Ktx2Container] Read header");
        let header = reader.header();
        timer.finish();

        let timer = ExecutionTimer::new("[Ktx2Container] Cast sizes");
        let width = usize::try_from(header.pixel_width).map_err(SimpleError::from)?;
        let height = usize::try_from(header.pixel_height).map_err(SimpleError::from)?;
        timer.finish();

        let mut decompressor = zstd::bulk::Decompressor::new().map_err(SimpleError::from)?;

        let timer = ExecutionTimer::new("[Ktx2Container] Read pixels");
        let mut pixels = Vec::with_capacity(header.level_count as usize);
        let mut level_num = 0;
        for level in reader.levels() {
            let pixel_count = (level.uncompressed_byte_length as usize) / 4;
            let mut level_pixels: Vec<Srgba<u8>> = bytemuck::allocation::zeroed_vec(pixel_count);

            match header.supercompression_scheme {
                Some(ktx2::SupercompressionScheme::Zstandard) => {
                    let timer = ExecutionTimer::new(&format!(
                        "[Ktx2Container] Read compressed pixels for level #{}",
                        level_num
                    ));
                    let dest_bytes: &mut [u8] = bytemuck::cast_slice_mut(&mut level_pixels);
                    let written = decompressor
                        .decompress_to_buffer(level.data, dest_bytes)
                        .map_err(SimpleError::from)?;
                    if written != dest_bytes.len() {
                        bail!("Unexpected decompressed size: {} != {}", written, dest_bytes.len());
                    }
                    timer.finish();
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
        timer.finish();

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
