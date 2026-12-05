use std::time::Instant;

/// Утилита для измерения времени между кадрами.
/// Может быть использована для ограничений анимации и скорости
#[derive(Debug, Clone, Copy)]
pub struct FrameDelta {
    /// Clock measurement instance
    clock: Instant,
    /// Computed time delta in seconds
    delta_time: f32,
    /// Last
    last_frame: f32,
}

impl FrameDelta {
    /// Compute next time difference. This method must be called at the end of game tick.
    pub fn tick(&mut self) {
        let current_frame = self.clock.elapsed().as_secs_f32();
        self.delta_time = current_frame - self.last_frame;
        self.last_frame = current_frame;
    }

    /// Returns current time difference
    pub fn get_delta(&self) -> f32 {
        self.delta_time
    }
}

impl Default for FrameDelta {
    fn default() -> Self {
        Self {
            delta_time: 0.0,
            last_frame: 0.0,
            clock: Instant::now(),
        }
    }
}
