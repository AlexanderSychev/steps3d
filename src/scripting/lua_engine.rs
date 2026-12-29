//! Скриптовый движок на основе Luau с асинхронным рантаймом Tokio

use super::lua_camera::LuaCamera;
use super::lua_color::LuaColor;
use super::lua_cubemap::LuaCubemap;
use super::lua_errors::simple_error_to_lua_error;
use super::lua_input_state::LuaInput;
use super::lua_light::LuaLight;
use super::lua_material::LuaMaterial;
use super::lua_mesh::LuaMesh;
use super::lua_mipmap_filter::register_mipmap_filter;
use super::lua_physics::create_physics_table;
use super::lua_pivot::LuaPivot;
use super::lua_texture::LuaTexture;
use super::lua_texture_purpose::register_texture_purpose;
use super::lua_utils::{ScriptTaskGroup, create_utils_table};
use crate::graphics::{NodeId, Scene, SharedScene};
use crate::opengl::RenderPipeline;
use crate::sdl::SdlInputState;
use getset::{CopyGetters, Getters, MutGetters};
use glam::Vec3;
use mlua::{Lua, Result as LuaResult, Table, VmState};
use palette::LinSrgba;
use rapier3d::pipeline::PhysicsWorld;
use simple_error::{SimpleResult, simple_error};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, RwLock};
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::{
    runtime::Builder,
    sync::{oneshot, watch},
    task::LocalSet,
};

const MAX_SCRIPT_WAIT_SECONDS: f64 = 60.0;

/// Общее состояние приложения
#[derive(Debug, Getters, MutGetters, CopyGetters)]
pub struct LuaApplicationState {
    /// Сцена, к которой обращается приложение
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    scene: SharedScene,
    /// Активная камера, если она установлена
    #[getset(get_copy = "pub with_prefix")]
    active_camera: Option<NodeId>,
    /// Ширина области просмотра в пикселях
    #[getset(get_copy = "pub with_prefix")]
    viewport_width: u32,
    /// Высота области просмотра в пикселях
    #[getset(get_copy = "pub with_prefix")]
    viewport_height: u32,
    /// Снимок состояния ввода с SDL
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    input: SdlInputState,
    /// Флаг выхода
    #[getset(get_copy = "pub with_prefix")]
    should_quit: bool,
}
impl LuaApplicationState {
    /// Создает новое состояние приложения с заданными размерами области просмотра
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            scene: Arc::new(RwLock::new(Scene::default())),
            active_camera: None,
            viewport_width: width,
            viewport_height: height,
            input: SdlInputState::new(),
            should_quit: false,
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

