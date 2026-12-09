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

/// Специальная структура очередь, собирающая "откатывающие" функции и выполняющая их в обратном порядке при выходе из области видимости.
pub struct Rollbacker<'a> {
    queue: Vec<Box<dyn FnOnce() + 'a>>,
}
impl<'a> Rollbacker<'a> {
    /// Создать откатчик действий
    pub fn new() -> Self {
        Self { queue: vec![] }
    }

    /// Добавить действие в откатчик. Действия выполняются в обратном порядке добавления.
    pub fn add_step<F>(&mut self, cb: F)
    where
        F: FnOnce() + 'a,
    {
        self.queue.push(Box::new(cb));
    }

    /// Явно выполнить все действия и очистить откатчик
    pub fn rollback(&mut self) {
        for cb in self.queue.drain(..).rev() {
            cb();
        }
    }

    /// Очистить откатчик без выполнения действий.
    /// Вызывайте этот метод в конце области видимости, если ничего откатывать не нужно
    pub fn clear(&mut self) {
        self.queue.clear();
    }
}
impl Drop for Rollbacker<'_> {
    fn drop(&mut self) {
        self.rollback();
    }
}
