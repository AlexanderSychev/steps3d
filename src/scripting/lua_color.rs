//! Интеграция цвета в Luau-скрипты

use mlua::{FromLua, UserData, Value};
use palette::Srgba;

/// Luau-обёртка над цветом
#[derive(Debug, Clone, Copy)]
pub struct LuaColor(Srgba<u8>);
impl LuaColor {
    /// Создать цвет из компонент
    pub fn new(red: u8, green: u8, blue: u8, maybe_alpha: Option<u8>) -> Self {
        Self(Srgba::new(red, green, blue, maybe_alpha.unwrap_or(255)))
    }
}
// Взаимная конверсия с изначальным цветом
impl From<Srgba<u8>> for LuaColor {
    fn from(value: Srgba<u8>) -> Self {
        Self(value)
    }
}
impl From<LuaColor> for Srgba<u8> {
    fn from(value: LuaColor) -> Self {
        value.0
    }
}
impl UserData for LuaColor {
    fn add_fields<F: mlua::prelude::LuaUserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("red", |_, this| Ok(this.0.red));
        fields.add_field_method_set("red", |_, this, value: u8| {
            this.0.red = value;
            Ok(())
        });

        fields.add_field_method_get("green", |_, this| Ok(this.0.green));
        fields.add_field_method_set("green", |_, this, value: u8| {
            this.0.green = value;
            Ok(())
        });

        fields.add_field_method_get("blue", |_, this| Ok(this.0.blue));
        fields.add_field_method_set("blue", |_, this, value: u8| {
            this.0.blue = value;
            Ok(())
        });

        fields.add_field_method_get("alpha", |_, this| Ok(this.0.alpha));
        fields.add_field_method_set("alpha", |_, this, value: u8| {
            this.0.alpha = value;
            Ok(())
        });
    }

    // TODO: Выяснить как сделать строковое представление
    // fn add_methods<M: mlua::prelude::LuaUserDataMethods<Self>>(methods: &mut M) {
    //     methods.add_meta_function("__string", |_, this| {
    //         Ok(format!(""))
    //     });
    // }
}
impl FromLua for LuaColor {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        match value {
            Value::UserData(ud) => Ok(*ud.borrow::<Self>()?),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaColor".to_string(),
                message: Some("expected LuaColor userdata".to_string()),
            }),
        }
    }
}
