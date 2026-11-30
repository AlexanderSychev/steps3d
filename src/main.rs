use simple_error::SimpleResult;

mod app;
mod canvas;
mod color;
mod geometry;
mod graphics;
mod light;
mod logger;
mod opengl;
mod ray_tracing;
mod sdl_window;

/// Создать демонстрационную сцену
fn create_scene(
    width: u32,
    height: u32,
) -> SimpleResult<(
    graphics::Scene,
    graphics::NodeId,
    graphics::NodeId,
    graphics::MeshId,
)> {
    use glam::Vec3;
    use graphics::{FieldOfView, Mesh, Viewport};

    let mut scene = graphics::Scene::default();

    let cube = Mesh::try_new_cube(None)?;
    let cube_mesh_id = scene.register_mesh(cube);
    let cube_node_id = scene.create_mesh_node(cube_mesh_id)?;
    let cube_node = scene.get_node_mut(cube_node_id).unwrap(); // Этот узел точно есть
    cube_node
        .local_transform
        .set_position(Vec3::new(0.0, 0.0, 5.0))?;

    let viewport = Viewport::try_new(width, height, None, None)?;
    let fov = FieldOfView::try_new_from_y_angle(60.0_f32.to_radians(), viewport)?;
    let camera_node_id = scene.create_camera(fov, None);

    Ok((scene, camera_node_id, cube_node_id, cube_mesh_id))
}

fn main() -> SimpleResult<()> {
    use sdl2::event::{Event, WindowEvent};
    use sdl2::keyboard::Keycode;
    use std::time::{Duration, Instant};

    logger::init_logger()?;

    const WIDTH: u32 = 1024;
    const HEIGHT: u32 = 768;
    let background_color: palette::LinSrgba<f32> = palette::Srgba::<u8>::new(77, 50, 140, 255).into_linear();

    let (scene, camera_node_id, cube_node_id, cube_mesh_id) = create_scene(WIDTH, HEIGHT)?;

    // Начальная инициализация
    let window = sdl_window::SdlGlWindow::try_new("Steps 3D - OpenGL", WIDTH, HEIGHT)?;
    let mut context = opengl::OpenGlContext::try_new(&window)?;

    // "Опрос" устройства и привязка GL debug logger к этому контексту.
    let debug_logger_attached =
        context.attach_debug_logger(|source, message_type, id, severity, message| {
            use log::{debug, info, trace, warn};
            let text = format!(
                "[OPENGL][#{}][SOURCE: {:?}][TYPE: {:?}]: {}",
                id, source, message_type, message
            );
            match severity {
                opengl::log::DebugLogSeverity::DebugSeverityHigh => warn!("{}", text),
                opengl::log::DebugLogSeverity::DebugSeverityMedium => info!("{}", text),
                opengl::log::DebugLogSeverity::DebugSeverityLow => debug!("{}", text),
                opengl::log::DebugLogSeverity::DebugSeverityNotification => trace!("{}", text),
            }
        })?;
    if !debug_logger_attached {
        log::warn!("OpenGL debug output is not supported by this context");
    }

    // Отдельно включить отсечение и задать параметры лицевых граней.
    {
        let faces_manager = context.get_faces_manager_mut();
        faces_manager.set_direction(opengl::FrontFaceDirection::Clockwise);
        faces_manager.set_mode(opengl::CullFaceMode::Back);
    }

    // Инициализировать настройки буферов кадра.
    {
        let color_buffer = context.get_color_frame_buffer_mut();
        color_buffer.set_clear_value(background_color);
    }
    // let depth_buffer = opengl::Buffer::default_depth();
    // let stencil_buffer = opengl::Buffer::default_stencil();

    let cleaner = context.get_frame_buffer_cleaner();
    cleaner.clean(&context, Some(&[opengl::FrameBufferType::ColorBuffer]))?;

    context.get_viewport_manager_mut().resize(WIDTH, HEIGHT)?;
    context.get_errors_manager().check_errors()?;

    // Загружаем куб в OpenGL
    let gl_cube = {
        let cube = scene.get_mesh(cube_mesh_id).unwrap();
        opengl::OpenGlMesh::try_new_from_mesh(cube, &context, None, None)
    }?;

    // Создаем шейдерную программу
    let shader_program = {
        let vertex = opengl::Shader::try_new_from_file(
            &context,
            opengl::ShaderType::VertexShader,
            "./resources/shaders/simple/vertex.glsl",
        )?;
        let fragment = opengl::Shader::try_new_from_file(
            &context,
            opengl::ShaderType::VertexShader,
            "./resources/shaders/simple/fragment.glsl",
        )?;
        opengl::ShaderProgram::try_new(&context, &[vertex, fragment])
    }?;

    // Чистим накопившийся "мусор"
    context.flush_deletions()?;

    // Вычисляем матрицу для шейдера (пока один раз)
    let model_view_projection = {
        let model: glam::prelude::Mat4 = scene.get_world_matrix(cube_node_id).unwrap();
        let view = scene.get_camera_view_matrix(camera_node_id)?;
        let projection = &scene.get_camera_projection_matrix(camera_node_id)?;
        model * view * projection
    };

    const TARGET_FRAME_TIME: Duration = Duration::from_nanos(16_666_667);
    let mut frame_delta = app::FrameDelta::default();
    let mut event_pump = window.event_pump()?;
    'running: loop {
        let frame_start = Instant::now();

        // Удаляем накопившийся "мусор" из контекста OpenGL
        context.flush_deletions()?;

        for event in event_pump.poll_iter() {
            match event {
                Event::Quit { .. } => break 'running,
                Event::KeyDown { keycode, .. } => {
                    if keycode == Some(Keycode::Escape) {
                        break 'running;
                    }
                }
                Event::Window {
                    win_event: WindowEvent::SizeChanged(width, height),
                    ..
                } => {
                    if let (Ok(width), Ok(height)) = (u32::try_from(width), u32::try_from(height))
                        && width > 0
                        && height > 0
                    {
                        context.get_viewport_manager_mut().resize(width, height)?;
                        context.get_errors_manager().check_errors()?;
                    }
                }
                _ => {}
            }
        }

        // Очищаем экран
        // cleaner.clean(&context, Some(&[opengl::FrameBufferType::ColorBuffer]))?;

        {
            // Передаем матрицу в шейдер
            shader_program.set_uniform(
                &mut context,
                "model_view_projection",
                &model_view_projection,
            )?;

            // Рисуем куб
            gl_cube.draw(&context, None)?;
        }

        let remaining = TARGET_FRAME_TIME.saturating_sub(frame_start.elapsed());
        if !remaining.is_zero() {
            std::thread::sleep(remaining);
        }

        frame_delta.tick();
    }
    context.flush_deletions()?;

    Ok(())
}
