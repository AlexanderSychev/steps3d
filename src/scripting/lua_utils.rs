//! Утилиты для Lua-скриптов
use super::lua_errors::simple_error_to_lua_error;
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use mlua::{Function, Lua, Result as LuaResult, Table, UserData, UserDataFields, UserDataMethods};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tokio::sync::watch;
use tokio::task::spawn_local;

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

    fn create_static_methods(lua: &Lua) -> LuaResult<Table> {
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

/// Создаёт таблицу с функциями логирования для Lua-скриптов
fn create_logger(lua: &Lua) -> LuaResult<Table> {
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

/// Создаёт таблицу с утилитами для Lua-скриптов
pub fn create_utils_table(
    lua: &Lua,
    renderer: Arc<RenderPipeline>,
    cancel_requested: Arc<AtomicBool>,
    frame_rx: watch::Receiver<f64>,
) -> LuaResult<Table> {
    let start_instant = Instant::now();

    let utils = lua.create_table()?;

    let await_gpu_ready_renderer = Arc::clone(&renderer);
    let cancel_for_frame = Arc::clone(&cancel_requested);
    utils.set(
        "wait_frame",
        lua.create_async_function(move |_, ()| {
            let mut rx = frame_rx.clone();
            let cancel = Arc::clone(&cancel_for_frame);
            async move {
                if cancel.load(Ordering::Acquire) {
                    return Err(mlua::Error::RuntimeError(
                        "Script execution cancelled".to_string(),
                    ));
                }

                // Ждём вызова frame_tx.send(dt) в main.rs
                rx.changed()
                    .await
                    .map_err(|_| mlua::Error::RuntimeError("Render loop closed".to_string()))?;

                // borrow_and_update() сбрасывает флаг изменения для этого клона Receiver
                let dt = *rx.borrow_and_update();
                Ok(dt)
            }
        })?,
    )?;
    utils.set(
        "spawn",
        lua.create_function(|_, func: Function| {
            spawn_local(async move {
                if let Err(err) = func.call_async::<()>(()).await {
                    log::error!("Luau spawned task error: {:?}", err);
                }
            });
            Ok(())
        })?,
    )?;
    utils.set(
        "await_gpu_ready",
        lua.create_async_function(move |_, ()| {
            let renderer = await_gpu_ready_renderer.clone();
            async move {
                renderer
                    .wait_core_initialized()
                    .await
                    .map_err(simple_error_to_lua_error)
            }
        })?,
    )?;
    utils.set("Logger", create_logger(&lua)?)?;
    utils.set("RingCounter", LuaRingCounter::create_static_methods(&lua)?)?;
    utils.set(
        "time",
        lua.create_function(move |_, ()| Ok(start_instant.elapsed().as_secs_f64()))?,
    )?;
    utils.set(
        "degrees_to_radians",
        lua.create_function(|_, degrees: f64| Ok(degrees.to_radians()))?,
    )?;
    utils.set(
        "radians_to_degrees",
        lua.create_function(|_, radians: f64| Ok(radians.to_degrees()))?,
    )?;

    Ok(utils)
}
