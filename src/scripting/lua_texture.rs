//! Интеграция текстур в в Luau-скрипты

use crate::graphics::TextureId;
use mlua::{FromLua, Lua, Result as LuaResult, UserData, Value};

impl UserData for TextureId {}
impl FromLua for TextureId {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(*ud.borrow::<Self>()?),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "TextureId".to_string(),
                message: Some("expected TextureId userdata".to_string()),
            }),
        }
    }
}
