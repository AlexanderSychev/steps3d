//! Режимы хранения пикселей текстуры

use super::super::typings::impl_gl_enum_traits;
use strum::{FromRepr, VariantArray};

/// Режимы упаковки пикселей в памяти
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, VariantArray)]
#[repr(u32)]
pub enum PixelPackMode {
    RowLength = gl::PACK_ROW_LENGTH,
    SkipPixels = gl::PACK_SKIP_PIXELS,
    SkipRows = gl::PACK_SKIP_ROWS,
    Alignment = gl::PACK_ALIGNMENT
}

/// Режимы распаковки пикселей в памяти
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, VariantArray)]
#[repr(u32)]
pub enum PixelUnpackMode {
    RowLength = gl::UNPACK_ROW_LENGTH,
    ImageHeight = gl::UNPACK_IMAGE_HEIGHT,
    SkipPixels = gl::UNPACK_SKIP_PIXELS,
    SkipRows = gl::UNPACK_SKIP_ROWS,
    SkipImages = gl::UNPACK_SKIP_IMAGES,
    Alignment = gl::UNPACK_ALIGNMENT,
}

impl_gl_enum_traits!(PixelPackMode, PixelUnpackMode);

pub struct PixelStorageManager {

}

/// Менеджер настройки выравнивания пикселей
pub struct PixelUnpackAlignmentManager {
    /// Стек значений
    stack: Vec<i32>,
}
// impl PixelUnpackAlignmentManager {
//     pub (in crate::opengl) fn from_current_context() -> Self {
//         let mut current = 0;
//         unsafe {
//             gl::GetIntegerv(gl::UNPACK_ALIGNMENT, &mut current);
//         };

//         if current != 0 {}
//     }
// }
