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
    graphics::NodeId,
)> {
    use glam::Vec3;
    use graphics::{FieldOfView, Mesh, Viewport};
    use palette::Srgb;

    let mut scene = graphics::Scene::default();

    // Создаем куб
    let cube = Mesh::try_new_cube(None)?;
    let cube_mesh_id = scene.register_mesh(cube);
    let cube_node_id = scene.create_mesh_node(cube_mesh_id)?;
    let cube_node = scene.get_node_mut(cube_node_id).unwrap(); // Этот узел точно есть
    cube_node
        .local_transform
        .set_position(Vec3::new(0.0, 0.0, 5.0))?;

    // Создаем камеру
    let viewport = Viewport::try_new(width, height, None, None)?;
    let fov = FieldOfView::try_new_from_y_angle(60.0_f32.to_radians(), viewport)?;
    let camera_node_id = scene.create_camera(fov, None);

    // Создаем бесконечно удаленный направленный источник света
    let light_id = scene.create_directional_light(0.5, Srgb::new(255, 254, 230))?;
    let light_node = scene.get_node_mut(light_id).unwrap();
    light_node.local_transform.rotate(Vec3::new(
        45.0_f32.to_radians(),
        45.0_f32.to_radians(),
        45.0_f32.to_radians(),
    ))?;

    scene.update_world_matrices();

    Ok((scene, camera_node_id, cube_node_id, cube_mesh_id, light_id))
}

