//! Интеграция физического движка

use mlua::{Error as LuaError, Lua, Result as LuaResult, Table as LuaTable};
use rapier3d::{math::Vec3, pipeline::PhysicsWorld};
use std::sync::{Arc, RwLock};

/// Создает таблицу с утилитами физического движка
pub fn create_physics_table(
    lua: &Lua,
    physics_world: Arc<RwLock<PhysicsWorld>>,
) -> LuaResult<LuaTable> {
    let result = lua.create_table()?;

    {
        let physics_world = Arc::clone(&physics_world);
        result.set(
            "set_gravity",
            lua.create_function(move |_, (x, y, z): (f32, f32, f32)| {
                let mut write = physics_world
                    .write()
                    .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                write.gravity = Vec3::new(x, y, z);

                Ok(())
            })?,
        )?;
    }

    {
        let physics_world = Arc::clone(&physics_world);
        result.set(
            "update_state",
            lua.create_function(move |_, ()| {
                let mut write = physics_world
                    .write()
                    .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                write.step();

                Ok(())
            })?,
        )?;
    }

    result.set_readonly(true);

    Ok(result)
}
