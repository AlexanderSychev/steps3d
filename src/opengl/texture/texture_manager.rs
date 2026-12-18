//! Менеджер текстур
//!
//! Кэш корректен, пока изменение привязок выполняется через [`TextureManager`], а удаление
//! зарегистрированной текстуры — через `OpenGlContext::delete_texture`. Не вызывайте
//! `glBindTexture` напрямую для текстур, которыми управляет контекст.

use super::super::context::OpenGlContext;
use super::super::limits::Limits;
use super::target::{TextureTarget, TextureUnit};
use simple_error::{SimpleError, SimpleResult, bail};
use std::collections::HashMap;
use std::num::NonZeroU32;
use strum::IntoEnumIterator;

/// Менеджер кэширует активный текстурный слот и привязки текстур.
///
/// Изменение привязок должно проходить через этот менеджер, иначе его кэш перестанет
/// соответствовать состоянию OpenGL. Удаление зарегистрированной текстуры должно проходить
/// через `OpenGlContext::delete_texture`.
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
        let active_unit_raw = u32::try_from(active_unit_raw).map_err(SimpleError::from)?;
        let active_unit = active_unit_raw.checked_sub(gl::TEXTURE0).unwrap_or(0);

        let mut bindings = HashMap::new();

        for unit_idx in 0..max_units {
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
    pub(in crate::opengl) fn set_active_unit(&mut self, unit: TextureUnit) -> SimpleResult<u32> {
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
    pub(in crate::opengl) fn bind_texture(
        &mut self,
        unit: TextureUnit,
        target: TextureTarget,
        texture_id: Option<NonZeroU32>,
    ) -> SimpleResult<(u32, Option<NonZeroU32>)> {
        let prev_unit = self.set_active_unit(unit)?;
        let unit_idx = unit.index();

        let (prev_texture, should_bind) = self.update_binding_cache(unit_idx, target, texture_id);
        if should_bind {
            unsafe {
                gl::BindTexture(target as u32, texture_id.map_or(0, NonZeroU32::get));
            }
        }

        Ok((prev_unit, prev_texture))
    }

    /// Обновить запись кэша и сообщить, требуется ли менять состояние OpenGL.
    fn update_binding_cache(
        &mut self,
        unit_idx: u32,
        target: TextureTarget,
        texture_id: Option<NonZeroU32>,
    ) -> (Option<NonZeroU32>, bool) {
        let key = (unit_idx, target);
        let cached = self.bindings.get(&key).copied();
        let previous = cached.flatten();
        let should_bind = cached != Some(texture_id);

        if should_bind {
            self.bindings.insert(key, texture_id);
        }

        (previous, should_bind)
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

/// Защитник для привязки текстуры
pub struct TextureBindingGuard<'guard, 'native> {
    /// Связанный контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Назначение текстуры
    target: TextureTarget,
    /// Предыдущий идентификатор привязанной текстуры (может быть 0)
    previous_id: Option<NonZeroU32>,
    /// Предыдущий слот текстуры
    previous_active_unit: u32,
    /// Следующий идентификатор привязанной текстуры
    next_id: NonZeroU32,
    /// Следующий слот текстуры
    binding_unit: TextureUnit,
}

impl<'guard, 'native> TextureBindingGuard<'guard, 'native> {
    pub(in crate::opengl) fn try_new(
        context: &'guard mut OpenGlContext<'native>,
        target: TextureTarget,
        next_id: NonZeroU32,
        next_unit: TextureUnit,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        let (previous_active_unit, previous_id) =
            context
                .get_texture_manager_mut()
                .bind_texture(next_unit, target, Some(next_id))?;

        Ok(Self {
            target,
            context,
            previous_id: previous_id,
            previous_active_unit,
            next_id,
            binding_unit: next_unit,
        })
    }

    pub fn get_context(&self) -> &OpenGlContext<'native> {
        self.context
    }

    pub fn get_context_mut(&mut self) -> &mut OpenGlContext<'native> {
        self.context
    }
}
impl Drop for TextureBindingGuard<'_, '_> {
    fn drop(&mut self) {
        if !self.context.is_current() {
            log::error!("Texture binding dropped out of its OpenGL context");
            return;
        }

        let manager = self.context.get_texture_manager_mut();
        if self.previous_id != Some(self.next_id) {
            let _ = manager.bind_texture(self.binding_unit, self.target, self.previous_id);
        }
        if let Some(prev_unit) = TextureUnit::from_index(self.previous_active_unit) {
            let _ = manager.set_active_unit(prev_unit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::target::{TextureTarget, TextureUnit};
    use super::TextureManager;
    use std::collections::HashMap;
    use std::num::NonZeroU32;

    fn manager(active_unit: u32, max_units: u32) -> TextureManager {
        TextureManager {
            active_unit,
            max_units,
            bindings: HashMap::new(),
        }
    }

    #[test]
    fn active_unit_accepts_index_above_31_within_gpu_limit() {
        let mut manager = manager(32, 192);
        let unit = TextureUnit::from_index(32).expect("unit index should be representable");

        assert_eq!(manager.set_active_unit(unit).unwrap(), 32);
    }

    #[test]
    fn active_unit_rejects_index_at_gpu_limit() {
        let mut manager = manager(0, 192);
        let unit = TextureUnit::from_index(192).expect("unit index should be representable");

        assert!(manager.set_active_unit(unit).is_err());
    }

    #[test]
    fn binding_cache_returns_previous_value_and_only_reports_changes() {
        let mut manager = manager(0, 192);
        let target = TextureTarget::Texture2d;
        let first = NonZeroU32::new(7).unwrap();
        let second = NonZeroU32::new(11).unwrap();

        assert_eq!(
            manager.update_binding_cache(0, target, Some(first)),
            (None, true)
        );
        assert_eq!(
            manager.update_binding_cache(0, target, Some(first)),
            (Some(first), false)
        );
        assert_eq!(
            manager.update_binding_cache(0, target, Some(second)),
            (Some(first), true)
        );
        assert_eq!(
            manager.update_binding_cache(0, target, None),
            (Some(second), true)
        );
        assert_eq!(manager.update_binding_cache(0, target, None), (None, false));
    }

    #[test]
    fn binding_cache_binds_when_the_entry_is_unknown() {
        let mut manager = manager(0, 192);

        assert_eq!(
            manager.update_binding_cache(0, TextureTarget::Texture2d, None),
            (None, true)
        );
        assert_eq!(
            manager.bindings.get(&(0, TextureTarget::Texture2d)),
            Some(&None)
        );
    }

    #[test]
    fn deleting_texture_clears_all_matching_cached_bindings() {
        let mut manager = manager(0, 192);
        let deleted = NonZeroU32::new(7).unwrap();
        let retained = NonZeroU32::new(11).unwrap();
        manager
            .bindings
            .insert((0, TextureTarget::Texture2d), Some(deleted));
        manager
            .bindings
            .insert((1, TextureTarget::Texture2d), Some(deleted));
        manager
            .bindings
            .insert((0, TextureTarget::TextureCubeMap), Some(retained));
        manager.bindings.insert((2, TextureTarget::Texture2d), None);

        manager.on_texture_deleted(deleted);

        assert_eq!(
            manager.bindings.get(&(0, TextureTarget::Texture2d)),
            Some(&None)
        );
        assert_eq!(
            manager.bindings.get(&(1, TextureTarget::Texture2d)),
            Some(&None)
        );
        assert_eq!(
            manager.bindings.get(&(0, TextureTarget::TextureCubeMap)),
            Some(&Some(retained))
        );
        assert_eq!(
            manager.bindings.get(&(2, TextureTarget::Texture2d)),
            Some(&None)
        );
    }
}
