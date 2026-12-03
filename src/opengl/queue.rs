//! Очередь команд OpenGL

use super::context::OpenGlContext;
use super::handles::OpenGlContextId;
use simple_error::{SimpleResult, simple_error};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, OnceLock};

/// Команда для рендерера OpenGL
pub trait RenderCommand: Send + 'static {
    /// Тип результата выполнения команды
    type Output: Send + Sync + 'static;

    /// Выполнить команду
    fn execute(self: Box<Self>, context: &mut OpenGlContext) -> Self::Output;
}

/// Реализация RenderCommand для замыканий
impl<F, T> RenderCommand for F
where
    F: FnOnce(&mut OpenGlContext) -> T + Send + 'static,
    T: Send + Sync + 'static,
{
    type Output = T;

    fn execute(self: Box<Self>, context: &mut OpenGlContext) -> T {
        (*self)(context)
    }
}

#[derive(Debug, Clone)]
pub struct RenderTaskHandle<T> {
    result: Arc<OnceLock<SimpleResult<T>>>,
}

impl<T> RenderTaskHandle<T> {
    /// Неблокирующая проверка результата
    pub fn try_get(&self) -> Option<&SimpleResult<T>> {
        self.result.get()
    }

    /// Блокирующее ожидание результата (только для фоновых потоков!)
    pub fn wait(&self) -> &SimpleResult<T> {
        self.result.wait()
    }

    /// Вспомогательный конструктор для сразу проваленной задачи
    fn failed(message: &str) -> Self {
        let slot = Arc::new(OnceLock::new());
        let _ = slot.set(Err(simple_error!(message)));
        Self { result: slot }
    }
}

/// Внутренний трейт для хранения разнотипных команд в одном канале mpsc
pub(in crate::opengl) trait ErasedRenderCommand: Send + 'static {
    fn execute_erased(self: Box<Self>, context: &mut OpenGlContext);
}

impl<F> ErasedRenderCommand for F
where
    F: FnOnce(&mut OpenGlContext) + Send + 'static,
{
    fn execute_erased(self: Box<Self>, context: &mut OpenGlContext) {
        (*self)(context);
    }
}

/// Отправитель команд OpenGL. В отличие от контекста, может быть использован из любого потока.
#[derive(Debug, Clone)]
pub struct RenderQueueCommandProducer {
    /// Идентификатор контекста OpenGL
    context_id: OpenGlContextId,
    /// Межпотоковый отправитель команд (что-то вроде "канала" из Go)
    producer: Sender<Box<dyn ErasedRenderCommand>>,
}
impl RenderQueueCommandProducer {
    /// Создать нового отправителя
    pub(in crate::opengl) fn new(
        context_id: OpenGlContextId,
        producer: Sender<Box<dyn ErasedRenderCommand>>,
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
    pub fn publish<C>(&self, command: C) -> RenderTaskHandle<C::Output>
    where
        C: RenderCommand,
    {
        let slot = Arc::new(OnceLock::new());
        let slot_for_worker = Arc::clone(&slot);
        let boxed_cmd = Box::new(command);

        // Стираем тип C::Output, сохраняя результат в OnceLock
        let erased = Box::new(move |context: &mut OpenGlContext| {
            let output = boxed_cmd.execute(context);
            let _ = slot_for_worker.set(Ok(output));
        });

        if let Err(err) = self.producer.send(erased) {
            log::error!(
                "Failed to send command to OpenGL context {:?}: {}",
                self.context_id,
                err
            );
            return RenderTaskHandle::failed("OpenGL context has been destroyed");
        }

        RenderTaskHandle { result: slot }
    }
}

/// Очередь команд рендеринга
#[derive(Debug)]
pub struct RenderQueue {
    /// Идентификатор контекста OpenGL
    context_id: OpenGlContextId,
    /// Межпотоковый получатель команд
    consumer: Receiver<Box<dyn ErasedRenderCommand>>,
    /// Межпотоковый отправитель команд
    producer: Sender<Box<dyn ErasedRenderCommand>>,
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
    pub(in crate::opengl) fn try_recv_command(&self) -> Option<Box<dyn ErasedRenderCommand>> {
        self.consumer.try_recv().ok()
    }
}
