//! Менеджер текстур

use super::super::limits::Limits;
use super::target::{TextureTarget, TextureUnit};
use simple_error::{SimpleResult, bail};
use std::collections::HashMap;
use std::num::NonZeroU32;
use strum::IntoEnumIterator;

/// Менеджер кэширует активный текстурный слот и привязки текстур,
/// - `set_active_unit` / `bind_texture` не делают лишних GL-вызовов, если состояние не меняется.
/// - `on_texture_deleted` очищает кэш при удалении текстуры.
pub struct TextureManager {
    /// Текущий активный текстурный слот (индекс 0..max_units)
    active_unit: u32,
    /// Максимальное количество комбинированных текстурных слотов GPU
    max_units: u32,
    /// Кэш привязанных текстур: (индекс слота, таргет) -> ID текстуры
    bindings: HashMap<(u32, TextureTarget), Option<NonZeroU32>>,
}
impl TextureManager {
    pub(in crate::opengl) fn try_from_current_context(limits: &Limits) -> SimpleResult<Self> {
        let max_units = limits.get_max_combined_texture_image_units();

        let mut active_unit_raw = 0;
        unsafe {
            gl::GetIntegerv(gl::ACTIVE_TEXTURE, &mut active_unit_raw);
        }
        let active_unit = (active_unit_raw as u32)
            .checked_sub(gl::TEXTURE0)
            .unwrap_or(0);

        let mut bindings = HashMap::new();

        // Опрашиваем начальное состояние только для разумного числа слотов (или лениво при первом обращении)
        let init_units = max_units.min(32);
        for unit_idx in 0..init_units {
            unsafe {
                gl::ActiveTexture(gl::TEXTURE0 + unit_idx as u32);
            }
            for target in TextureTarget::iter() {
                let mut bound_raw = 0;
                unsafe {
                    gl::GetIntegerv(target.to_binding(), &mut bound_raw);
                }
                let bound_id = u32::try_from(bound_raw).ok().and_then(NonZeroU32::new);
                bindings.insert((unit_idx, target), bound_id);
            }
        }

        // Возвращаем исходный активный юнит
        unsafe {
            gl::ActiveTexture(gl::TEXTURE0 + active_unit as u32);
        }

        Ok(Self {
            active_unit,
            max_units,
            bindings,
        })
    }

    /// Активировать текстурный слот только если он ещё не активен
    pub fn set_active_unit(&mut self, unit: TextureUnit) -> SimpleResult<u32> {
        let unit_idx = unit.index();
        if unit_idx >= self.max_units {
            bail!(
                "Texture unit {} exceeds GPU limit ({})",
                unit_idx,
                self.max_units
            );
        }

        let previous = self.active_unit;
        if previous != unit_idx {
            self.active_unit = unit_idx;
            unsafe {
                gl::ActiveTexture(unit.as_gl());
            }
        }
        Ok(previous)
    }

    /// Привязать текстуру к слоту и таргету, вернув предыдущий ID из кэша (без glGetIntegerv)
    pub fn bind_texture(
        &mut self,
        unit: TextureUnit,
        target: TextureTarget,
        texture_id: Option<NonZeroU32>,
    ) -> SimpleResult<(u32, Option<NonZeroU32>)> {
        let prev_unit = self.set_active_unit(unit)?;
        let unit_idx = unit.index();

        let prev_texture = self.bindings.get(&(unit_idx, target)).copied().flatten();
        if prev_texture != texture_id {
            self.bindings.insert((unit_idx, target), texture_id);
            unsafe {
                gl::BindTexture(target as u32, texture_id.map_or(0, NonZeroU32::get));
            }
        }

        Ok((prev_unit, prev_texture))
    }

    /// Сбросить привязку при удалении текстуры, чтобы в кэше не остался висячий ID
    pub(in crate::opengl) fn on_texture_deleted(&mut self, deleted_id: NonZeroU32) {
        for bound in self.bindings.values_mut() {
            if *bound == Some(deleted_id) {
                *bound = None;
            }
        }
    }
}
