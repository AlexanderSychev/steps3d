//! Утилиты для Lua-скриптов
use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use mlua::{Lua, Result as LuaResult, Table, UserData, UserDataFields, UserDataMethods};
use std::sync::Arc;

/// Создаёт таблицу с функциями логирования для Lua-скриптов
pub fn create_logger(lua: &Lua) -> LuaResult<Table> {
    let logger = lua.create_table()?;

    logger.set(
        "debug",
        lua.create_function(|_, msg: String| {
            log::debug!("[LUAU] {}", msg);
            Ok(())
        })?,
    )?;
    logger.set(
        "error",
        lua.create_function(|_, msg: String| {
            log::error!("[LUAU] {}", msg);
            Ok(())
        })?,
    )?;
    logger.set(
        "info",
        lua.create_function(|_, msg: String| {
            log::info!("[LUAU] {}", msg);
            Ok(())
        })?,
    )?;
    logger.set(
        "trace",
        lua.create_function(|_, msg: String| {
            log::trace!("[LUAU] {}", msg);
            Ok(())
        })?,
    )?;
    logger.set(
        "warn",
        lua.create_function(|_, msg: String| {
            log::warn!("[LUAU] {}", msg);
            Ok(())
        })?,
    )?;

    Ok(logger)
}

/// Кольцевой счетчик (обычно, нужен для подсчета кадров)
#[derive(Debug, CopyGetters)]
pub struct LuaRingCounter {
    /// Текущее значение
    #[getset(get_copy = "pub with_prefix")]
    current: u64,
    /// Максимальное значение
    #[getset(get_copy = "pub with_prefix")]
    max: u64,
}
impl LuaRingCounter {
    pub fn new(maybe_max: Option<u64>) -> Self {
        let max = maybe_max.unwrap_or(u64::MAX);
        Self { current: 0, max }
    }

    /// Увеличивает счетчик на 1, сбрасывая его при достижении максимума
    pub fn increment(&mut self) {
        if self.current == self.max {
            self.current = 0;
        } else {
            self.current += 1;
        }
    }
}
impl LuaStaticMethods for LuaRingCounter {
    fn create_static_methods(
        lua: &Lua,
        _state: SharedLuaApplicationState,
        _renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let counter_table = lua.create_table()?;
        counter_table.set(
            "new",
            lua.create_function(|_, maybe_max: Option<u64>| Ok(LuaRingCounter::new(maybe_max)))?,
        )?;
        Ok(counter_table)
    }
}
impl UserData for LuaRingCounter {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("current", |_, this| Ok(this.current));
        fields.add_field_method_get("max", |_, this| Ok(this.max));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("increment", |_, this, ()| {
            this.increment();
            Ok(())
        });
    }
}
