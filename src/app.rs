use std::time::Instant;
use crate::graphics::{Scene, NodeId};
use std::sync::{Arc, RwLock};
use getset::{Getters, MutGetters, CopyGetters};

/// Общее состояние приложения
#[derive(Getters, MutGetters, CopyGetters)]
pub struct ApplicationState {
    /// Сцена, к которой обращается приложение
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    scene: Scene,
    /// Активная камера, если она установлена
    #[getset(get_copy = "pub with_prefix")]
    active_camera: Option<NodeId>,
    /// Ширина области просмотра в пикселях
    #[getset(get_copy = "pub with_prefix")]
    viewport_width: u32,
    /// Высота области просмотра в пикселях
    #[getset(get_copy = "pub with_prefix")]
    viewport_height: u32,
}
impl ApplicationState {
    /// Создает новое состояние приложения с заданными размерами области просмотра
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            scene: Scene::default(),
            active_camera: None,
            viewport_width: width,
            viewport_height: height,
        }
    }
}

/// Общий тип для совместного доступа к состоянию приложения
pub type SharedApplicationState = Arc<RwLock<ApplicationState>>;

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