fn main() -> SimpleResult<()> {
    use sdl2::event::{Event, WindowEvent};
    use sdl2::keyboard::Keycode;
    use std::time::{Duration, Instant};

    logger::init_logger()?;

    const WIDTH: u32 = 1024;
    const HEIGHT: u32 = 768;
    let background_color: palette::LinSrgba<f32> =
        palette::Srgba::<u8>::new(77, 50, 140, 255).into_linear();

    let (mut scene, camera_node_id, cube_node_id, cube_mesh_id, light_id) =
        create_scene(WIDTH, HEIGHT)?;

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
                opengl::DebugLogSeverity::DebugSeverityHigh => warn!("{}", text),
                opengl::DebugLogSeverity::DebugSeverityMedium => info!("{}", text),
                opengl::DebugLogSeverity::DebugSeverityLow => debug!("{}", text),
                opengl::DebugLogSeverity::DebugSeverityNotification => trace!("{}", text),
            }
        })?;
    if !debug_logger_attached {
        log::warn!("OpenGL debug output is not supported by this context");
    }

    let texture =
        graphics::MipMappedTexture::try_from_file("./resources/textures/sides.png", None)?;

    // Отдельно включить отсечение и задать параметры лицевых граней.
    {
        let faces_manager = context.get_faces_manager_mut();
        faces_manager.set_direction(opengl::FrontFaceDirection::Clockwise);
        faces_manager.set_mode(opengl::CullFaceMode::Back);
    }

    context
        .get_capability_manager_mut()
        .enable(opengl::Capability::DepthTest);
    context
        .get_capability_manager_mut()
        .enable(opengl::Capability::CullFace);
    context
        .get_capability_manager_mut()
        .enable(opengl::Capability::Multisample);

    // Инициализировать настройки буферов кадра.
    context
        .get_color_frame_buffer_mut()
        .set_clear_value(background_color);

    context
        .get_frame_buffer_cleaner()
        .clean(&context, Some(&[opengl::FrameBufferType::ColorBuffer]))?;

    context.get_viewport_manager_mut().resize(WIDTH, HEIGHT)?;
    context.get_errors_manager().check_errors()?;

    // Загружаем куб в OpenGL
    let gl_cube = {
        let cube = scene.get_mesh(cube_mesh_id).unwrap();
        opengl::OpenGlMesh::try_new_from_mesh(cube, &context, None, None)
    }?;

    let gl_texture = opengl::RegularTexture::try_from_mip_mapped(&context, &texture)?;

    // Создаем шейдерную программу
    let shader_program = {
        let vertex = opengl::Shader::try_new_from_file(
            &context,
            opengl::ShaderType::VertexShader,
            "./resources/shaders/lambert/vertex.glsl",
        )?;
        let fragment = opengl::Shader::try_new_from_file(
            &context,
            opengl::ShaderType::FragmentShader,
            "./resources/shaders/lambert/fragment.glsl",
        )?;
        opengl::ShaderProgram::try_new(&context, &[vertex, fragment])
    }?;

    // Чистим накопившийся "мусор"
    context.flush_deletions()?;

    // Цвет для источника света
    let (light_direction, light_radiance) = {
        use palette::LinSrgb;

        let light_node = scene.get_node(light_id).unwrap();
        let light = scene.get_light(light_id).unwrap();

        // Направление луча света из мировой матрицы узла (ось Z в вашей левосторонней системе).
        // Для формулы Ламберта нужен вектор НАВСТРЕЧУ лучу (от поверхности к источнику), поэтому берём минус:
        let forward = light_node.get_world_matrix().z_axis.truncate().normalize();
        let to_light = -forward;

        // Переводим цвет света из sRGB в линейное пространство и умножаем на интенсивность
        let linear_color: LinSrgb<f32> = light.get_color().into_linear(); // или Srgb::new(...).into_format::<f32>().into_linear()
        let radiance = glam::Vec3::new(linear_color.red, linear_color.green, linear_color.blue)
            * light.get_intensity();

        (to_light, radiance)
    };
    let object_color = glam::Vec3::ONE;

    // Вычисление матрицы для шейдера (перед циклом и при изменении размеров экрана)
    let compute_mvp = |scene: &graphics::Scene| -> SimpleResult<glam::Mat4> {
        let model = scene.get_world_matrix(cube_node_id).unwrap();
        let view = scene.get_camera_view_matrix(camera_node_id)?;
        let projection = scene.get_camera_projection_matrix(camera_node_id)?;
        Ok(projection * view * model)
    };
    let mut model_view_projection = compute_mvp(&scene)?;

    const TARGET_FRAME_TIME: Duration = Duration::from_nanos(16_666_667);
    let mut frame_delta = app::FrameDelta::default();
    let mut event_pump = window.event_pump()?;
    'running: loop {
        let frame_start = Instant::now();

        let dt = frame_delta.get_delta();
        if let Some(cube_node) = scene.get_node_mut(cube_node_id) {
            cube_node
                .local_transform
                .turn(glam::Vec3::new(0.5 * dt, 0.8 * dt, 0.0))?;
            scene.update_world_matrices();
            model_view_projection = compute_mvp(&scene)?;
        }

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
                        if let Some(camera) = scene.get_camera_mut(camera_node_id) {
                            use graphics::{FieldOfViewKeepAxis, Viewport};
                            let viewport = Viewport::try_new(width, height, None, None)?;
                            camera
                                .get_field_of_view_mut()
                                .set_viewport(viewport, Some(FieldOfViewKeepAxis::KeepY))?;
                            scene.update_world_matrices();
                            model_view_projection = compute_mvp(&scene)?;
                        }
                    }
                }
                _ => {}
            }
        }

        // Очищаем экран
        context.get_frame_buffer_cleaner().clean(
            &context,
            Some(&[
                opengl::FrameBufferType::ColorBuffer,
                opengl::FrameBufferType::DepthBuffer,
            ]),
        )?;

        let model = scene.get_world_matrix(cube_node_id).unwrap();
        let normal_matrix = glam::Mat3::from_mat4(model).inverse().transpose();
        let unit = opengl::TextureUnit::from_index(0).unwrap();
        {
            let mut shader_guard = shader_program.bind(&mut context)?;
            shader_guard.set_uniform("model_view_projection", &model_view_projection)?;
            shader_guard.set_uniform("normal_matrix", &normal_matrix)?;
            shader_guard.set_uniform("object_color", &object_color)?;
            shader_guard.set_uniform("light_direction", &light_direction)?;
            shader_guard.set_uniform("light_color", &light_radiance)?;
            shader_guard.set_uniform("diffuse_texture", &unit)?;

            let _texture_guard = gl_texture.bind(shader_guard.get_context(), unit)?;

            gl_cube.draw(shader_guard.get_context(), None)?;
        }

        // Меняем местами буферы окна (это следует делать в самом конце отрисовки)
        window.swap_buffers();

        // Удерживаем частоту 60 кадров в секунду
        let remaining = TARGET_FRAME_TIME.saturating_sub(frame_start.elapsed());
        if !remaining.is_zero() {
            std::thread::sleep(remaining);
        }

        frame_delta.tick();
    }
    context.flush_deletions()?;

    Ok(())
}
