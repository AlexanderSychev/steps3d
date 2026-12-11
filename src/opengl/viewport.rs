//! Управление областью видимости OpenGL

use super::context::OpenGlContext;
use simple_error::{SimpleError, SimpleResult, simple_error};

/// Название ширины для сообщений об ошибках
const WIDTH_NAME: &str = "Width";

/// Название высоты для сообщений об ошибках
const HEIGHT_NAME: &str = "Height";

/// Прямоугольник области просмотра OpenGL
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewportRect {
    /// Смещение начала области просмотра по X относительно левого нижнего угла (в пикселях OpenGL)
    shift_x: i32,
    /// Смещение начала области просмотра по Y относительно левого нижнего угла (в пикселях OpenGL)
    shift_y: i32,
    /// Ширина в пикселях (хранится в `i32` для прямого использования в OpenGL)
    width: i32,
    /// Высота в пикселях (хранится в `i32` для прямого использования в OpenGL)
    height: i32,
}
impl ViewportRect {
    pub fn try_new(shift_x: i32, shift_y: i32, width: u32, height: u32) -> SimpleResult<Self> {
        let width = Self::validate_and_cast_size(width, WIDTH_NAME)?;
        let height = Self::validate_and_cast_size(height, HEIGHT_NAME)?;

        Ok(Self {
            shift_x,
            shift_y,
            width,
            height,
        })
    }

    /// Получить смещение по X
    pub fn get_shift_x(&self) -> i32 {
        self.shift_x
    }

    /// Изменить смещение по X
    pub fn set_shift_x(&mut self, value: i32) -> bool {
        if self.shift_x != value {
            self.shift_x = value;
            true
        } else {
            false
        }
    }

    /// Получить смещение по Y
    pub fn get_shift_y(&self) -> i32 {
        self.shift_y
    }

    /// Изменить смещение по Y
    pub fn set_shift_y(&mut self, value: i32) -> bool {
        if self.shift_y != value {
            self.shift_y = value;
            true
        } else {
            false
        }
    }

    /// Получить текущую ширину
    pub fn get_width(&self) -> u32 {
        self.width as u32
    }

