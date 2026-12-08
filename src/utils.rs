//! Различные вспомогательные функции и объекты

use std::time::Instant;

/// Таймер для измерения времени выполнения операций
#[derive(Debug)]
pub struct ExecutionTimer {
    /// Время начала измерения
    start: Instant,
    /// Имя операции
    name: String,
}
impl ExecutionTimer {
    /// Создаёт новый таймер с указанным именем операции
    pub fn new(name: &str) -> Self {
        Self {
            start: std::time::Instant::now(),
            name: String::from(name),
        }
    }

    /// Завершает измерение и выводит затраченное время в лог
    pub fn finish(&self) {
        let millis = self.start.elapsed().as_millis();
        log::info!("Operation \"{}\" finished at {} ms", self.name, millis);
    }
}
