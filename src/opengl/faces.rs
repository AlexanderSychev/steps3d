//! Управление отсечением граней

use super::capability::{Capability, CapabilityManager};
use super::typings::impl_gl_enum_traits;
use getset::CopyGetters;
use simple_error::{SimpleResult, simple_error};
use strum::FromRepr;

/// Направление лицевых граней
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum FrontFaceDirection {
    /// По часовой стрелке
    Clockwise = gl::CW,
    /// Против часовой стрелки (начальное значение согласно спецификации OpenGL)
    #[default]
    CounterClockwise = gl::CCW,
}

/// Режимы отсечения граней
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum CullFaceMode {
    /// Отсекать лицевые грани
    Front = gl::FRONT,
    /// Отсекать нелицевые грани (начальное значение согласно спецификации OpenGL)
    #[default]
    Back = gl::BACK,
    /// Отсекать все грани
    FrontAndBack = gl::FRONT_AND_BACK,
}

impl_gl_enum_traits!(FrontFaceDirection, CullFaceMode);

/// RAII-структура для временного изменения направления лицевых граней
pub struct FacesManagerTemporaryDirectionGuard<'manager> {
    manager: &'manager mut FacesManager,
    previous: FrontFaceDirection,
    next: FrontFaceDirection,
}
impl<'manager> FacesManagerTemporaryDirectionGuard<'manager> {
    fn new(manager: &'manager mut FacesManager, next: FrontFaceDirection) -> Self {
        let previous = manager.direction;
        if previous != next {
            manager.set_direction(next);
        }
        Self {
            manager,
            previous,
            next,
        }
    }
}
impl Drop for FacesManagerTemporaryDirectionGuard<'_> {
    fn drop(&mut self) {
        if self.next != self.previous {
            self.manager.set_direction(self.previous);
        }
    }
}

/// Менеджер настроек граней
#[derive(Debug, CopyGetters)]
pub struct FacesManager {
    /// Текущее направление лицевых граней
    #[getset(get_copy = "pub with_prefix")]
    direction: FrontFaceDirection,
    /// Текущий режим отсечения граней
    #[getset(get_copy = "pub with_prefix")]
    mode: CullFaceMode,
}
impl FacesManager {
    /// Считать текущие настройки граней из активного контекста OpenGL
    pub(in crate::opengl) fn try_from_current_context(
        capability_manager: &mut CapabilityManager,
    ) -> SimpleResult<Self> {
        // Надо обязательно включить, чтобы режим отсечения настраивался
        capability_manager.enable(Capability::CullFace);

        let mut direction_raw = 0;
        unsafe {
            gl::GetIntegerv(gl::FRONT_FACE, &mut direction_raw);
        }
        let direction = match u32::try_from(direction_raw) {
            Ok(direction) => FrontFaceDirection::try_from(direction),
            Err(err) => Err(simple_error!(err.to_string())),
        }?;

        let mut mode_raw = 0;
        unsafe {
            gl::GetIntegerv(gl::CULL_FACE_MODE, &mut mode_raw);
        }
        let mode = match u32::try_from(mode_raw) {
            Ok(mode) => CullFaceMode::try_from(mode),
            Err(err) => Err(simple_error!(err.to_string())),
        }?;

        Ok(Self { direction, mode })
    }

    /// Временно задать направление лицевых граней с автоматическим возвратом прежнего значения
    pub fn set_direction_temporary<'manager>(
        &'manager mut self,
        direction: FrontFaceDirection,
    ) -> FacesManagerTemporaryDirectionGuard<'manager> {
        FacesManagerTemporaryDirectionGuard::new(self, direction)
    }

    /// Задать текущее направление лицевых граней
    pub fn set_direction(&mut self, direction: FrontFaceDirection) {
        if self.direction != direction {
            self.direction = direction;
            unsafe {
                gl::FrontFace(self.direction as u32);
            }
        }
    }

    pub fn set_mode(&mut self, mode: CullFaceMode) {
        if self.mode != mode {
            self.mode = mode;
            unsafe {
                gl::CullFace(self.mode as u32);
            }
        }
    }
}
