//! Скриптовый движок на основе Luau с асинхронным рантаймом Tokio

use super::lua_camera::LuaCamera;
use super::lua_color::LuaColor;
use super::lua_light::LuaLight;
use super::lua_material::LuaMaterial;
use super::lua_node::LuaNode;
use super::lua_texture::LuaTexture;
use crate::graphics::{NodeId, Scene};
use crate::opengl::RenderPipeline;
use getset::{CopyGetters, Getters, MutGetters};
use glam::Vec3;
use mlua::{Lua, Result as LuaResult, Table};
use palette::LinSrgba;
use simple_error::{SimpleResult, simple_error};
use std::sync::{Arc, RwLock};
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::sync::watch;
use tokio::task::LocalSet;

/// Общее состояние приложения
#[derive(Debug, Getters, MutGetters, CopyGetters)]
pub struct LuaApplicationState {
    /// Сцена, к которой обращается приложение
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    scene: Scene,
    /// Активная камера, если она установлена
    #[getset(get_copy = "pub with_prefix")]
    active_camera: Option<NodeId>,
    /// Ширина области просмотра в пикселях
    #[getset(get_copy = "pub with_prefix")]
    viewport_width: u32,
    /// Высота области просмотра в пикселях
    #[getset(get_copy = "pub with_prefix")]
    viewport_height: u32,
}
impl LuaApplicationState {
    /// Создает новое состояние приложения с заданными размерами области просмотра
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            scene: Scene::default(),
            active_camera: None,
            viewport_width: width,
            viewport_height: height,
        }
    }

    /// Установить активную камеру
    pub fn set_active_camera(&mut self, camera_id: Option<NodeId>) {
        self.active_camera = camera_id;
    }

    /// Изменить размер облатси просмотра
    pub fn set_viewport_size(&mut self, width: u32, height: u32) {
        self.viewport_width = width;
        self.viewport_height = height;
    }
}

/// Общий тип для совместного доступа к состоянию приложения
pub type SharedLuaApplicationState = Arc<RwLock<LuaApplicationState>>;

/// Типаж для регистрации статических методов в глобальной таблице Luau
pub trait LuaStaticMethods {
    /// Создание таблицы статических методов
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table>;
}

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
    state: SharedLuaApplicationState,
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
                    res = run_luau_vm(state, renderer, &script_source) => {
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

/// Запускает Luau VM и выполняет скрипт с доступом к сцене и рендереру
async fn run_luau_vm(
    state: SharedLuaApplicationState,
    renderer: Arc<RenderPipeline>,
    script_source: &str,
) -> LuaResult<()> {
    use crate::graphics::Mesh;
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

    // 4. Создание куба на сцене из Luau
    let state_cube = Arc::clone(&state);
    let renderer_cube = Arc::clone(&renderer);
    cranberry.set(
        "spawn_cube",
        lua.create_function(move |_, material: Option<LuaMaterial>| {
            let mut state = state_cube
                .write()
                .map_err(|_| mlua::Error::RuntimeError("State lock poisoned".to_string()))?;

            let material_id = material.map(|item| item.get_id());
            let mesh =
                Mesh::try_new_cube(None).map_err(|e| mlua::Error::external(e.to_string()))?;
            let mesh_id = state.get_scene_mut().register_mesh(mesh);
            let node_id = state
                .get_scene_mut()
                .create_mesh_node(mesh_id, material_id)
                .map_err(|e| mlua::Error::external(e.to_string()))?;

            renderer_cube
                .sync_scene(state.get_scene())
                .map_err(|e| mlua::Error::external(e.to_string()))?;

            Ok(LuaNode::new(node_id, Arc::clone(&state_cube)))
        })?,
    )?;

    cranberry.set(
        "Light",
        LuaLight::create_static_methods(&lua, Arc::clone(&state), Arc::clone(&renderer))?,
    )?;
    cranberry.set(
        "Texture",
        LuaTexture::create_static_methods(&lua, Arc::clone(&state), Arc::clone(&renderer))?,
    )?;
    cranberry.set(
        "Material",
        LuaMaterial::create_static_methods(&lua, Arc::clone(&state), Arc::clone(&renderer))?,
    )?;
    cranberry.set(
        "Color",
        LuaColor::create_static_methods(&lua, Arc::clone(&state), Arc::clone(&renderer))?,
    )?;
    cranberry.set(
        "Camera",
        LuaCamera::create_static_methods(&lua, Arc::clone(&state), Arc::clone(&renderer))?,
    )?;

    // Регистрируем модуль и в globals, и в package.loaded (для работы require("cranberry"))
    // Регистрируем модуль в глобальной области видимости Luau
    lua.globals().set("cranberry", cranberry)?;

    lua.load(script_source).exec_async().await?;
    Ok(())
}
