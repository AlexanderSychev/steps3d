//! Режимы хранения пикселей текстуры

use super::super::context::OpenGlContext;
use simple_error::{SimpleError, SimpleResult};
use strum::{EnumCount, VariantArray};

/// Булевы параметры хранения пикселей
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, VariantArray, EnumCount)]
#[repr(usize)]
pub enum PixelStorageBoolParam {
    /// Инвертировать порядок байтов
    SwapBytes = 0,
    /// Порядок битов внутри байта:
    ///   - Если `true`, то биты упорядочены от младщего к старшему;
    ///   - В ином случае — от старшего к младшему;
    LsbFirst = 1,
}
impl PixelStorageBoolParam {
    /// Возвращает индекс булева параметра
    const fn index(self) -> usize {
        self as usize
    }
}

/// Целочисленные параметры хранения пикселей
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, VariantArray, EnumCount)]
#[repr(usize)]
pub enum PixelStorageIntParam {
    /// Полная ширина буфера в пикселях
    RowLength = 0,
    /// Полная высота одного 2D-слоя в строках (пикселях по вертикали) при работе с 3D-текстурами
    ImageHeight = 1,
    /// Сколько пикселей пропустить по горизонтали (ось X) от начала строки до нужного фрагмента
    SkipPixels = 2,
    /// Сколько строк пропустить по вертикали (ось Y) от начала изображения
    SkipRows = 3,
    /// Сколько 2D-слоёв пропустить по глубине (ось Z)
    SkipImages = 4,
}
impl PixelStorageIntParam {
    /// Возвращает индекс целочисленного параметра
    const fn index(self) -> usize {
        self as usize
    }
}

/// Выравнивание пикселей
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, Default)]
#[repr(i32)]
pub enum PixelAlignment {
    /// Один байт
    One = 1,
    /// Два байта
    Two = 2,
    /// Четыре байта
    #[default]
    Four = 4,
    /// Восемь байт
    Eight = 8,
}
impl TryFrom<i32> for PixelAlignment {
    type Error = SimpleError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::One),
            2 => Ok(Self::Two),
            4 => Ok(Self::Four),
            8 => Ok(Self::Eight),
            _ => Err(SimpleError::new(format!(
                "Invalid pixel alignment: {value}"
            ))),
        }
    }
}

/// Группа параметров хранения пикселей
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, VariantArray, EnumCount)]
#[repr(usize)]
pub enum PixelStorageParamsGroup {
    /// Хранение пикселей при чтении
    Pack = 0,
    /// Хранение пикселей при записи
    Unpack = 1,
}
impl PixelStorageParamsGroup {
    /// Возвращает индекс группы параметров
    const fn index(self) -> usize {
        self as usize
    }
}

/// Преобразует булев параметр хранения пикселей в соответствующую GL-константу
fn to_gl_bool_param(group: PixelStorageParamsGroup, param: PixelStorageBoolParam) -> u32 {
    match (group, param) {
        (PixelStorageParamsGroup::Pack, PixelStorageBoolParam::SwapBytes) => gl::PACK_SWAP_BYTES,
        (PixelStorageParamsGroup::Pack, PixelStorageBoolParam::LsbFirst) => gl::PACK_LSB_FIRST,
        (PixelStorageParamsGroup::Unpack, PixelStorageBoolParam::SwapBytes) => {
            gl::UNPACK_SWAP_BYTES
        }
        (PixelStorageParamsGroup::Unpack, PixelStorageBoolParam::LsbFirst) => gl::UNPACK_LSB_FIRST,
    }
}

/// Преобразует целочисленный параметр хранения пикселей в соответствующую GL-константу
fn to_gl_int_param(group: PixelStorageParamsGroup, param: PixelStorageIntParam) -> u32 {
    match (group, param) {
        (PixelStorageParamsGroup::Pack, PixelStorageIntParam::RowLength) => gl::PACK_ROW_LENGTH,
        (PixelStorageParamsGroup::Pack, PixelStorageIntParam::ImageHeight) => gl::PACK_IMAGE_HEIGHT,
        (PixelStorageParamsGroup::Pack, PixelStorageIntParam::SkipPixels) => gl::PACK_SKIP_PIXELS,
        (PixelStorageParamsGroup::Pack, PixelStorageIntParam::SkipRows) => gl::PACK_SKIP_ROWS,
        (PixelStorageParamsGroup::Pack, PixelStorageIntParam::SkipImages) => gl::PACK_SKIP_IMAGES,
        (PixelStorageParamsGroup::Unpack, PixelStorageIntParam::RowLength) => gl::UNPACK_ROW_LENGTH,
        (PixelStorageParamsGroup::Unpack, PixelStorageIntParam::ImageHeight) => {
            gl::UNPACK_IMAGE_HEIGHT
        }
        (PixelStorageParamsGroup::Unpack, PixelStorageIntParam::SkipPixels) => {
            gl::UNPACK_SKIP_PIXELS
        }
        (PixelStorageParamsGroup::Unpack, PixelStorageIntParam::SkipRows) => gl::UNPACK_SKIP_ROWS,
        (PixelStorageParamsGroup::Unpack, PixelStorageIntParam::SkipImages) => {
            gl::UNPACK_SKIP_IMAGES
        }
    }
}

