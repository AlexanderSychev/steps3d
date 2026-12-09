//! Привязка (binding) объектов OpenGL к контексту

use super::context::OpenGlContext;
use simple_error::SimpleResult;

/// Трейт для типов объектов, которые можно привязать к контексту OpenGL
pub trait Bindable {
    /// Тип предыдущей привязки. Должно поддерживать сравнение и копирование.
    /// Обычно, это простой `u32`.
    type BindingValue: PartialEq + Copy;

    /// Получить предыщее привязанное значение
    fn get_previous_binding(context: &mut OpenGlContext) -> SimpleResult<Self::BindingValue>;
    /// Привязать объект с заданным значением привязки
    fn bind_value(context: &mut OpenGlContext, binding: Self::BindingValue) -> SimpleResult<()>;
    /// Получить значение привязки для экземпляра трейта
    fn get_binding_value(&self, context: &OpenGlContext) -> SimpleResult<Self::BindingValue>;
}

/// RAII-структура, реализующая в общем виде привязку объекта к контексту OpenGL.
/// При уничтожении структуры восстанавливается предыдущая привязка
pub struct CommonBindingGuard<'guard, 'native, T: Bindable> {
    /// Связанный контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Предыдущая привязка. При уничтожении guard-а она будет восстановлена.
    previous_binding: T::BindingValue,
    /// Следующая привязка. Будет активна на время существования guard'a
    next_binding: T::BindingValue,
    /// Маркер типа для параметра T
    _marker: std::marker::PhantomData<T>,
}
impl<'guard, 'native, T: Bindable> CommonBindingGuard<'guard, 'native, T> {
    /// Создать привязку объекта
    pub fn try_new(
        context: &'guard mut OpenGlContext<'native>,
        next_binding: T::BindingValue,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        let previous_binding = T::get_previous_binding(context)?;
        if next_binding != previous_binding {
            if let Err(bind_error) = T::bind_value(context, next_binding) {
                if let Err(rollback_error) = T::bind_value(context, previous_binding) {
                    log::error!("Binding failed: {bind_error}; rollback failed: {rollback_error}");
                }
                return Err(bind_error);
            }
        }

        Ok(Self {
            context,
            previous_binding,
            next_binding,
            _marker: std::marker::PhantomData,
        })
    }

    /// Получить связанный контекст OpenGL для чтения
    pub fn get_context(&self) -> &OpenGlContext<'native> {
        self.context
    }

    /// Получить связанный контекст OpenGL для записи
    pub fn get_context_mut(&mut self) -> &mut OpenGlContext<'native> {
        self.context
    }
}
impl<T: Bindable> Drop for CommonBindingGuard<'_, '_, T> {
    fn drop(&mut self) {
        if self.next_binding != self.previous_binding {
            let previous_binding = self.previous_binding;

            // Откатывать можно только в текущем контексте, иначе поведение станет непредсказуемым
            if self.context.is_current() {
                match T::bind_value(self.context, previous_binding) {
                    Ok(_) => log::debug!("OpenGL object binding successfully rolled back"),
                    Err(err) => {
                        log::error!("Failed to rollback OpenGL object: {}", err.to_string())
                    }
                }
            } else {
                log::error!("Cannot rollback OpenGL object binding out of it's context");
            }
        } else {
            log::debug!("OpenGL object binding rollback is not required")
        }
    }
}
