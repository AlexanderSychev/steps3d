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

    // Инициализация рендерера и первичной сцены
    let renderer = opengl::RenderPipeline::try_new(
        context.render_command_producer(),
        WIDTH,
        HEIGHT,
        background_color,
    )?;
    renderer.sync_scene(&scene)?;
    context.consume_commands()?;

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
            }
        }
        scene.update_world_matrices();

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
                        renderer.resize(width, height);
                        if let Some(camera) = scene.get_camera_mut(camera_node_id) {
                            use graphics::{FieldOfViewKeepAxis, Viewport};
                            let viewport = Viewport::try_new(width, height, None, None)?;
                            camera
                                .get_field_of_view_mut()
                                .set_viewport(viewport, Some(FieldOfViewKeepAxis::KeepY))?;
                            scene.update_world_matrices();
                        }
                    }
                }
                _ => {}
            }
        }

        // Отрисовка кадра:
        let frame_handle = renderer.render(&scene, camera_node_id)?;
        context.consume_commands()?;
        if let Some(Err(err)) = frame_handle.try_get() {
            return Err(err.clone());
        }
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