/// Преобразует параметр выравнивания пикселей в соответствующую GL-константу
fn to_gl_alignment_param(group: PixelStorageParamsGroup) -> u32 {
    match group {
        PixelStorageParamsGroup::Pack => gl::PACK_ALIGNMENT,
        PixelStorageParamsGroup::Unpack => gl::UNPACK_ALIGNMENT,
    }
}

/// Менеджер параметров хранения пикселей
#[derive(Debug)]
pub struct PixelStorageManager {
    /// Выравниевание пикселей
    alignment_params: [PixelAlignment; PixelStorageParamsGroup::COUNT],
    /// Булевы параметры хранения пикселей
    bool_params: [[bool; PixelStorageBoolParam::COUNT]; PixelStorageParamsGroup::COUNT],
    /// Целочисленные параметры хранения пикселей
    int_params: [[u32; PixelStorageIntParam::COUNT]; PixelStorageParamsGroup::COUNT],
}
impl PixelStorageManager {
    /// Создаёт менеджер параметров хранения пикселей
    pub(in crate::opengl) fn try_from_current_context() -> SimpleResult<Self> {
        let mut bool_params =
            [[false; PixelStorageBoolParam::COUNT]; PixelStorageParamsGroup::COUNT];
        let mut int_params = [[0u32; PixelStorageIntParam::COUNT]; PixelStorageParamsGroup::COUNT];
        let mut alignment_params = [PixelAlignment::default(); PixelStorageParamsGroup::COUNT];

        for group in PixelStorageParamsGroup::VARIANTS {
            {
                let gl_param = to_gl_alignment_param(*group);
                let mut value = 0;
                unsafe { gl::GetIntegerv(gl_param, &mut value) }
                let value = PixelAlignment::try_from(value)?;
                alignment_params[group.index()] = value;
            }

            for param in PixelStorageBoolParam::VARIANTS {
                let gl_param = to_gl_bool_param(*group, *param);
                let mut value = 0;
                unsafe { gl::GetBooleanv(gl_param, &mut value) };
                bool_params[group.index()][param.index()] = value != 0;
            }

            for param in PixelStorageIntParam::VARIANTS {
                let gl_param = to_gl_int_param(*group, *param);
                let mut value = 0;
                unsafe { gl::GetIntegerv(gl_param, &mut value) };
                let value = u32::try_from(value).map_err(SimpleError::from)?;
                int_params[group.index()][param.index()] = value;
            }
        }

        Ok(Self {
            alignment_params,
            bool_params,
            int_params,
        })
    }

    /// Устанавливает выравнивание пикселей
    pub fn set_alignment(&mut self, group: PixelStorageParamsGroup, alignment: PixelAlignment) {
        let current = self.get_alignment(group);
        if current != alignment {
            let gl_param = to_gl_alignment_param(group);
            unsafe {
                gl::PixelStorei(gl_param, alignment as i32);
            }
            self.alignment_params[group.index()] = alignment;
        }
    }

    /// Возвращает выравнивание пикселей
    pub fn get_alignment(&self, group: PixelStorageParamsGroup) -> PixelAlignment {
        self.alignment_params[group.index()]
    }

    /// Устанавливает булев параметр хранения пикселей
    pub fn set_bool_param(
        &mut self,
        group: PixelStorageParamsGroup,
        param: PixelStorageBoolParam,
        value: bool,
    ) {
        let current = self.get_bool_param(group, param);
        if current != value {
            let gl_param = to_gl_bool_param(group, param);
            unsafe {
                gl::PixelStorei(gl_param, value as i32);
            }
            self.bool_params[group.index()][param.index()] = value;
        }
    }

    /// Возвращает булев параметр хранения пикселей
    pub fn get_bool_param(
        &self,
        group: PixelStorageParamsGroup,
        param: PixelStorageBoolParam,
    ) -> bool {
        self.bool_params[group.index()][param.index()]
    }

    /// Устанавливает целочисленный параметр хранения пикселей
    pub fn set_int_param(
        &mut self,
        group: PixelStorageParamsGroup,
        param: PixelStorageIntParam,
        value: u32,
    ) {
        let current = self.get_int_param(group, param);
        if current != value {
            let gl_param = to_gl_int_param(group, param);
            unsafe {
                gl::PixelStorei(gl_param, value as i32);
            }
            self.int_params[group.index()][param.index()] = value;
        }
    }

    /// Возвращает целочисленный параметр хранения пикселей
    pub fn get_int_param(
        &self,
        group: PixelStorageParamsGroup,
        param: PixelStorageIntParam,
    ) -> u32 {
        self.int_params[group.index()][param.index()]
    }
}

