//! Управление областью видимости OpenGL

use simple_error::{SimpleResult, simple_error};

/// Название ширины для сообщений об ошибках
const WIDTH_NAME: &str = "Width";

/// Название высоты для сообщений об ошибках
const HEIGHT_NAME: &str = "Height";

/// Управление областью видимости
pub struct ViewportManager {
    /// Смещение начала области просмотра по X относительно левого нижнего угла (в пикселях OpenGL)
    shift_x: i32,
    /// Смещение начала области просмотра по Y относительно левого нижнего угла (в пикселях OpenGL)
    shift_y: i32,
    /// Ширина в пикселях (хранится в `i32` для прямого использования в OpenGL)
    width: i32,
    /// Высота в пикселях (хранится в `i32` для прямого использования в OpenGL)
    height: i32,
}

impl ViewportManager {
    /// Считать текущее состояние области видимости из активного контекста OpenGL
    pub(in crate::opengl) fn from_current_context() -> Self {
        let mut rect = [0i32; 4];
        unsafe {
            gl::GetIntegerv(gl::VIEWPORT, rect.as_mut_ptr());
        }

        Self {
            shift_x: rect[0],
            shift_y: rect[1],
            width: rect[2],
            height: rect[3],
        }
    }

    /// Получить текущую ширину
    pub fn get_width(&self) -> u32 {
        self.width as u32
    }

    /// Изменить текущую ширину
    pub fn set_width(&mut self, width: u32) -> SimpleResult<()> {
        let width_signed = Self::validate_and_cast_size(width, WIDTH_NAME)?;
        if self.width != width_signed {
            self.width = width_signed;
            self.apply();
        }
        Ok(())
    }

    /// Получить текущую высоту
    pub fn get_height(&self) -> u32 {
        self.height as u32
    }

    /// Изменить текущую высоту
    pub fn set_height(&mut self, height: u32) -> SimpleResult<()> {
        let height_signed = Self::validate_and_cast_size(height, HEIGHT_NAME)?;
        if self.height != height_signed {
            self.height = height_signed;
            self.apply();
        }
        Ok(())
    }

    /// Изменить размеры области просмотра
    pub fn resize(&mut self, width: u32, height: u32) -> SimpleResult<()> {
        let width_signed = Self::validate_and_cast_size(width, WIDTH_NAME)?;
        let height_signed = Self::validate_and_cast_size(height, HEIGHT_NAME)?;

        if self.width != width_signed || self.height != height_signed {
            self.width = width_signed;
            self.height = height_signed;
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
        let width_signed = Self::validate_and_cast_size(width, WIDTH_NAME)?;
        let height_signed = Self::validate_and_cast_size(height, HEIGHT_NAME)?;

        if self.shift_x != shift_x
            || self.shift_y != shift_y
            || self.width != width_signed
            || self.height != height_signed
        {
            self.shift_x = shift_x;
            self.shift_y = shift_y;
            self.width = width_signed;
            self.height = height_signed;
            self.apply();
        }
        Ok(())
    }

    /// Получить смещение по X
    pub fn get_shift_x(&self) -> i32 {
        self.shift_x
    }

    /// Изменить смещение по X
    pub fn set_shift_x(&mut self, shift_x: i32) {
        if self.shift_x != shift_x {
            self.shift_x = shift_x;
            self.apply();
        }
    }

    /// Получить смещение по Y
    pub fn get_shift_y(&self) -> i32 {
        self.shift_y
    }

    /// Изменить смещение по Y
    pub fn set_shift_y(&mut self, shift_y: i32) {
        if self.shift_y != shift_y {
            self.shift_y = shift_y;
            self.apply();
        }
    }

    /// Провалидировать и привести размер к `i32` (допускает `0` для свернутых окон)
    fn validate_and_cast_size(value: u32, name: &'static str) -> SimpleResult<i32> {
        i32::try_from(value).map_err(|err| simple_error!("{} cannot fit into i32: {}", name, err))
    }

    /// Применить настройки области видимости в OpenGL
    fn apply(&self) {
        unsafe {
            gl::Viewport(self.shift_x, self.shift_y, self.width, self.height);
        }
    }
}
