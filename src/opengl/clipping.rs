//! Управление плоскостями отсечения

use super::limits::Limits;
use simple_error::{SimpleResult, bail};

/// Менеджер для управления плоскостями отсечения (gl_ClipDistance) с кэшированием
#[derive(Debug)]
pub struct ClipDistanceManager {
    /// Битовая маска активных плоскостей (бит i = включена ли плоскость i)
    active_mask: u32,
    /// Максимальное количество плоскостей, поддерживаемое GPU
    max_clip_distances: u32,
}
impl ClipDistanceManager {
    /// Создаёт менеджер, читая текущее состояние плоскостей отсечения из OpenGL
    pub fn from_current_context(limits: &Limits) -> Self {
        let max_clip_distances = limits.get_max_clip_distances();
        let mut active_mask = 0;

        // Читаем текущее состояние из OpenGL (по умолчанию все false, но так надёжнее)
        let check_limit = max_clip_distances.min(32);
        for i in 0..check_limit {
            let is_enabled = unsafe { gl::IsEnabled(gl::CLIP_DISTANCE0 + i) != 0 };
            if is_enabled {
                active_mask |= 1 << i;
            }
        }

        Self {
            active_mask,
            max_clip_distances,
        }
    }

    /// Проверяет, включена ли конкретная плоскость
    #[inline]
    pub fn is_enabled(&self, index: u32) -> bool {
        if index >= self.max_clip_distances || index >= 32 {
            return false;
        }
        (self.active_mask & (1 << index)) != 0
    }

    /// Включает или выключает плоскость по индексу с проверкой лимитов GPU и кэша
    pub fn set_enabled(&mut self, index: u32, enable: bool) -> SimpleResult<()> {
        if index >= self.max_clip_distances {
            bail!(
                "Clip distance index {} exceeds GPU limit ({})",
                index,
                self.max_clip_distances
            );
        }

        let bit = 1 << index;
        let currently_enabled = (self.active_mask & bit) != 0;

        // Если состояние не изменилось — не дёргаем драйвер OpenGL
        if currently_enabled == enable {
            return Ok(());
        }

        let gl_enum = gl::CLIP_DISTANCE0 + index;
        if enable {
            self.active_mask |= bit;
            unsafe { gl::Enable(gl_enum) };
        } else {
            self.active_mask &= !bit;
            unsafe { gl::Disable(gl_enum) };
        }

        Ok(())
    }

    /// Включает плоскость по индексу
    #[inline]
    pub fn enable(&mut self, index: u32) -> SimpleResult<()> {
        self.set_enabled(index, true)
    }

    /// Выключает плоскость по индексу
    #[inline]
    pub fn disable(&mut self, index: u32) -> SimpleResult<()> {
        self.set_enabled(index, false)
    }

    /// Удобный хелпер: включить первые `count` плоскостей (0..count), а остальные выключить
    pub fn set_active_count(&mut self, count: u32) -> SimpleResult<()> {
        if count > self.max_clip_distances {
            bail!(
                "Requested {} clip distances, but GPU supports max {}",
                count,
                self.max_clip_distances
            );
        }

        for i in 0..self.max_clip_distances.min(32) {
            self.set_enabled(i, i < count)?;
        }

        Ok(())
    }
}
