use glam::Vec3;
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
mod sdl;

/// Создать демонстрационную сцену
fn create_scene(
    width: u32,
    height: u32,
) -> SimpleResult<(graphics::Scene, graphics::NodeId, graphics::NodeId)> {
    use glam::Vec3;
    use graphics::{FieldOfView, Material, Mesh, MipMappedTexture, Viewport};
    use palette::Srgb;
    use std::f32::consts::FRAC_PI_2;

    let mut scene = graphics::Scene::default();

    // Загружаем текстуру
    let texture = MipMappedTexture::try_from_file("./resources/textures/sides.png", None)?;
    let texture_id = scene.register_texture(texture);

    // Загружаем материал
    let material = Material {
        diffuse_texture: Some(texture_id),
        ..Default::default()
    };
    let material_id = scene.register_material(material);

    // Создаем куб
    let cube = Mesh::try_new_cube(None)?;
    let cube_mesh_id = scene.register_mesh(cube);
    let cube_node_id = scene.create_mesh_node(cube_mesh_id, Some(material_id))?;
    let cube_node = scene.get_node_mut(cube_node_id).unwrap(); // Этот узел точно есть
    cube_node
        .local_transform
        .set_position(Vec3::new(0.0, 0.0, 5.0))?;

    // 1. Пол (бежевый матовый материал без текстуры)
    let floor_mat = scene.register_material(Material {
        base_color: palette::Srgba::new(180, 175, 165, 255),
        ..Default::default()
    });
    let floor_mesh = scene.register_mesh(Mesh::try_new_quad(Some(glam::Vec2::splat(10.0)))?);
    let floor_node = scene.create_mesh_node(floor_mesh, Some(floor_mat))?;
    let floor = scene.get_node_mut(floor_node).unwrap();
    floor
        .local_transform
        .set_position(Vec3::new(0.0, -1.2, 5.0))?;
    floor
        .local_transform
        .rotate(Vec3::new(FRAC_PI_2, 0.0, 0.0))?; // Кладем горизонтально (+Z -> +Y)

    // 2. Сфера слева (с голубоватым оттенком)
    let sphere_mat = scene.register_material(Material {
        base_color: palette::Srgba::new(140, 210, 255, 255),
        ..Default::default()
    });
    let sphere_mesh = scene.register_mesh(Mesh::try_new_sphere(0.6, 24, 32)?);
    let sphere_node = scene.create_mesh_node(sphere_mesh, Some(sphere_mat))?;
    scene
        .get_node_mut(sphere_node)
        .unwrap()
        .local_transform
        .set_position(Vec3::new(-1.8, -0.4, 5.5))?;

    // 3. Тор справа (с текстурой куба)
    let torus_mesh = scene.register_mesh(Mesh::try_new_torus(0.55, 0.2, 32, 16)?);
    let torus_node = scene.create_mesh_node(torus_mesh, Some(material_id))?;
    scene
        .get_node_mut(torus_node)
        .unwrap()
        .local_transform
        .set_position(Vec3::new(1.8, -0.3, 5.5))?;

    // Создаем камеру
    let viewport = Viewport::try_new(width, height, None, None)?;
    let fov = FieldOfView::try_new_from_y_angle(60.0_f32.to_radians(), viewport)?;
    let camera_node_id = scene.create_camera(fov, None);

    // 1. Тёплый направленный свет сверху-сбоку
    let dir_light = scene.create_directional_light(0.4, Srgb::new(255, 240, 210))?;
    scene
        .get_node_mut(dir_light)
        .unwrap()
        .local_transform
        .rotate(Vec3::new(35.0_f32.to_radians(), 45.0_f32.to_radians(), 0.0))?;

    // 2. Яркий голубой точечный свет слева-спереди от куба (куб в (0, 0, 5))
    let point_light = scene.create_point_light(4.0, 8.0, Srgb::new(80, 180, 255))?;
    scene
        .get_node_mut(point_light)
        .unwrap()
        .local_transform
        .set_position(Vec3::new(-2.0, 1.0, 3.5))?;

    // 3. Красный прожектор справа, направленный на куб
    let spot_light = scene.create_spot_light(
        6.0,
        20.0_f32.to_radians(),
        35.0_f32.to_radians(),
        10.0,
        Srgb::new(255, 90, 90),
    )?;
    let spot_node = scene.get_node_mut(spot_light).unwrap();
    spot_node
        .local_transform
        .set_position(Vec3::new(2.2, 0.5, 3.5))?;
    spot_node
        .local_transform
        .rotate(Vec3::new(0.0, -45.0_f32.to_radians(), 0.0))?;

    scene.update_world_matrices();

    Ok((scene, camera_node_id, cube_node_id))
}

