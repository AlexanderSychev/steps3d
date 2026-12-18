use image::imageops::FilterType;
use mlua::{FromLua, Lua, MetaMethod, Result as LuaResult, Table, UserData, Value};

/// Обертка над фильтром мипмаппинга для Luau-скриптов
#[derive(Debug, Clone, Copy)]
pub struct LuaMipmapFilter(FilterType);
impl From<FilterType> for LuaMipmapFilter {
    fn from(filter: FilterType) -> Self {
        Self(filter)
    }
}
impl LuaMipmapFilter {
    fn as_str(&self) -> &'static str {
        match self.0 {
            FilterType::Nearest => "Nearest",
            FilterType::Triangle => "Triangle",
            FilterType::CatmullRom => "CatmullRom",
            FilterType::Gaussian => "Gaussian",
            FilterType::Lanczos3 => "Lanczos3",
        }
    }
}
impl From<LuaMipmapFilter> for FilterType {
    fn from(value: LuaMipmapFilter) -> Self {
        value.0
    }
}
impl UserData for LuaMipmapFilter {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.as_str()));

        methods.add_meta_function(MetaMethod::Concat, |lua, (lhs, rhs): (Value, Value)| {
            // Функция-помощник: превращает LuaMipmapFilter или стандартный тип в строку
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
impl FromLua for LuaMipmapFilter {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(*ud.borrow::<Self>()?),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaMipmapFilter".to_string(),
                message: Some("expected LuaMipmapFilter userdata".to_string()),
            }),
        }
    }
}

/// Зарегистрировать глобальные значения фильтров мипмаппинга в Luau
pub(super) fn register_mipmap_filter(lua: &Lua) -> LuaResult<Table> {
    let filter_type_subtable = lua.create_table()?;
    filter_type_subtable.set("Nearest", LuaMipmapFilter::from(FilterType::Nearest))?;
    filter_type_subtable.set("Triangle", LuaMipmapFilter::from(FilterType::Triangle))?;
    filter_type_subtable.set("CatmullRom", LuaMipmapFilter::from(FilterType::CatmullRom))?;
    filter_type_subtable.set("Gaussian", LuaMipmapFilter::from(FilterType::Gaussian))?;
    filter_type_subtable.set("Lanczos3", LuaMipmapFilter::from(FilterType::Lanczos3))?;
    Ok(filter_type_subtable)
}