    /// Запросить завершение приложения
    pub fn request_quit(&mut self) {
        self.should_quit = true;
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

/// Итог выполнения скриптового движка
#[derive(Debug)]
pub enum ScriptExit {
    /// Скрипт завершился без ошибки; приложение может продолжить отображать сцену
    Finished,
    /// Скрипт завершился с ошибкой или worker остановился неожиданно
    Failed(String),
    /// Выполнение скрипта отменено при завершении приложения
    Stopped,
}

/// Хэндл управления фоновым скриптовым движком
pub struct ScriptEngineHandle {
    shutdown_tx: watch::Sender<bool>,
    cancel_requested: Arc<AtomicBool>,
    exit_rx: Receiver<ScriptExit>,
    join_handle: Option<JoinHandle<()>>,
}
impl ScriptEngineHandle {
    /// Неблокирующая проверка итогового результата worker.
    /// Закрытие канала без результата означает неожиданное завершение потока.
    pub fn try_get_exit(&self) -> Option<ScriptExit> {
        match self.exit_rx.try_recv() {
            Ok(exit) => Some(exit),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(ScriptExit::Failed(
                "Script worker exited without reporting a result (possibly panicked)".to_string(),
            )),
        }
    }

    fn request_shutdown(&self) {
        self.cancel_requested.store(true, Ordering::Release);
        let _ = self.shutdown_tx.send(true);
    }

    fn join_worker(&mut self) -> SimpleResult<()> {
        if let Some(handle) = self.join_handle.take() {
            handle
                .join()
                .map_err(|_| simple_error!("Script worker thread panicked"))?;
        }
        Ok(())
    }

    /// Подать сигнал остановки и дождаться завершения фонового потока
    pub fn shutdown(mut self) -> SimpleResult<()> {
        self.request_shutdown();
        self.join_worker()
    }
}
impl Drop for ScriptEngineHandle {
    fn drop(&mut self) {
        self.request_shutdown();
        if let Err(err) = self.join_worker() {
            log::error!("Failed to join script worker: {err}");
        }
    }
}

/// Запустить фоновый поток со скриптовым движком Luau и рантаймом Tokio
pub fn spawn_script_engine<F, Fut>(
    state: SharedLuaApplicationState,
    build_renderer: F,
    script_source: String,
    frame_tx: watch::Sender<f64>,
) -> SimpleResult<(
    ScriptEngineHandle,
    oneshot::Receiver<SimpleResult<Arc<RenderPipeline>>>,
)>
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = SimpleResult<Arc<RenderPipeline>>>,
{
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let (exit_tx, exit_rx) = mpsc::channel();
    let (renderer_tx, renderer_rx) = oneshot::channel();
    let cancel_requested = Arc::new(AtomicBool::new(false));
    let worker_cancel_requested = Arc::clone(&cancel_requested);

    let join_handle = std::thread::Builder::new()
        .name("luau-tokio-worker".into())
        .spawn(move || {
            let exit = match Builder::new_current_thread().enable_all().build() {
                Ok(rt) => {
                    let local = LocalSet::new();
                    let cancel_for_async = Arc::clone(&worker_cancel_requested);
                    let result = local.block_on(&rt, async move {
                        // 1. Асинхронно собираем RenderPipeline и проходы
                        let renderer = match build_renderer().await {
                            Ok(renderer) => {
                                let _ = renderer_tx.send(Ok(Arc::clone(&renderer)));
                                renderer
                            }
                            Err(err) => {
                                let msg = err.to_string();
                                let _ = renderer_tx.send(Err(simple_error!("{msg}")));
                                return Err(mlua::Error::RuntimeError(msg));
                            }
                        };

                        let physics_world = Arc::new(RwLock::new(PhysicsWorld::new()));

                        // 2. Запускаем Luau VM с уже на 100% готовым рендерером
                        run_luau_vm(
                            state,
                            renderer,
                            physics_world,
                            &script_source,
                            Arc::clone(&cancel_for_async),
                            frame_tx,
                            shutdown_rx,
                        )
                        .await
                    });
                    match result {
                        Ok(()) if worker_cancel_requested.load(Ordering::Acquire) => {
                            ScriptExit::Stopped
                        }
                        Ok(()) => ScriptExit::Finished,
                        Err(_) if worker_cancel_requested.load(Ordering::Acquire) => {
                            ScriptExit::Stopped
                        }
                        Err(err) => ScriptExit::Failed(err.to_string()),
                    }
                }
                Err(err) => ScriptExit::Failed(format!("Failed to start Tokio runtime: {err}")),
            };

            let _ = exit_tx.send(exit);
        })
        .map_err(|err| simple_error!("Failed to spawn script thread: {err}"))?;

    Ok((
        ScriptEngineHandle {
            shutdown_tx,
            cancel_requested,
            exit_rx,
            join_handle: Some(join_handle),
        },
        renderer_rx,
    ))
}

fn install_luau_shutdown_interrupt(
    lua: &Lua,
    cancel_requested: Arc<AtomicBool>,
    cancel_children: Arc<AtomicBool>,
) {
    lua.set_interrupt(move |_| {
        if cancel_requested.load(Ordering::Acquire) || cancel_children.load(Ordering::Acquire) {
            Err(mlua::Error::RuntimeError(
                "Script execution cancelled".to_string(),
            ))
        } else {
            Ok(VmState::Continue)
        }
    });
}

fn script_wait_duration(seconds: f64) -> LuaResult<Duration> {
    if !seconds.is_finite() {
        return Err(mlua::Error::RuntimeError(
            "wait(seconds) requires a finite number".to_string(),
        ));
    }
    if seconds > MAX_SCRIPT_WAIT_SECONDS {
        return Err(mlua::Error::RuntimeError(format!(
            "wait(seconds) cannot exceed {MAX_SCRIPT_WAIT_SECONDS} seconds"
        )));
    }

    Ok(Duration::from_secs_f64(seconds.max(0.0)))
}

async fn script_wait(seconds: f64) -> LuaResult<()> {
    tokio::time::sleep(script_wait_duration(seconds)?).await;
    // Also yield when seconds is zero or negative, so a tight script loop
    // cannot keep the current-thread Tokio runtime from polling other tasks.
    tokio::task::yield_now().await;
    Ok(())
}

/// Запускает Luau VM и выполняет скрипт с доступом к сцене, рендереру и физической симуляции
async fn run_luau_vm(
    state: SharedLuaApplicationState,
    renderer: Arc<RenderPipeline>,
    physics_world: Arc<RwLock<PhysicsWorld>>,
    script_source: &str,
    cancel_requested: Arc<AtomicBool>,
    frame_tx: watch::Sender<f64>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> LuaResult<()> {
    use palette::Srgba;

    let lua = Lua::new();
    let cancel_children = Arc::new(AtomicBool::new(false));
    let task_group = Rc::new(RefCell::new(ScriptTaskGroup::new()));
    install_luau_shutdown_interrupt(
        &lua,
        Arc::clone(&cancel_requested),
        Arc::clone(&cancel_children),
    );
    let cranberry = lua.create_table()?;

    // 1. Асинхронная пауза (уступает управление Tokio)
    cranberry.set(
        "wait",
        lua.create_async_function(|_, seconds: f64| script_wait(seconds))?,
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
    let renderer_background = Arc::clone(&renderer);
    cranberry.set(
        "set_background_color",
        lua.create_async_function(move |_, color: LuaColor| {
            let renderer = Arc::clone(&renderer_background);
            async move {
                let color: LinSrgba<f32> = Srgba::<u8>::from(color).into_linear();
                renderer
                    .set_background_color(color)
                    .await
                    .map_err(simple_error_to_lua_error)?
                    .map_err(simple_error_to_lua_error)?;
                Ok(())
            }
        })?,
    )?;

    cranberry.set(
        "utils",
        create_utils_table(
            &lua,
            cancel_requested.clone(),
            frame_tx,
            Rc::clone(&task_group),
            Arc::clone(&cancel_children),
        )?,
    )?;
    cranberry.set(
        "physics",
        create_physics_table(&lua, Arc::clone(&physics_world))?,
    )?;
    cranberry.set(
        "Mesh",
        LuaMesh::create_static_methods(&lua, Arc::clone(&state), Arc::clone(&renderer))?,
    )?;
    cranberry.set(
        "Light",
        LuaLight::create_static_methods(&lua, Arc::clone(&state), Arc::clone(&renderer))?,
    )?;
    cranberry.set("MipmapFilter", register_mipmap_filter(&lua)?)?;
    cranberry.set("TexturePurpose", register_texture_purpose(&lua)?)?;
    cranberry.set(
        "Cubemap",
        LuaCubemap::create_static_methods(&lua, Arc::clone(&state), Arc::clone(&renderer))?,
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
    cranberry.set(
        "Pivot",
        LuaPivot::create_static_methods(&lua, Arc::clone(&state), Arc::clone(&renderer))?,
    )?;

    cranberry.set(
        "input",
        LuaInput::create_static_methods(&lua, Arc::clone(&state), Arc::clone(&renderer))?,
    )?;

    let state_quit = Arc::clone(&state);
    cranberry.set(
        "quit",
        lua.create_function(move |_, ()| {
            let mut app_state = state_quit
                .write()
                .map_err(|_| mlua::Error::RuntimeError("State lock poisoned".to_string()))?;
            app_state.request_quit();
            Ok(())
        })?,
    )?;

    // Регистрируем модуль в глобальной области видимости Luau
    lua.globals().set("cranberry", cranberry)?;

    let script_result = tokio::select! {
        result = lua.load(script_source).exec_async() => result,
        _ = shutdown_rx.changed() => Err(mlua::Error::RuntimeError(
            "Script execution cancelled".to_string(),
        )),
    };

    ScriptTaskGroup::cancel_and_join(task_group, cancel_children).await;
    script_result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn wait_rejects_non_finite_and_overlong_values() {
        assert!(script_wait_duration(f64::NAN).is_err());
        assert!(script_wait_duration(f64::INFINITY).is_err());
        assert!(script_wait_duration(f64::NEG_INFINITY).is_err());
        assert!(script_wait_duration(MAX_SCRIPT_WAIT_SECONDS + 1.0).is_err());
        assert_eq!(script_wait_duration(-1.0).unwrap(), Duration::ZERO);
    }

    #[test]
    fn zero_wait_yields_to_other_tokio_tasks() {
        let runtime = Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("Tokio runtime should be created");
        let other_task_ran = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&other_task_ran);

        runtime.block_on(async move {
            tokio::spawn(async move {
                flag.store(true, Ordering::Release);
            });

            script_wait(0.0)
                .await
                .expect("zero wait should complete successfully");
        });

        assert!(
            other_task_ran.load(Ordering::Acquire),
            "zero wait should yield to a ready Tokio task"
        );
    }

    #[test]
    fn shutdown_interrupt_stops_non_yielding_luau_loop() {
        let lua = Lua::new();
        let cancel_requested = Arc::new(AtomicBool::new(false));
        install_luau_shutdown_interrupt(
            &lua,
            Arc::clone(&cancel_requested),
            Arc::new(AtomicBool::new(false)),
        );

        let cancel_from_other_thread = Arc::clone(&cancel_requested);
        let shutdown_thread = thread::spawn(move || {
            thread::sleep(Duration::from_millis(10));
            cancel_from_other_thread.store(true, Ordering::Release);
        });

        let result = lua.load("while true do end").exec();
        shutdown_thread
            .join()
            .expect("shutdown thread should finish");

        assert!(
            result.is_err(),
            "Luau loop should be interrupted by shutdown"
        );
    }
}
