use getset::CopyGetters;

/// Менеджер смещения полигонов
#[derive(Debug, CopyGetters)]
pub struct PolygonOffsetManager {
    /// Коэффициент смещения
    #[getset(get_copy = "pub with_prefix")]
    factor: f32,
    /// Масштаб смещения
    #[getset(get_copy = "pub with_prefix")]
    units: f32,
}
impl PolygonOffsetManager {
    /// Создаёт менеджер смещения полигонов, читая текущие параметры из OpenGL
    pub (in crate::opengl) fn from_context() -> Self {
        let mut factor: f32 = 0.0;
        let mut units: f32 = 0.0;
        unsafe {
            gl::GetFloatv(gl::POLYGON_OFFSET_FACTOR, &mut factor);
            gl::GetFloatv(gl::POLYGON_OFFSET_UNITS, &mut units);
        }

        Self { factor, units }
    }

    /// Устанавливает коэффициент смещения полигонов
    pub fn set_factor(&mut self, factor: f32) {
        self.set_values(factor, self.units);
    }

    /// Устанавливает масштаб смещения полигонов
    pub fn set_units(&mut self, units: f32) {
        self.set_values(self.factor, units);
    }

    /// Устанавливает коэффициент и масштаб смещения полигонов
    pub fn set_values(&mut self, factor: f32, units: f32) {
        if factor != self.factor || units != self.units {
            self.factor = factor;
            self.units = units;
            self.apply();
        }
    }

    /// Применяет текущие параметры смещения полигонов в OpenGL
    fn apply(&self) {
        unsafe {
            gl::PolygonOffset(self.factor, self.units);
        }
    }
}
