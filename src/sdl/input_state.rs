use getset::CopyGetters;
use glam::IVec2;
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use std::collections::HashSet;

/// Состояние ввода
#[derive(Debug, Clone, CopyGetters)]
pub struct SdlInputState {
    /// Нажатые клавиши
    #[getset(skip)]
    pressed_keys: HashSet<Keycode>,
    /// Нажатые кнопки мыши
    #[getset(skip)]
    pressed_mouse_buttons: HashSet<MouseButton>,
    /// Абсолютная позиция курсора мыши
    #[getset(get_copy = "pub with_prefix")]
    mouse_position_absolute: IVec2,
    /// Относительная позиция курсора мыши
    #[getset(get_copy = "pub with_prefix")]
    mouse_position_relative: IVec2,
}
impl SdlInputState {
    /// Создать
    pub fn new() -> Self {
        Self {
            pressed_keys: HashSet::new(),
            pressed_mouse_buttons: HashSet::new(),
            mouse_position_absolute: IVec2::ZERO,
            mouse_position_relative: IVec2::ZERO,
        }
    }

    /// Проверить, нажата ли клавиша
    pub fn is_key_pressed(&self, key: Keycode) -> bool {
        self.pressed_keys.contains(&key)
    }

    /// Проверить, нажата ли кнопка мыши
    pub fn is_mouse_button_pressed(&self, key: MouseButton) -> bool {
        self.pressed_mouse_buttons.contains(&key)
    }

    /// Сбросить относительные дельты перед обработкой событий нового кадра
    pub fn begin_frame(&mut self) {
        self.mouse_position_relative = IVec2::ZERO;
    }

    /// Обновить состояние по событию SDL,
    pub fn refresh_by(&mut self, event: &Event) {
        match event {
            Event::KeyDown {
                keycode: Some(keycode),
                ..
            } => {
                self.pressed_keys.insert(*keycode);
            }
            Event::KeyUp {
                keycode: Some(keycode),
                ..
            } => {
                self.pressed_keys.remove(&keycode);
            }
            Event::MouseButtonDown { mouse_btn, .. } => {
                self.pressed_mouse_buttons.insert(*mouse_btn);
            }
            Event::MouseButtonUp { mouse_btn, .. } => {
                self.pressed_mouse_buttons.remove(&mouse_btn);
            }
            Event::MouseMotion {
                x, y, xrel, yrel, ..
            } => {
                self.mouse_position_absolute.x = *x;
                self.mouse_position_absolute.y = *y;
                self.mouse_position_relative.x += *xrel;
                self.mouse_position_relative.y += *yrel;
            }
            _ => (),
        }
    }

    /// Слить состояние кадра в общее состояние для Luau, накапливая дельту мыши
    pub fn sync_into(&self, target: &mut Self) {
        target.pressed_keys.clone_from(&self.pressed_keys);
        target
            .pressed_mouse_buttons
            .clone_from(&self.pressed_mouse_buttons);
        target.mouse_position_absolute = self.mouse_position_absolute;
        target.mouse_position_relative += self.mouse_position_relative;
    }

    /// Забрать накопленную дельту мыши и обнулить её (вызывается из Luau)
    pub fn consume_mouse_relative(&mut self) -> IVec2 {
        let delta = self.mouse_position_relative;
        self.mouse_position_relative = IVec2::ZERO;
        delta
    }
}
