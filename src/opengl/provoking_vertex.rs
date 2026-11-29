//! Провоцирующая вершина

use super::typings::impl_gl_enum_traits;
use simple_error::{SimpleResult, simple_error};
use strum::FromRepr;

/// Тип используемой провоцирующей вершины
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum ProvokingVertexConvention {
    /// Первая вершина
    FirstVertex = gl::FIRST_VERTEX_CONVENTION,
    /// Последняя вершина (значение по-умолчанию согласно конвенциям OpenGL)
    #[default]
    LastVertex = gl::LAST_VERTEX_CONVENTION,
}
impl_gl_enum_traits!(ProvokingVertexConvention);

/// Менеджер состояния провоцирующей вершины с кэшированием
#[derive(Debug, Default)]
pub struct ProvokingVertexManager {
    /// Закэшированный тип провоцирующей вершины
    convention: ProvokingVertexConvention,
}
impl ProvokingVertexManager {
    /// Считатать текущее состояния провоцирующей вершины из активного контекста OpenGL
    pub(in crate::opengl) fn try_from_current_context() -> SimpleResult<Self> {
        // Запрашиваем значение у GPU
        let mut convention_raw = 0;
        unsafe {
            gl::GetIntegerv(gl::PROVOKING_VERTEX, &mut convention_raw);
        }

        let convention = match u32::try_from(convention_raw) {
            Ok(convention) => ProvokingVertexConvention::try_from(convention),
            Err(err) => Err(simple_error!(err.to_string())),
        }?;

        Ok(Self { convention })
    }

    /// Получить текущую провоцирующую вершину
    pub fn get_convention(&self) -> ProvokingVertexConvention {
        self.convention
    }

    /// Установить провоцирующую вершину
    pub fn set_convention(&mut self, convention: ProvokingVertexConvention) {
        // Если вершина не поменялась, то прерываем операцию, чтобы не обращаться к GPU
        if self.convention == convention {
            return;
        }

        // Сначала обращаемся к GPU, а потом обновляем кэш
        unsafe {
            gl::ProvokingVertex(convention as u32);
        }
        self.convention = convention;
    }
}
