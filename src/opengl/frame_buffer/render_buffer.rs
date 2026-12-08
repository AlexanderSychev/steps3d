//! Буфер отрисовки

use super::super::context::OpenGlContext;
use super::super::handles::FrameBufferId;
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use simple_error::{simple_error, SimpleResult};
use std::num::NonZeroU32;

/// Буфер отрисовки
pub struct RenderBuffer {
    /// Идентификатор буфера
    id: FrameBufferId,
    /// Дескриптор задания инициализации буфера
    init_handle: RenderTaskHandle<SimpleResult<()>>,
}
impl RenderBuffer {
    pub fn try_new(render_producer: RenderQueueCommandProducer) -> SimpleResult<Self> {
        let id = FrameBufferId::next();

        let init_handle = render_producer.publish(move || {

        })

        Ok(Self {
            id,
            init_handle,
        })
    }
}
