//! Различные вспомогательные функции и объекты

use std::time::Instant;
use strum::{Display as StrumDisplay, VariantArray};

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

/// Функции плавного изменения значения с использованием выбранной кривой
#[derive(Debug, Clone, Copy, PartialEq, Eq, VariantArray, StrumDisplay)]
pub enum Easing {
    /// Линейная интерполяция
    Linear,
    /// Квадратичная кривая с ускорением
    QuadIn,
    /// Квадратичная кривая с замедлением
    QuadOut,
    /// Квадратичная кривая с ускорением и замедлением
    QuadInOut,
    /// Кубическая кривая с ускорением
    CubicIn,
    /// Кубическая кривая с замедлением
    CubicOut,
    /// Кубическая кривая с ускорением и замедлением
    CubicInOut,
    /// Синусоидальная кривая с ускорением
    SineInOut,
    /// Кривая с отскоком в конце
    BackOut,
}
impl Easing {
    /// Вычисляет значение плавной интерполяции для заданного прогресса `t`
    #[inline]
    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,

            Self::QuadIn => t * t,
            Self::QuadOut => 1.0 - (1.0 - t) * (1.0 - t),
            Self::QuadInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) * 0.5
                }
            }

            Self::CubicIn => t * t * t,
            Self::CubicOut => 1.0 - (1.0 - t).powi(3),
            Self::CubicInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
                }
            }

            Self::SineInOut => -((std::f32::consts::PI * t).cos() - 1.0) * 0.5,

            Self::BackOut => {
                const C1: f32 = 1.70158;
                const C3: f32 = C1 + 1.0;
                1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
            }
        }
    }
}
