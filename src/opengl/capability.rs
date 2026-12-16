//! Базовые состояния OpenGL ("Capabilities")

use super::typings::impl_gl_enum_traits;
use gl::{Disable, Enable};
use strum::{EnumCount, EnumIter, FromRepr, IntoEnumIterator, VariantArray};

/// Различные флаги состояний OpenGL, которые можно включить или выключить
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, EnumCount, EnumIter, VariantArray)]
#[repr(u32)]
pub enum Capability {
    Blend = gl::BLEND,
    ColorLogicOp = gl::COLOR_LOGIC_OP,
    /// Отсечение нелицевых граней
    CullFace = gl::CULL_FACE,
    /// Отладочные логи
    DebugOutput = gl::DEBUG_OUTPUT,
    /// Отладочные логи (синхронный вывод)
    DebugOutputSynchronous = gl::DEBUG_OUTPUT_SYNCHRONOUS,
    DepthClamp = gl::DEPTH_CLAMP,
    DepthTest = gl::DEPTH_TEST,
    Dither = gl::DITHER,
    FramebufferSrgb = gl::FRAMEBUFFER_SRGB,
    LineSmooth = gl::LINE_SMOOTH,
    Multisample = gl::MULTISAMPLE,
    PolygonOffsetFill = gl::POLYGON_OFFSET_FILL,
    PolygonOffsetLine = gl::POLYGON_OFFSET_LINE,
    PolygonOffsetPoint = gl::POLYGON_OFFSET_POINT,
    PolygonSmooth = gl::POLYGON_SMOOTH,
    PrimitiveRestart = gl::PRIMITIVE_RESTART,
    PrimitiveRestartFixedIndex = gl::PRIMITIVE_RESTART_FIXED_INDEX,
    RasterizerDiscard = gl::RASTERIZER_DISCARD,
    SampleAlphaToCoverage = gl::SAMPLE_ALPHA_TO_COVERAGE,
    SampleAlphaToOne = gl::SAMPLE_ALPHA_TO_ONE,
    SampleCoverage = gl::SAMPLE_COVERAGE,
    SampleShading = gl::SAMPLE_SHADING,
    SampleMask = gl::SAMPLE_MASK,
    ScissorTest = gl::SCISSOR_TEST,
    StencilTest = gl::STENCIL_TEST,
    TextureCubeMapSeamless = gl::TEXTURE_CUBE_MAP_SEAMLESS,
    ProgramPointSize = gl::PROGRAM_POINT_SIZE,
}
impl_gl_enum_traits!(Capability);

impl Capability {
    /// Получить индекс элемента перечисления (только для внутренних нужд)
    #[inline]
    fn get_value_index(self) -> usize {
        Self::VARIANTS.iter().position(|&cap| cap == self).unwrap()
    }
}

/// Менеджер для управления флагами состояний OpenGL с кэшированием
pub struct CapabilityManager {
    /// Флаги включенных возможностей OpenGL
    flags: [bool; Capability::COUNT],
}

impl CapabilityManager {
    pub fn new() -> Self {
        // Инициализируем массив значениями по умолчанию
        let mut flags = [false; Capability::COUNT];

        for cap in Capability::iter() {
            let index = cap.get_value_index();
            println!("index: {}", index);
            flags[index] = unsafe { gl::IsEnabled(cap as u32) != 0 }
        }

        Self { flags }
    }

    /// Проверяем флаг состояния
    pub fn is_capability_enabled(&self, cap: Capability) -> bool {
        self.flags[cap.get_value_index()]
    }

    /// Включить флаг состояния
    pub fn enable(&mut self, cap: Capability) {
        self.set_capability(cap, true);
    }

    /// Выключить флаг состояния
    pub fn disable(&mut self, cap: Capability) {
        self.set_capability(cap, false);
    }

    /// Безопасно переключает флаг состояни ТОЛЬКО если он реально изменился
    pub fn set_capability(&mut self, cap: Capability, enable: bool) {
        let index = cap.get_value_index();

        // Проверяем кэш на CPU. Если состояние уже совпадает — игнорируем вызов!
        if self.flags[index] == enable {
            return;
        }

        // Если не совпадает — обновляем кэш и отправляем ОДНУ команду "на запись" в GPU
        self.flags[index] = enable;
        if enable {
            unsafe { Enable(cap as u32) }
        } else {
            unsafe { Disable(cap as u32) }
        }
    }
}
