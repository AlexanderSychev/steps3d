//! Утилиты для обработки ошибок Lua-скриптов

use mlua::Error as LuaError;
use simple_error::SimpleError;

/// Преобразование `SimpleError` в `LuaError`
pub fn simple_error_to_lua_error(value: SimpleError) -> LuaError {
    LuaError::RuntimeError(value.to_string())
}

// /// Преобразование `LuaError` в `SimpleError`
// pub fn lua_error_to_simple_error(value: LuaError) -> SimpleError {
//     SimpleError::new(value.to_string())
// }
