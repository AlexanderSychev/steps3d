//! Кубический буфер кадра

//! Кубический буфер глубины для карт теней точечных источников света (PointLight)

use crate::opengl::context::OpenGlContext;
use crate::opengl::handles::{FrameBufferId, OpenGlContextId};
use crate::opengl::queue::RenderQueueCommandProducer;
use crate::opengl::texture::{MipmappedTextureTarget, TextureBindingGuard, TextureUnit};
use crate::utils::Rollbacker;
use simple_error::{SimpleResult, bail, simple_error};
use std::num::NonZeroU32;
use super::frame_buffer::FrameBufferTarget;
use super::super::binding::{Bindable, CommonBindingGuard};

/// Буфер кадра с кубической текстурой глубины (6 граней) для теней во все стороны
#[derive(Debug)]
pub struct CubemapDepthBuffer {
    /// Идентификатор
    id: FrameBufferId,
    frame_buffer_opengl_id: NonZeroU32,
    depth_cubemap_opengl_id: NonZeroU32,
    /// Размер текстуры
    size: u32,
    /// Отправитель команд OpenGL
    render_producer: RenderQueueCommandProducer,
}
impl Bindable for CubemapDepthBuffer {
    type BindingValue = u32;

    type BindingTarget = FrameBufferTarget;

    fn get_previous_binding(
        context: &mut OpenGlContext<'_>,
        target: Self::BindingTarget,
    ) -> SimpleResult<Self::BindingValue> {
        context.ensure_current()?;

        let mut previous_id = 0;
        unsafe {
            gl::GetIntegerv(target.to_binding_param(), &mut previous_id);
        }
        Ok(previous_id as u32)
    }

    fn bind_value(
        context: &mut OpenGlContext<'_>,
        binding: Self::BindingValue,
        target: Self::BindingTarget,
    ) -> SimpleResult<()> {
        context.ensure_current()?;

        unsafe {
            gl::BindFramebuffer(target as u32, binding);
        }
        Ok(())
    }

    fn get_binding_value(
        &self,
        _: Self::BindingTarget,
        context: &OpenGlContext,
    ) -> SimpleResult<Self::BindingValue> {
        context.ensure_current()?;
        let descriptor = context
            .get_handlers_registry()
            .get_frame_buffers_mapper()
            .get_native_descriptor(self.id)
            .ok_or_else(|| simple_error!("Frame buffer {} not found", self.id))?;
        Ok(descriptor.get_frame_buffer_id().get())
    }
}
impl CubemapDepthBuffer {
    fn init(context: &mut OpenGlContext, size: u32) -> SimpleResult<(FrameBufferId, NonZeroU32, NonZeroU32)> {
        context.ensure_current()?;

        if size == 0 {
            bail!("CubemapDepthBuffer size must be greater than 0");
        }
        let gl_size = i32::try_from(size).map_err(|err| simple_error!(err.to_string()))?;
        let max_size = context.get_limits().get_max_cube_map_texture_size();
        if gl_size > max_size {
            bail!(
                "Cubemap depth size {}px exceeds GPU limit {}px",
                size,
                max_size
            );
        }

        let id = FrameBufferId::next();

        let mut rollbacker = Rollbacker::new();

        // 1. Создаём кубическую текстуру глубины
        let mut tex_raw = 0;
        unsafe {
            gl::GenTextures(1, &mut tex_raw);
        }
        let tex_id = NonZeroU32::new(tex_raw)
            .ok_or_else(|| simple_error!("Failed to create depth cubemap texture"))?;
        rollbacker.add_step(move || unsafe {
            gl::DeleteTextures(1, &tex_id.get());
        });

        unsafe {
            gl::BindTexture(gl::TEXTURE_CUBE_MAP, tex_id.get());
            for face in 0..6u32 {
                gl::TexImage2D(
                    gl::TEXTURE_CUBE_MAP_POSITIVE_X + face,
                    0,
                    gl::DEPTH_COMPONENT24 as i32,
                    gl_size,
                    gl_size,
                    0,
                    gl::DEPTH_COMPONENT,
                    gl::FLOAT,
                    std::ptr::null(),
                );
            }
            gl::TexParameteri(gl::TEXTURE_CUBE_MAP, gl::TEXTURE_MAG_FILTER, gl::NEAREST as i32);
            gl::TexParameteri(gl::TEXTURE_CUBE_MAP, gl::TEXTURE_MIN_FILTER, gl::NEAREST as i32);
            gl::TexParameteri(gl::TEXTURE_CUBE_MAP, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE as i32);
            gl::TexParameteri(gl::TEXTURE_CUBE_MAP, gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE as i32);
            gl::TexParameteri(gl::TEXTURE_CUBE_MAP, gl::TEXTURE_WRAP_R, gl::CLAMP_TO_EDGE as i32);
            gl::BindTexture(gl::TEXTURE_CUBE_MAP, 0);
        }

        // 2. Создаём FBO и прикрепляем все 6 граней сразу для рендера через Geometry Shader
        let mut fbo_raw = 0;
        unsafe {
            gl::GenFramebuffers(1, &mut fbo_raw);
        }
        let fbo_id = NonZeroU32::new(fbo_raw)
            .ok_or_else(|| simple_error!("Failed to create framebuffer for depth cubemap"))?;
        rollbacker.add_step(move || unsafe {
            gl::DeleteFramebuffers(1, &fbo_id.get());
        });

        let mut prev_fbo = 0;
        unsafe {
            gl::GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut prev_fbo);
            gl::BindFramebuffer(gl::DRAW_FRAMEBUFFER, fbo_id.get());
            gl::FramebufferTexture(
                gl::DRAW_FRAMEBUFFER,
                gl::DEPTH_ATTACHMENT,
                tex_id.get(),
                0,
            );
            gl::DrawBuffer(gl::NONE);
            gl::ReadBuffer(gl::NONE);

            let status = gl::CheckFramebufferStatus(gl::DRAW_FRAMEBUFFER);
            gl::BindFramebuffer(gl::DRAW_FRAMEBUFFER, prev_fbo as u32);

            if status != gl::FRAMEBUFFER_COMPLETE {
                bail!("CubemapDepthBuffer is incomplete (status: 0x{status:04x})");
            }
        }