/// RAII-структура для временной (пока существует) установки выравнивания пикселей
pub struct PixelAlignmentGuard<'guard, 'native> {
    /// Связанный контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Группа параметров
    group: PixelStorageParamsGroup,
    /// Предыдущее выравнивание
    previous: PixelAlignment,
}
impl<'guard, 'native> PixelAlignmentGuard<'guard, 'native> {
    /// Создаёт RAII-структуру для установки выравнивания пикселей
    pub(in crate::opengl) fn try_new(
        context: &'guard mut OpenGlContext<'native>,
        group: PixelStorageParamsGroup,
        next: PixelAlignment,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        let storage = context.get_pixel_storage_manager_mut();
        let previous = storage.get_alignment(group);
        storage.set_alignment(group, next);

        Ok(Self {
            context,
            group,
            previous,
        })
    }

    /// Возвращает связанный контекст OpenGL
    pub fn get_context(&self) -> &OpenGlContext<'native> {
        self.context
    }

    /// Возвращает связанный контекст OpenGL (изменяемую ссылку)
    pub fn get_context_mut(&mut self) -> &mut OpenGlContext<'native> {
        self.context
    }
}
impl Drop for PixelAlignmentGuard<'_, '_> {
    fn drop(&mut self) {
        if self.context.is_current() {
            self.context
                .get_pixel_storage_manager_mut()
                .set_alignment(self.group, self.previous);
        } else {
            log::error!("The pixel alignment guard has been dropped outside of its OpenGL context");
        }
    }
}

/// RAII-структура для временной (пока существует) установки булева параметра
pub struct PixelBoolParamGuard<'guard, 'native> {
    /// Связанный контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Группа параметров
    group: PixelStorageParamsGroup,
    /// Параметр
    param: PixelStorageBoolParam,
    /// Предыдущее значение
    previous: bool,
}
impl<'guard, 'native> PixelBoolParamGuard<'guard, 'native> {
    /// Создаёт RAII-структуру для установки булева параметра хранения пикселей
    pub(in crate::opengl) fn try_new(
        context: &'guard mut OpenGlContext<'native>,
        group: PixelStorageParamsGroup,
        param: PixelStorageBoolParam,
        next: bool,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        let storage = context.get_pixel_storage_manager_mut();
        let previous = storage.get_bool_param(group, param);
        storage.set_bool_param(group, param, next);

        Ok(Self {
            context,
            group,
            param,
            previous,
        })
    }

    /// Возвращает связанный контекст OpenGL
    pub fn get_context(&self) -> &OpenGlContext<'native> {
        self.context
    }

    /// Возвращает связанный контекст OpenGL (изменяемую ссылку)
    pub fn get_context_mut(&mut self) -> &mut OpenGlContext<'native> {
        self.context
    }
}
impl Drop for PixelBoolParamGuard<'_, '_> {
    fn drop(&mut self) {
        if self.context.is_current() {
            self.context.get_pixel_storage_manager_mut().set_bool_param(
                self.group,
                self.param,
                self.previous,
            );
        } else {
            log::error!(
                "The pixel storage boolean param guard has been dropped outside of its OpenGL context"
            );
        }
    }
}

/// RAII-структура для временной (пока существует) установки целочисленного параметра
pub struct PixelIntParamGuard<'guard, 'native> {
    /// Связанный контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Группа параметров
    group: PixelStorageParamsGroup,
    /// Параметр
    param: PixelStorageIntParam,
    /// Предыдущее значение
    previous: u32,
}
impl<'guard, 'native> PixelIntParamGuard<'guard, 'native> {
    /// Создаёт RAII-структуру для установки целочисленного параметра хранения пикселей
    pub(in crate::opengl) fn try_new(
        context: &'guard mut OpenGlContext<'native>,
        group: PixelStorageParamsGroup,
        param: PixelStorageIntParam,
        next: u32,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        let storage = context.get_pixel_storage_manager_mut();
        let previous = storage.get_int_param(group, param);
        storage.set_int_param(group, param, next);

        Ok(Self {
            context,
            group,
            param,
            previous,
        })
    }

    /// Возвращает связанный контекст OpenGL
    pub fn get_context(&self) -> &OpenGlContext<'native> {
        self.context
    }

    /// Возвращает связанный контекст OpenGL (изменяемую ссылку)
    pub fn get_context_mut(&mut self) -> &mut OpenGlContext<'native> {
        self.context
    }
}
impl Drop for PixelIntParamGuard<'_, '_> {
    fn drop(&mut self) {
        if self.context.is_current() {
            self.context.get_pixel_storage_manager_mut().set_int_param(
                self.group,
                self.param,
                self.previous,
            );
        } else {
            log::error!(
                "The pixel storage integer param guard has been dropped outside of its OpenGL context"
            )
        }
    }
}
