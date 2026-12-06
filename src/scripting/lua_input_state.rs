//! Управление состоянием ввода в Luau-скриптах

use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use crate::opengl::RenderPipeline;
use mlua::{Error as LuaError, Lua, Result as LuaResult, Table};
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use std::sync::Arc;

/// Обертка для регистрации API ввода в Luau
pub struct LuaInput;

impl LuaInput {
    /// Таблица кодов клавиш (cranberry.input.KeyboardButton)
    fn bind_keycodes(lua: &Lua) -> LuaResult<Table> {
        let keys = lua.create_table()?;

        // Буквы
        let letters = [
            ("A", Keycode::A),
            ("B", Keycode::B),
            ("C", Keycode::C),
            ("D", Keycode::D),
            ("E", Keycode::E),
            ("F", Keycode::F),
            ("G", Keycode::G),
            ("H", Keycode::H),
            ("I", Keycode::I),
            ("J", Keycode::J),
            ("K", Keycode::K),
            ("L", Keycode::L),
            ("M", Keycode::M),
            ("N", Keycode::N),
            ("O", Keycode::O),
            ("P", Keycode::P),
            ("Q", Keycode::Q),
            ("R", Keycode::R),
            ("S", Keycode::S),
            ("T", Keycode::T),
            ("U", Keycode::U),
            ("V", Keycode::V),
            ("W", Keycode::W),
            ("X", Keycode::X),
            ("Y", Keycode::Y),
            ("Z", Keycode::Z),
        ];
        for (name, code) in letters {
            keys.set(name, code.into_i32())?;
        }

        // Цифры верхнего ряда
        let digits = [
            ("Num0", Keycode::Num0),
            ("Num1", Keycode::Num1),
            ("Num2", Keycode::Num2),
            ("Num3", Keycode::Num3),
            ("Num4", Keycode::Num4),
            ("Num5", Keycode::Num5),
            ("Num6", Keycode::Num6),
            ("Num7", Keycode::Num7),
            ("Num8", Keycode::Num8),
            ("Num9", Keycode::Num9),
        ];
        for (name, code) in digits {
            keys.set(name, code.into_i32())?;
        }

        // Управляющие клавиши и модификаторы
        let controls = [
            ("Escape", Keycode::Escape),
            ("Space", Keycode::Space),
            ("Return", Keycode::Return),
            ("Tab", Keycode::Tab),
            ("Backspace", Keycode::Backspace),
            ("LShift", Keycode::LShift),
            ("RShift", Keycode::RShift),
            ("LCtrl", Keycode::LCtrl),
            ("RCtrl", Keycode::RCtrl),
            ("LAlt", Keycode::LAlt),
            ("RAlt", Keycode::RAlt),
            ("Up", Keycode::Up),
            ("Down", Keycode::Down),
            ("Left", Keycode::Left),
            ("Right", Keycode::Right),
            ("F1", Keycode::F1),
            ("F2", Keycode::F2),
            ("F3", Keycode::F3),
            ("F4", Keycode::F4),
            ("F5", Keycode::F5),
            ("F6", Keycode::F6),
            ("F7", Keycode::F7),
            ("F8", Keycode::F8),
            ("F9", Keycode::F9),
            ("F10", Keycode::F10),
            ("F11", Keycode::F11),
            ("F12", Keycode::F12),
        ];
        for (name, code) in controls {
            keys.set(name, code.into_i32())?;
        }

        Ok(keys)
    }

    /// Таблица кнопок мыши (cranberry.input.MouseButton)
    fn bind_mouse_buttons(lua: &Lua) -> LuaResult<Table> {
        let buttons = lua.create_table()?;
        buttons.set("Left", MouseButton::Left as u8)?;
        buttons.set("Middle", MouseButton::Middle as u8)?;
        buttons.set("Right", MouseButton::Right as u8)?;
        buttons.set("X1", MouseButton::X1 as u8)?;
        buttons.set("X2", MouseButton::X2 as u8)?;
        Ok(buttons)
    }
}

impl LuaStaticMethods for LuaInput {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        _renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let input_table = lua.create_table()?;

        // cranberry.input.is_key_pressed(cranberry.input.KeyboardButton.W)
        {
            let state = Arc::clone(&state);
            input_table.set(
                "is_key_pressed",
                lua.create_function(move |_, raw_code: i32| {
                    let Some(keycode) = Keycode::from_i32(raw_code) else {
                        return Ok(false);
                    };
                    let app_state = state
                        .read()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                    Ok(app_state.get_input().is_key_pressed(keycode))
                })?,
            )?;
        }

        // cranberry.input.is_mouse_button_pressed(cranberry.input.MouseButton.Left)
        {
            let state = Arc::clone(&state);
            input_table.set(
                "is_mouse_button_pressed",
                lua.create_function(move |_, raw_btn: u8| {
                    let btn = MouseButton::from_ll(raw_btn);
                    let app_state = state
                        .read()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                    Ok(app_state.get_input().is_mouse_button_pressed(btn))
                })?,
            )?;
        }

        // cranberry.input.get_mouse_position() -> { x, y }
        {
            let state = Arc::clone(&state);
            input_table.set(
                "get_mouse_position",
                lua.create_function(move |lua, ()| {
                    let app_state = state
                        .read()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                    let pos = app_state.get_input().get_mouse_position_absolute();
                    let res = lua.create_table()?;
                    res.set("x", pos.x)?;
                    res.set("y", pos.y)?;
                    Ok(res)
                })?,
            )?;
        }

        // cranberry.input.consume_mouse_delta() -> { x, y }
        {
            let state = Arc::clone(&state);
            input_table.set(
                "consume_mouse_delta",
                lua.create_function(move |lua, ()| {
                    let mut app_state = state
                        .write()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                    let delta = app_state.get_input_mut().consume_mouse_relative();
                    let res = lua.create_table()?;
                    res.set("x", delta.x)?;
                    res.set("y", delta.y)?;
                    Ok(res)
                })?,
            )?;
        }

        input_table.set("KeyboardButton", Self::bind_keycodes(lua)?)?;

        input_table.set("MouseButton", Self::bind_mouse_buttons(lua)?)?;

        Ok(input_table)
    }
}
