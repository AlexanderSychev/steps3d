//! Очередь команд OpenGL

use super::context::{OpenGlContext, OpenGlContextId};
use simple_error::{SimpleResult, simple_error};
use std::sync::mpsc::{Receiver, Sender};

/// Команда для рендерера OpenGL
pub trait RenderCommand: Send + 'static {
    /// Выполнить команду
    fn execute(self: Box<Self>, context: &mut OpenGlContext) -> SimpleResult<()>;
}

/// Реализация RenderCommand для замыканий
impl<F> RenderCommand for F
where
    F: FnOnce(&mut OpenGlContext) -> SimpleResult<()> + Send + 'static,
{
    fn execute(self: Box<Self>, context: &mut OpenGlContext) -> SimpleResult<()> {
        (*self)(context)
    }
}

/// Отправитель команд OpenGL. В отличие от контекста, может быть использован из любого потока.
#[derive(Debug, Clone)]
pub struct RenderQueueCommandProducer {
    /// Идентификатор контекста OpenGL
    context_id: OpenGlContextId,
    /// Межпотоковый отправитель команд (что-то вроде "канала" из Go)
    producer: Sender<Box<dyn RenderCommand>>,
}
impl RenderQueueCommandProducer {
    /// Создать нового отправителя
    pub(in crate::opengl) fn new(
        context_id: OpenGlContextId,
        producer: Sender<Box<dyn RenderCommand>>,
    ) -> Self {
        Self {
            context_id,
            producer,
        }
    }

    /// Получить идентификатор контекста OpenGL
    pub fn get_context_id(&self) -> OpenGlContextId {
        self.context_id
    }

    /// Отправить команду в очередь. Возвращает булев флаг успешности отправки.
    /// Неуспешная отправка означает, что контекст-приемник уже "умер".
    pub fn publish(&self, command: Box<dyn RenderCommand>) -> bool {
        match self.producer.send(command) {
            Ok(_) => true,
            Err(err) => {
                log::error!(
                    "Failed to send command to OpenGL context {:?}: {}",
                    self.context_id,
                    err.to_string()
                );
                false
            }
        }
    }
}

/// Очередь команд рендеринга
#[derive(Debug)]
pub struct RenderQueue {
    /// Идентификатор контекста OpenGL
    context_id: OpenGlContextId,
    /// Межпотоковый получатель команд
    consumer: Receiver<Box<dyn RenderCommand>>,
    /// Межпотоковый отправитель команд
    producer: Sender<Box<dyn RenderCommand>>,
}
impl RenderQueue {
    /// Создать новую очередь команд
    pub(in crate::opengl) fn new(context_id: OpenGlContextId) -> Self {
        let (producer, consumer) = std::sync::mpsc::channel();
        Self {
            context_id,
            consumer,
            producer,
        }
    }

    /// Создать и вернуть отправителя команд
    pub(in crate::opengl) fn take_producer(&self) -> RenderQueueCommandProducer {
        RenderQueueCommandProducer::new(self.context_id, self.producer.clone())
    }

    /// Проверить, что очередь принадлежит указанному контексту
    pub(in crate::opengl) fn ensure_context(
        &self,
        context_id: OpenGlContextId,
    ) -> SimpleResult<()> {
        if self.context_id == context_id {
            Ok(())
        } else {
            Err(simple_error!(
                "Render queue context mismatch: expected {:?}, got {:?}",
                self.context_id,
                context_id
            ))
        }
    }

    /// Извлечь следующую команду, если очередь не пуста
    pub(in crate::opengl) fn try_recv_command(&self) -> Option<Box<dyn RenderCommand>> {
        self.consumer.try_recv().ok()
    }
}