    /// Изменить текущую ширину
    pub fn set_width(&mut self, value: u32) -> SimpleResult<bool> {
        let width = Self::validate_and_cast_size(value, WIDTH_NAME)?;
        if self.width != width {
            self.width = width;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Получить текущую высоту
    pub fn get_height(&self) -> u32 {
        self.height as u32
    }

    /// Изменить текущую высоту
    pub fn set_height(&mut self, value: u32) -> SimpleResult<bool> {
        let height = Self::validate_and_cast_size(value, HEIGHT_NAME)?;
        if self.height != height {
            self.height = height;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Изменить размеры области просмотра
    pub fn resize(&mut self, width: u32, height: u32) -> SimpleResult<bool> {
        let width = Self::validate_and_cast_size(width, WIDTH_NAME)?;
        let height = Self::validate_and_cast_size(height, HEIGHT_NAME)?;

        let mut has_changes = false;
        if self.width != width {
            self.width = width;
            has_changes = true;
        }
        if self.height != height {
            self.height = height;
            has_changes = true;
        }

        Ok(has_changes)
    }

    /// Провалидировать и привести размер к `i32` (допускает `0` для свернутых окон)
    fn validate_and_cast_size(value: u32, name: &'static str) -> SimpleResult<i32> {
        i32::try_from(value).map_err(|err| simple_error!("{} cannot fit into i32: {}", name, err))
    }
}
impl TryFrom<[i32; 4]> for ViewportRect {
    type Error = SimpleError;

    fn try_from(value: [i32; 4]) -> SimpleResult<Self> {
        let [shift_x, shift_y, width, height] = value;
        if width < 0 {
            return Err(simple_error!("Width cannot be negative: {}", width));
        }
        if height < 0 {
            return Err(simple_error!("Height cannot be negative: {}", height));
        }

        Ok(Self {
            shift_x,
            shift_y,
            width,
            height,
        })
    }
}

/// RAII-структура для сохранения и восстановления области просмотра
pub struct ViewportGuard<'context, 'native> {
    /// Связанный контекст OpenGL
    context: &'context mut OpenGlContext<'native>,
    /// Предыдущая область просмотра
    previous: ViewportRect,
}
impl<'context, 'native> ViewportGuard<'context, 'native> {
    /// Создать guard и применить новую область просмотра, если она отличается
    pub fn try_new(
        context: &'context mut OpenGlContext<'native>,
        next: ViewportRect,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        let manager = context.get_viewport_manager_mut();

        let previous = manager.rect;
        if previous != next {
            manager.rect = next;
            manager.apply();
        }

        Ok(Self { context, previous })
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
impl Drop for ViewportGuard<'_, '_> {
    fn drop(&mut self) {
        if self.context.is_current() {
            let manager = self.context.get_viewport_manager_mut();
            if self.previous != manager.rect {
                manager.rect = self.previous;
                manager.apply();
            }
        } else {
            log::error!("ViewportGuard dropped while OpenGL context is not current");
        }
    }
}

/// Управление областью просмотра
pub struct ViewportManager {
    /// Настройки области просмотра
    rect: ViewportRect,
}

impl ViewportManager {
    /// Считать текущее состояние области видимости из активного контекста OpenGL
    pub(in crate::opengl) fn try_from_current_context() -> SimpleResult<Self> {
        let mut rect = [0i32; 4];
        unsafe {
            gl::GetIntegerv(gl::VIEWPORT, rect.as_mut_ptr());
        }
        let rect = ViewportRect::try_from(rect)?;

        Ok(Self { rect })
    }

    /// Получить текущую ширину
    pub fn get_width(&self) -> u32 {
        self.rect.get_width()
    }

    /// Изменить текущую ширину
    pub fn set_width(&mut self, width: u32) -> SimpleResult<()> {
        if self.rect.set_width(width)? {
            self.apply();
        }
        Ok(())
    }

    /// Получить текущую высоту
    pub fn get_height(&self) -> u32 {
        self.rect.get_height()
    }

    /// Изменить текущую высоту
    pub fn set_height(&mut self, height: u32) -> SimpleResult<()> {
        if self.rect.set_height(height)? {
            self.apply();
        }
        Ok(())
    }

    /// Изменить размеры области просмотра
    pub fn resize(&mut self, width: u32, height: u32) -> SimpleResult<()> {
        if self.rect.resize(width, height)? {
            self.apply();
        }
        Ok(())
    }

    /// Установить позицию и размеры области просмотра за один вызов OpenGL
    pub fn set_viewport(
        &mut self,
        shift_x: i32,
        shift_y: i32,
        width: u32,
        height: u32,
    ) -> SimpleResult<()> {
        let rect = ViewportRect::try_new(shift_x, shift_y, width, height)?;
        if self.rect != rect {
            self.rect = rect;
            self.apply();
        }
        Ok(())
    }

    /// Получить смещение по X
    pub fn get_shift_x(&self) -> i32 {
        self.rect.get_shift_x()
    }

    /// Изменить смещение по X
    pub fn set_shift_x(&mut self, shift_x: i32) {
        if self.rect.set_shift_x(shift_x) {
            self.apply();
        }
    }

    /// Получить смещение по Y
    pub fn get_shift_y(&self) -> i32 {
        self.rect.get_shift_y()
    }

    /// Изменить смещение по Y
    pub fn set_shift_y(&mut self, shift_y: i32) {
        if self.rect.set_shift_y(shift_y) {
            self.apply();
        }
    }

    /// Применить настройки области видимости в OpenGL
    fn apply(&self) {
        unsafe {
            gl::Viewport(
                self.rect.shift_x,
                self.rect.shift_y,
                self.rect.width,
                self.rect.height,
            );
        }
    }
}