        context.get_errors_manager().check_errors()?;
        rollbacker.clear();

        Ok((id, fbo_id, tex_id))
    }

    /// Асинхронно создать кубический буфер глубины
    pub async fn try_new(
        render_producer: RenderQueueCommandProducer,
        size: u32,
    ) -> SimpleResult<Self> {
        let task = render_producer.publish(move |context: &mut OpenGlContext| {
            Self::init(context, size)
        });
        let (id, frame_buffer_opengl_id, depth_cubemap_opengl_id) = task.await??;

        Ok(Self {
            id,
            frame_buffer_opengl_id,
            depth_cubemap_opengl_id,
            size,
            render_producer,
        })
    }

    /// Размер грани кубической текстуры в пикселях
    pub fn get_size(&self) -> u32 {
        self.size
    }

    /// Привязать буфер кадра для записи глубины (без авто-восстановления)
    pub fn bind_without_restore(&self, context: &mut OpenGlContext) -> SimpleResult<()> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        // Если FrameBufferManager хранит текущий FBO, привязываем через него;
        // если метод приватный для frame_buffer.rs — замените на вызов этого метода:
        unsafe {
            gl::BindFramebuffer(gl::DRAW_FRAMEBUFFER, self.frame_buffer_opengl_id.get());
        }

        Ok(())
    }

    /// Привязать кубическую текстуру глубины к текстурному слоту для чтения в шейдере
    pub fn bind_texture<'guard, 'native>(
        &self,
        context: &'guard mut OpenGlContext<'native>,
        unit: TextureUnit,
    ) -> SimpleResult<TextureBindingGuard<'guard, 'native>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        TextureBindingGuard::try_new(
            context,
            MipmappedTextureTarget::TextureCubeMap.into(),
            self.depth_cubemap_opengl_id,
            unit,
        )
    }
}

impl Drop for CubemapDepthBuffer {
    fn drop(&mut self) {
        let fbo_id = self.frame_buffer_opengl_id;
        let tex_id = self.depth_cubemap_opengl_id;
        let context_id: OpenGlContextId = self.render_producer.get_context_id();

        let _ = self.render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
            context.ensure_same(context_id)?;
            context.ensure_current()?;
            unsafe {
                gl::DeleteFramebuffers(1, &fbo_id.get());
                gl::DeleteTextures(1, &tex_id.get());
            }
            Ok(())
        });
    }
}