// Структура с данными одного объекта для отрисовки (полностью владеет данными, без ссылок!)
struct RenderItem {
    mesh_id: graphics::MeshId,
    texture_id: Option<graphics::TextureId>,
    model: glam::Mat4,
    mvp: glam::Mat4,
    normal_matrix: glam::Mat3,
    base_color: palette::Srgba<u8>,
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

    let (mut scene, camera_node_id, cube_node_id) = create_scene(WIDTH, HEIGHT)?;

    // Начальная инициализация
    let window = sdl::SdlGlWindow::try_new("Steps 3D - OpenGL", WIDTH, HEIGHT)?;
    let mut input_state = sdl::SdlInputState::new();

    let mut mouse_captured = true;
    window.set_relative_mouse_mode(mouse_captured);

    let mut camera_yaw: f32 = 0.0;
    let mut camera_pitch: f32 = 0.0;
    const MOUSE_SENSITIVITY: f32 = 0.0025; // радианы на пиксель
    const MAX_PITCH: f32 = 89.0_f32.to_radians();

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

    // Создаем шейдерную программу
    let shader_program = {
        let vertex = opengl::Shader::try_new_from_file(
            context.render_command_producer(),
            opengl::ShaderType::VertexShader,
            "./resources/shaders/lambert/vertex.glsl",
        )?;
        let fragment = opengl::Shader::try_new_from_file(
            context.render_command_producer(),
            opengl::ShaderType::FragmentShader,
            "./resources/shaders/lambert/fragment.glsl",
        )?;
        opengl::ShaderProgram::try_new(context.render_command_producer(), &[vertex, fragment])
    }?;

    // Создаем OpenGL-кэш сцены
    use std::sync::{Arc, Mutex};
    let mut opengl_cache = Arc::new(Mutex::new(opengl::OpenGlSceneCache::try_new(
        context.render_command_producer(),
    )?));
    opengl_cache.lock().unwrap().sync(&scene)?;

    // "Дергаем" очередь команд, чтобы шейдеры и сцена были загружены
    context.consume_commands()?;

    // Материал по-умолчанию
    let default_material = graphics::Material::default();

    // Фоновой цвет
    let ambient_color = glam::Vec3::new(0.05, 0.05, 0.08);

    // Вычисление матрицы "вид-проекция"
    let compute_view_projection = |scene: &graphics::Scene| -> SimpleResult<glam::Mat4> {
        let view = scene.get_camera_view_matrix(camera_node_id)?;
        let projection = scene.get_camera_projection_matrix(camera_node_id)?;
        Ok(projection * view)
    };
    let mut view_projection = compute_view_projection(&scene)?;

    const TARGET_FRAME_TIME: Duration = Duration::from_nanos(16_666_667);
    let mut frame_delta = app::FrameDelta::default();
    let mut event_pump = window.event_pump()?;
    'running: loop {
        // Выход по "Escape"
        if input_state.is_key_pressed(Keycode::ESCAPE) {
            break 'running;
        }

        let frame_start = Instant::now();
        let dt = frame_delta.get_delta();

        if let Some(cube_node) = scene.get_node_mut(cube_node_id) {
            cube_node
                .local_transform
                .turn(glam::Vec3::new(0.5 * dt, 0.8 * dt, 0.0))?;
        }

        let mut camera_moved = false;
        if mouse_captured {
            let mouse_delta = input_state.get_mouse_position_relative();
            if mouse_delta != glam::IVec2::ZERO {
                camera_yaw += (mouse_delta.x as f32) * MOUSE_SENSITIVITY;
                camera_pitch = (camera_pitch + (mouse_delta.y as f32) * MOUSE_SENSITIVITY)
                    .clamp(-MAX_PITCH, MAX_PITCH);

                if let Some(camera_node) = scene.get_node_mut(camera_node_id) {
                    camera_node.local_transform.rotate(Vec3::new(
                        -camera_pitch,
                        -camera_yaw,
                        0.0,
                    ))?;
                    camera_moved = true;
                }
            }
        }
        if let Some(camera) = scene.get_node_mut(camera_node_id) {
            let mut camera_move_deltas = Vec3::ZERO;
            let move_factor = 5.0 * dt;
            if input_state.is_key_pressed(Keycode::W) {
                camera_move_deltas.z += move_factor;
            }
            if input_state.is_key_pressed(Keycode::S) {
                camera_move_deltas.z -= move_factor;
            }
            if input_state.is_key_pressed(Keycode::A) {
                camera_move_deltas.x -= move_factor;
            }
            if input_state.is_key_pressed(Keycode::D) {
                camera_move_deltas.x += move_factor;
            }
            if input_state.is_key_pressed(Keycode::SPACE) {
                camera_move_deltas.y += move_factor;
            }
            if input_state.is_key_pressed(Keycode::LSHIFT) {
                camera_move_deltas.y -= move_factor;
            }
            if camera_move_deltas != Vec3::ZERO {
                camera.local_transform.translate_local(camera_move_deltas)?;
                camera_moved = true;
            }
        }

