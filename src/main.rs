mod graphics;
mod opengl;
mod scripting;
mod sdl;
mod utils;

use simple_error::{SimpleError, SimpleResult, simple_error};

/// Инициализация логгера
pub fn init_logger() -> SimpleResult<()> {
    use simplelog::{ColorChoice, ConfigBuilder, LevelFilter, TermLogger, TerminalMode};
    let config = ConfigBuilder::new().set_time_format_rfc3339().build();
    TermLogger::init(
        LevelFilter::Trace,
        config,
        TerminalMode::Mixed,
        ColorChoice::Auto,
    )
    .map_err(|err| simple_error!(err.to_string()))
}

fn main() -> SimpleResult<()> {
    use sdl2::event::{Event, WindowEvent};
    use sdl2::keyboard::Keycode;
    use simple_error::simple_error;
    use std::sync::{Arc, RwLock};
    use std::time::{Duration, Instant};

    init_logger()?;

    const WIDTH: u32 = 1024;
    const HEIGHT: u32 = 768;
    // Размер стороны квадратных карт теней (направленного источника и прожектора)
    const SHADOW_MAP_SIZE: u32 = 2048;
    let background_color: palette::LinSrgba<f32> =
        palette::Srgba::<u8>::new(77, 50, 140, 255).into_linear();

    // Общее потокобезопасное состояние приложения (сцена, активная камера, ввод, размер окна)
    let app_state = Arc::new(RwLock::new(scripting::LuaApplicationState::new(
        WIDTH, HEIGHT,
    )));

    // Инициализация окна и ввода SDL2
    let window = sdl::SdlGlWindow::try_new("Cranberry Engine", WIDTH, HEIGHT)?;
    let mut input_state = sdl::SdlInputState::new();

    let mut mouse_captured = true;
    window.set_relative_mouse_mode(mouse_captured);

    // Инициализация контекста OpenGL и конвейера рендеринга
    let mut context = opengl::OpenGlContext::try_new(&window)?;

    let shadow_shader_program = {
        let vertex = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::VertexShader,
            "./resources/shaders/shadow/vertex.glsl",
        )?;
        let fragment = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::FragmentShader,
            "./resources/shaders/shadow/fragment.glsl",
        )?;
        Arc::new(opengl::ShaderProgram::try_new_in_context(
            &mut context,
            &[vertex, fragment],
        )?)
    };

    // Главный шейдер
    let main_shader_program = {
        let vertex = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::VertexShader,
            "./resources/shaders/main/vertex.glsl",
        )?;
        let fragment = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::FragmentShader,
            "./resources/shaders/main/fragment.glsl",
        )?;
        Arc::new(opengl::ShaderProgram::try_new_in_context(
            &mut context,
            &[vertex, fragment],
        )?)
    };

    // Зеркальный шейдер
    let mirror_shader_program = {
        let vertex = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::VertexShader,
            "./resources/shaders/mirror/vertex.glsl",
        )?;
        let fragment = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::FragmentShader,
            "./resources/shaders/mirror/fragment.glsl",
        )?;
        Arc::new(opengl::ShaderProgram::try_new_in_context(
            &mut context,
            &[vertex, fragment],
        )?)
    };

    let skybox_shader_program = {
        let vertex = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::VertexShader,
            "./resources/shaders/skybox/vertex.glsl",
        )?;
        let fragment = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::FragmentShader,
            "./resources/shaders/skybox/fragment.glsl",
        )?;
        Arc::new(opengl::ShaderProgram::try_new_in_context(
            &mut context,
            &[vertex, fragment],
        )?)
    };

    let point_light_shader_program = {
        let vertex = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::VertexShader,
            "./resources/shaders/point-light/vertex.glsl",
        )?;
        let geometry = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::GeometryShader,
            "./resources/shaders/point-light/geometry.glsl",
        )?;
        let fragment = opengl::Shader::try_new_from_file_in_context(
            &mut context,
            opengl::ShaderType::FragmentShader,
            "./resources/shaders/point-light/fragment.glsl",
        )?;
        Arc::new(opengl::ShaderProgram::try_new_in_context(
            &mut context,
            &[vertex, geometry, fragment],
        )?)
    };

    context.consume_commands()?;

    // 1. Создаём канал синхронизации кадров (хранит последнее dt в секундах)
    let (frame_tx, _frame_rx) = tokio::sync::watch::channel(0.0_f64);

    // Запуск фонового скриптового движка Luau + Tokio
    let script_source = std::fs::read_to_string("./resources/scripts/main.luau")
        .map_err(|err| simple_error!("Failed to load main.luau: {err}"))?;

    let render_producer = context.render_command_producer();
    let main_shader_for_init = Arc::clone(&main_shader_program);
    let mirror_shader_for_init = Arc::clone(&mirror_shader_program);

    let (script_worker, mut renderer_rx) = scripting::spawn_script_engine(
        Arc::clone(&app_state),
        move || async move {
            let renderer = Arc::new(
                opengl::RenderPipeline::try_new(
                    render_producer.clone(),
                    WIDTH,
                    HEIGHT,
                    background_color,
                )
                .await?,
            );

            let shadow_frame_buffer = Arc::new(
                opengl::FrameBuffer::try_new(
                    render_producer.clone(),
                    SHADOW_MAP_SIZE,
                    SHADOW_MAP_SIZE,
                    Some(opengl::FrameBufferConfig::shadows_preset()),
                )
                .await?,
            );

            let spot_shadow_frame_buffer = Arc::new(
                opengl::FrameBuffer::try_new(
                    render_producer.clone(),
                    SHADOW_MAP_SIZE,
                    SHADOW_MAP_SIZE,
                    Some(opengl::FrameBufferConfig::shadows_preset()),
                )
                .await?,
            );

            let point_shadow_buffer = Arc::new(
                opengl::CubemapDepthBuffer::try_new(render_producer.clone(), SHADOW_MAP_SIZE)
                    .await?,
            );

            let shadow_pass = opengl::DirectionalShadowPass::new(
                Arc::clone(&shadow_frame_buffer),
                Arc::clone(&shadow_shader_program),
            );

            let spot_shadow_pass = opengl::SpotShadowPass::new(
                Arc::clone(&spot_shadow_frame_buffer),
                Arc::clone(&shadow_shader_program),
            );

            let point_light_shadow_pass = opengl::PointShadowPass::new(
                Arc::clone(&point_shadow_buffer),
                Arc::clone(&point_light_shader_program),
            );

            let opaque_geometry_pass = opengl::OpaqueGeometryPass::new(
                Arc::clone(&main_shader_program),
                Arc::clone(&shadow_frame_buffer),
                Arc::clone(&spot_shadow_frame_buffer),
                Arc::clone(&point_shadow_buffer),
            );

            let skybox_pass = opengl::SkyboxPass::try_new(
                render_producer.clone(),
                Arc::clone(&skybox_shader_program),
            )
            .await?;

            let planar_reflection_pass = opengl::PlanarReflectionPass::try_new(
                render_producer.clone(),
                WIDTH,
                HEIGHT,
                main_shader_for_init,
                mirror_shader_for_init,
                Arc::clone(&shadow_frame_buffer),
                Arc::clone(&spot_shadow_frame_buffer),
                Arc::clone(&point_shadow_buffer),
                Arc::clone(&skybox_shader_program),
            )
            .await?;

            renderer.add_pass(Box::new(shadow_pass)).await?;
            renderer.add_pass(Box::new(spot_shadow_pass)).await?;
            renderer.add_pass(Box::new(point_light_shadow_pass)).await?;
            renderer.add_pass(Box::new(opaque_geometry_pass)).await?;
            renderer.add_pass(Box::new(skybox_pass)).await?;
            renderer.add_pass(Box::new(planar_reflection_pass)).await?;

            Ok(renderer)
        },
        script_source,
        frame_tx.clone(),
    )?;

    // Главный поток обслуживает очередь OpenGL, пока воркер ждёт инициализацию GPU
    let renderer = loop {
        context.consume_commands()?;
        match renderer_rx.try_recv() {
            Ok(result) => break result?,
            Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {
                std::thread::yield_now();
            }
            Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                return Err(simple_error!(
                    "Script worker terminated before initializing renderer"
                ));
            }
        }
    };

    const TARGET_FRAME_TIME: Duration = Duration::from_nanos(16_666_667);
    let mut event_pump = window.event_pump()?;
    let mut script_finished = false;
    let mut script_error = None;
    let mut pending_resize_handles = Vec::new();
    let mut last_frame_instant = Instant::now(); // Для точного замера dt между кадрами

    'running: loop {
        let frame_start = Instant::now();
        let dt = frame_start.duration_since(last_frame_instant).as_secs_f64();
        last_frame_instant = frame_start;

        // Неблокирующе проверяем, завершился ли фоновый скрипт.
        if !script_finished {
            if let Some(exit) = script_worker.try_get_exit() {
                match exit {
                    scripting::ScriptExit::Finished => {
                        log::info!("Luau script finished; keeping the last scene on screen");
                        script_finished = true;
                    }
                    scripting::ScriptExit::Stopped => {
                        log::info!("Luau script worker stopped");
                        script_finished = true;
                    }
                    scripting::ScriptExit::Failed(message) => {
                        script_error = Some(message);
                        break 'running;
                    }
                }
            }
        }

        // 1. Обработка системных событий окна и сбор ввода за кадр
        input_state.begin_frame();
        for event in event_pump.poll_iter() {
            input_state.refresh_by(&event);
            match event {
                Event::Quit { .. } => break 'running,
                Event::KeyDown {
                    keycode: Some(Keycode::TAB),
                    repeat: false,
                    ..
                } => {
                    mouse_captured = !mouse_captured;
                    window.set_relative_mouse_mode(mouse_captured);
                }
                Event::MouseButtonDown {
                    mouse_btn: sdl2::mouse::MouseButton::Left,
                    ..
                } if !mouse_captured => {
                    mouse_captured = true;
                    window.set_relative_mouse_mode(true);
                }
                Event::Window {
                    win_event: WindowEvent::SizeChanged(width, height),
                    ..
                } => {
                    if let (Ok(width), Ok(height)) = (u32::try_from(width), u32::try_from(height))
                        && width > 0
                        && height > 0
                    {
                        pending_resize_handles.push(renderer.resize(width, height));
                        let mut state_guard = app_state
                            .write()
                            .map_err(|_| simple_error!("Application state lock poisoned"))?;
                        state_guard.set_viewport_size(width, height);

                        if let Some(camera_id) = state_guard.get_active_camera() {
                            let mut scene_guard =
                                state_guard.get_scene().write().map_err(SimpleError::from)?;
                            if let Some(camera) = scene_guard.get_camera_mut(camera_id) {
                                use graphics::{FieldOfViewKeepAxis, Viewport};
                                let viewport = Viewport::try_new(width, height, None, None)?;
                                camera
                                    .get_field_of_view_mut()
                                    .set_viewport(viewport, Some(FieldOfViewKeepAxis::KeepY))?;
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // 2. Синхронизация ввода с Luau и пересчёт мировых матриц сцены
        let frame_handle = {
            let mut state_guard = app_state
                .write()
                .map_err(|_| simple_error!("Application state lock poisoned"))?;

            if state_guard.get_should_quit() {
                break 'running;
            }

            // Передаём нажатые клавиши и накапливаем дельту мыши (только если курсор захвачен)
            if mouse_captured {
                input_state.sync_into(state_guard.get_input_mut());
            } else {
                let mut uncaptured_input = input_state.clone();
                uncaptured_input.begin_frame(); // Обнуляем дельту мыши при свободном курсоре
                uncaptured_input.sync_into(state_guard.get_input_mut());
            }

            // Пересчитываем мировые матрицы узлов перед отрисовкой
            let mut scene_guard = state_guard.get_scene().write().map_err(SimpleError::from)?;
            scene_guard.update_world_matrices();

            // 3. Постановка кадра в очередь OpenGL (если Luau уже создал активную камеру)
            if let Some(camera_id) = state_guard.get_active_camera() {
                Some(renderer.render(&scene_guard, camera_id)?)
            } else {
                None
            }
        };

        // 4. Исполнение очереди OpenGL и показ кадра на главном потоке
        context.consume_commands()?;
        let mut unfinished_resize_handles = Vec::new();
        for handle in pending_resize_handles.drain(..) {
            match handle.try_get() {
                None => unfinished_resize_handles.push(handle),
                Some(Err(err)) | Some(Ok(Err(err))) => return Err(err.clone()),
                Some(Ok(Ok(()))) => {}
            }
        }
        pending_resize_handles = unfinished_resize_handles;

        if let Some(handle) = frame_handle
            && let Some(result) = handle.try_get()
        {
            match result {
                Err(err) | Ok(Err(err)) => return Err(err.clone()),
                Ok(Ok(())) => {}
            }
        }
        window.swap_buffers();

        let _ = frame_tx.send(dt);

        // Удерживаем частоту ~60 FPS
        let remaining = TARGET_FRAME_TIME.saturating_sub(frame_start.elapsed());
        if !remaining.is_zero() {
            std::thread::sleep(remaining);
        }
    }

    // 5. Корректное завершение (Graceful Shutdown)
    drop(frame_tx);
    let worker_shutdown_result = script_worker.shutdown();
    drop(renderer);
    drop(app_state);
    context.consume_commands()?;

    if let Some(message) = script_error {
        return Err(simple_error!("Luau script failed: {message}"));
    }
    worker_shutdown_result?;

    Ok(())
}
