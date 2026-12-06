//! Ревизии графических ресурсов: счётчики изменений для кэширования и синхронизации.

/// Версия (ревизия) объекта
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Revision(u64);

// Взаимная конверсия с типом `u64`
impl From<u64> for Revision {
    fn from(value: u64) -> Self {
        Self(value)
    }
}
impl From<Revision> for u64 {
    fn from(value: Revision) -> Self {
        value.0
    }
}

/// Собственные методы
impl Revision {
    /// Создаёт новую ревизию с нулевым значением
    pub fn new() -> Self {
        Self(0)
    }

    /// "Поднять" версию объекта. Вызывайте метод при каждом изменении объекта.
    pub fn bump(&mut self) {
        self.0 = self.0.wrapping_add(1);
    }
}