        scene.update_world_matrices();
        if camera_moved {
            view_projection = compute_view_projection(&scene)?;
        }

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
                        context.get_viewport_manager_mut().resize(width, height)?;
                        if let Some(camera) = scene.get_camera_mut(camera_node_id) {
                            use graphics::{FieldOfViewKeepAxis, Viewport};
                            let viewport = Viewport::try_new(width, height, None, None)?;
                            camera
                                .get_field_of_view_mut()
                                .set_viewport(viewport, Some(FieldOfViewKeepAxis::KeepY))?;
                            scene.update_world_matrices();
                            view_projection = compute_view_projection(&scene)?;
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

        let gpu_lights = opengl::GpuLight::collect_from_scene(&scene);
        let unit = opengl::TextureUnit::from_index(0).unwrap();

        // 1. Собираем и сортируем очередь отрисовки
        let mut raw_queue: Vec<(Option<graphics::MaterialId>, graphics::MeshId, glam::Mat4)> =
            scene
                .iter()
                .filter_map(|(_, node)| match node.get_content() {
                    graphics::SceneNodeContent::Mesh(mesh_id, mat_id) => {
                        Some((mat_id, mesh_id, node.get_world_matrix()))
                    }
                    _ => None,
                })
                .collect();

        raw_queue.sort_by_key(|(mat_id, mesh_id, _)| (*mat_id, *mesh_id));

        // Разрешаем материалы и матрицы до отправки замыкания в очередь OpenGL
        let render_items: Vec<RenderItem> = raw_queue
            .into_iter()
            .map(|(mat_id, mesh_id, model)| {
                let material = mat_id
                    .and_then(|id| scene.get_material(id))
                    .unwrap_or(&default_material);
                let mvp = view_projection * model;
                let normal_matrix = glam::Mat3::from_mat4(model).inverse().transpose();

                RenderItem {
                    mesh_id,
                    texture_id: material.diffuse_texture,
                    model,
                    mvp,
                    normal_matrix,
                    base_color: material.base_color,
                }
            })
            .collect();

        let cache_for_frame = Arc::clone(&opengl_cache);

        // 2. Планируем отрисовку сцены
        // 2. Планируем отрисовку сцены (замыкание теперь строго 'static + Send!)
        let render_handle = shader_program.with_bound(move |shader_guard| -> SimpleResult<()> {
            shader_guard.set_uniform("ambient_color", &ambient_color)?;
            opengl::GpuLight::upload_all(&gpu_lights, shader_guard)?;
            shader_guard.set_uniform("diffuse_texture", &unit)?;

            let cache = cache_for_frame
                .lock()
                .map_err(|_| simple_error::simple_error!("Scene cache mutex poisoned"))?;

            for item in render_items {
                let Some(gl_mesh) = cache.get_mesh(item.mesh_id) else {
                    continue;
                };

                shader_guard.set_uniform("model", &item.model)?;
                shader_guard.set_uniform("model_view_projection", &item.mvp)?;
                shader_guard.set_uniform("normal_matrix", &item.normal_matrix)?;
                shader_guard.set_uniform("object_color", &item.base_color)?;

                let texture = cache.get_texture_or_fallback(item.texture_id);
                let bound_texture = texture.bind(shader_guard.get_context_mut(), unit)?;
                gl_mesh.draw(bound_texture.get_context(), None)?;
            }

            Ok(())
        });

        // Обрабатываем накопленные команды
        context.consume_commands()?;

        // Проверяем, не упала ли отрисовка кадра с ошибкой OpenGL
        if let Some(Err(err)) = render_handle.try_get() {
            return Err(err.clone());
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
    context.consume_commands()?;

    Ok(())
}
