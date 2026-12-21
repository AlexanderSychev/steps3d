//! Интеграция назначения текстуры в Luau-скрипты

use crate::graphics::TexturePurpose;
use mlua::{FromLua, Lua, MetaMethod, Result as LuaResult, Table, UserData, Value};
use strum::VariantArray;

/// Обертка над назначением текстуры для Luau-скриптов
#[derive(Debug, Clone, Copy)]
pub struct LuaTexturePurpose(TexturePurpose);
impl From<TexturePurpose> for LuaTexturePurpose {
    fn from(purpose: TexturePurpose) -> Self {
        Self(purpose)
    }
}
impl LuaTexturePurpose {
    fn as_str(&self) -> &'static str {
        match self.0 {
            TexturePurpose::Color => "Color",
            TexturePurpose::Ambient => "Ambient",
            TexturePurpose::Displacement => "Displacement",
            TexturePurpose::Normal => "Normal",
            TexturePurpose::Specular => "Specular",
            TexturePurpose::MetallicRoughness => "MetallicRoughness",
            TexturePurpose::SpecularColor => "SpecularColor",
        }
    }
}
impl From<LuaTexturePurpose> for TexturePurpose {
    fn from(value: LuaTexturePurpose) -> Self {
        value.0
    }
}
impl UserData for LuaTexturePurpose {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.as_str()));

        methods.add_meta_function(MetaMethod::Concat, |lua, (lhs, rhs): (Value, Value)| {
            // Функция-помощник: превращает LuaTexturePurpose или стандартный тип в строку
            let to_str = |val: Value| -> LuaResult<String> {
                if let Value::UserData(ud) = &val {
                    if let Ok(filter) = ud.borrow::<Self>() {
                        return Ok(filter.as_str().to_owned());
                    }
                }
                // Для строк, чисел и других типов с __tostring используем стандартный coerce
                Ok(lua
                    .coerce_string(val)?
                    .ok_or_else(|| mlua::Error::RuntimeError("cannot concatenate value".into()))?
                    .to_str()?
                    .to_owned())
            };

            Ok(format!("{}{}", to_str(lhs)?, to_str(rhs)?))
        });
    }
}
impl FromLua for LuaTexturePurpose {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(*ud.borrow::<Self>()?),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaTexturePurpose".to_string(),
                message: Some("expected LuaTexturePurpose userdata".to_string()),
            }),
        }
    }
}

/// Зарегистрировать глобальные значения назначения текстуры в Luau
pub(super) fn register_texture_purpose(lua: &Lua) -> LuaResult<Table> {
    let filter_type_subtable = lua.create_table()?;
    for variant in TexturePurpose::VARIANTS {
        let lua_value = LuaTexturePurpose::from(*variant);
        filter_type_subtable.set(lua_value.as_str(), lua_value)?;
    }
    Ok(filter_type_subtable)
}
