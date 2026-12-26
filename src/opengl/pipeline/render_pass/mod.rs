//! Проход отрисовки: данные кадра, стадии и базовый интерфейс прохода
//!
//! Проход — единица отрисовки, которая владеет своими GPU-ресурсами (шейдерные
//! программы, буферы кадра) и выполняет работу в одной из стадий [`PassStage`].
//! Конвейер ([`super::RenderPipeline`]) отвечает за порядок проходов и за
//! подготовку главного буфера кадра на границах стадий.

mod base;
mod batch;
mod frame;
mod opaque;
mod reflection;
mod shadow;
mod skybox;

pub use base::*;
pub use frame::*;
pub use opaque::*;
pub use reflection::*;
pub use shadow::*;
pub use skybox::*;
