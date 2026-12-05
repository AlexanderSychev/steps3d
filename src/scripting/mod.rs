//! Интеграция LuaU-скриптов

mod lua_color;
mod lua_input_state;
mod lua_node;
mod lua_texture;

use lua_color::LuaColor;
use lua_node::*;
use lua_texture::LuaTexture;

use crate::graphics::{MipMappedTexture, Scene};
use crate::opengl::RenderPipeline;
use glam::Vec3;
use mlua::{Lua, Result as LuaResult};
use palette::LinSrgba;
use simple_error::{SimpleResult, simple_error};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::task::LocalSet;

use std::thread::JoinHandle;
use tokio::sync::watch;

/// Хэндл управления фоновым скриптовым движком
pub struct ScriptEngineHandle {
    shutdown_tx: watch::Sender<bool>,
    join_handle: Option<JoinHandle<()>>,
}
impl ScriptEngineHandle {
    /// Подать сигнал остановки и дождаться завершения фонового потока
    pub fn shutdown(mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}
impl Drop for ScriptEngineHandle {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

/// Запустить фоновый поток со скриптовым движком Luau и рантаймом Tokio
pub fn spawn_script_engine(
    scene: Arc<RwLock<Scene>>,
    renderer: Arc<RenderPipeline>,
    script_source: String,
) -> SimpleResult<ScriptEngineHandle> {
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    let join_handle = std::thread::Builder::new()
        .name("luau-tokio-worker".into())
        .spawn(move || {
            let rt = match Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(err) => {
                    log::error!("Failed to start Tokio runtime: {err}");
                    return;
                }
            };

            let local = LocalSet::new();
            local.block_on(&rt, async move {
                tokio::select! {
                    res = run_luau_vm(scene, renderer, &script_source) => {
                        if let Err(err) = res {
                            log::error!("Luau script error: {err}");
                        }
                    }
                    _ = shutdown_rx.changed() => {
                        log::info!("Luau script worker received shutdown signal");
                    }
                }
            });
        })
        .map_err(|err| simple_error!("Failed to spawn script thread: {err}"))?;

    Ok(ScriptEngineHandle {
        shutdown_tx,
        join_handle: Some(join_handle),
    })
}

async fn run_luau_vm(
    scene: Arc<RwLock<Scene>>,
    renderer: Arc<RenderPipeline>,
    script_source: &str,
) -> LuaResult<()> {
    use crate::graphics::{Material, Mesh};
    use palette::Srgba;

    let lua = Lua::new();
    let cranberry = lua.create_table()?;

    // 1. Асинхронная пауза (уступает управление Tokio)
    cranberry.set(
        "wait",
        lua.create_async_function(|_, seconds: f64| async move {
            tokio::time::sleep(Duration::from_secs_f64(seconds.max(0.0))).await;
            Ok(())
        })?,
    )?;

    // 2. Изменение фонового освещения
    let renderer_ambient = Arc::clone(&renderer);
    cranberry.set(
        "set_ambient_color",
        lua.create_function(move |_, color: LuaColor| {
            let color: LinSrgba<f32> = Srgba::<u8>::from(color).into_linear();
            renderer_ambient
                .set_ambient_color(Vec3::new(color.red, color.green, color.blue))
                .map_err(|e| mlua::Error::external(e.to_string()))
        })?,
    )?;

    // 3. Асинхронная загрузка текстуры
    let scene_tex = Arc::clone(&scene);
    let renderer_tex = Arc::clone(&renderer);
    cranberry.set(
        "load_texture",
        lua.create_async_function(move |_, path: String| {
            let scene = Arc::clone(&scene_tex);
            let renderer = Arc::clone(&renderer_tex);
            async move {
                let mip_tex = tokio::task::spawn_blocking(move || {
                    MipMappedTexture::try_from_file(&path, None)
                })
                .await
                .map_err(mlua::Error::external)?
                .map_err(|e| mlua::Error::external(e.to_string()))?;

                let tex_id = {
                    let mut scene_guard = scene
                        .write()
                        .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
                    let id = scene_guard.register_texture(mip_tex);
                    renderer
                        .sync_scene(&scene_guard)
                        .map_err(|e| mlua::Error::external(e.to_string()))?;
                    id
                };
                Ok(LuaTexture::new(tex_id, Arc::clone(&scene)))
            }
        })?,
    )?;

    // 4. Создание куба на сцене из Luau
    let scene_cube = Arc::clone(&scene);
    let renderer_cube = Arc::clone(&renderer);
    cranberry.set(
        "spawn_cube",
        lua.create_function(
            move |_, (texture, color): (Option<LuaTexture>, Option<LuaColor>)| {
                let mut scene_guard = scene_cube
                    .write()
                    .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;

                let base_color = color
                    .map(|color| Srgba::<u8>::from(color))
                    .unwrap_or(Srgba::new(255, 255, 255, 255));

                let material = Material {
                    diffuse_texture: texture.map(|t| t.get_id()),
                    base_color,
                    ..Default::default()
                };
                let mat_id = scene_guard.register_material(material);
                let mesh =
                    Mesh::try_new_cube(None).map_err(|e| mlua::Error::external(e.to_string()))?;
                let mesh_id = scene_guard.register_mesh(mesh);
                let node_id = scene_guard
                    .create_mesh_node(mesh_id, Some(mat_id))
                    .map_err(|e| mlua::Error::external(e.to_string()))?;

                renderer_cube
                    .sync_scene(&scene_guard)
                    .map_err(|e| mlua::Error::external(e.to_string()))?;

                Ok(LuaNode::new(node_id, Arc::clone(&scene_cube)))
            },
        )?,
    )?;

    let color_subtable = lua.create_table()?;
    color_subtable.set(
        "create",
        lua.create_function(
            |_, (red, gren, blue, maybe_alpha): (u8, u8, u8, Option<u8>)| {
                Ok(LuaColor::new(red, gren, blue, maybe_alpha))
            },
        )?,
    )?;
    cranberry.set("Color", color_subtable)?;

    // Регистрируем модуль и в globals, и в package.loaded (для работы require("cranberry"))
    // Регистрируем модуль в глобальной области видимости Luau
    lua.globals().set("cranberry", cranberry)?;

    lua.load(script_source).exec_async().await?;
    Ok(())
}
