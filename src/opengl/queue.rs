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

/// Дескриптор задания для рендерера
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

/// Снимок статуса инициализации GPU-ресурса или группы ресурсов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuInitStatus {
    /// Операция ещё не завершена: команда может ждать в очереди или выполняться.
    Pending,
    /// Инициализация завершилась успешно.
    Ready,
    /// Одна или несколько уже завершившихся операций завершились ошибкой.
    Failed(Vec<String>),
}

impl From<&RenderTaskHandle<SimpleResult<()>>> for GpuInitStatus {
    fn from(handle: &RenderTaskHandle<SimpleResult<()>>) -> Self {
        match handle.try_get() {
            None => Self::Pending,
            Some(Err(queue_error)) => Self::Failed(vec![queue_error.to_string()]),
            Some(Ok(Err(init_error))) => Self::Failed(vec![init_error.to_string()]),
            Some(Ok(Ok(()))) => Self::Ready,
        }
    }
}

impl GpuInitStatus {
    /// Агрегирует снимки статусов. Пустой набор считается готовым.
    /// Ошибка имеет приоритет над Pending: группа уже не сможет целиком стать Ready.
    /// В `Failed` входят только ошибки, наблюдаемые в этих снимках.
    pub fn aggregate(statuses: &[Self]) -> Self {
        let mut failures = Vec::new();
        let mut has_pending = false;

        for status in statuses {
            match status {
                Self::Pending => has_pending = true,
                Self::Ready => {}
                Self::Failed(messages) => failures.extend(messages.iter().cloned()),
            }
        }

        if !failures.is_empty() {
            Self::Failed(failures)
        } else if has_pending {
            Self::Pending
        } else {
            Self::Ready
        }
    }
}

#[cfg(test)]
mod gpu_init_status_tests {
    use super::*;

    fn handle_with_result(
        result: SimpleResult<SimpleResult<()>>,
    ) -> RenderTaskHandle<SimpleResult<()>> {
        let slot = Arc::new(OnceLock::new());
        let _ = slot.set(result);
        RenderTaskHandle { result: slot }
    }

    #[test]
    fn status_distinguishes_pending_queue_and_initialization_errors() {
        let pending = RenderTaskHandle {
            result: Arc::new(OnceLock::new()),
        };
        let queue_error = handle_with_result(Err(simple_error!("queue is closed")));
        let init_error = handle_with_result(Ok(Err(simple_error!("invalid texture size"))));

        assert_eq!(GpuInitStatus::from(&pending), GpuInitStatus::Pending);
        assert_eq!(
            GpuInitStatus::from(&queue_error),
            GpuInitStatus::Failed(vec!["queue is closed".to_string()])
        );
        assert_eq!(
            GpuInitStatus::from(&init_error),
            GpuInitStatus::Failed(vec!["invalid texture size".to_string()])
        );
        assert_eq!(
            GpuInitStatus::from(&handle_with_result(Ok(Ok(())))),
            GpuInitStatus::Ready
        );
    }

    #[test]
    fn aggregate_is_fail_fast_and_preserves_each_failure() {
        assert_eq!(GpuInitStatus::aggregate(&[]), GpuInitStatus::Ready);
        assert_eq!(
            GpuInitStatus::aggregate(&[GpuInitStatus::Ready, GpuInitStatus::Pending]),
            GpuInitStatus::Pending
        );
        assert_eq!(
            GpuInitStatus::aggregate(&[
                GpuInitStatus::Pending,
                GpuInitStatus::Failed(vec!["mesh failed".to_string()]),
                GpuInitStatus::Failed(vec!["texture failed".to_string()]),
            ]),
            GpuInitStatus::Failed(vec![
                "mesh failed".to_string(),
                "texture failed".to_string(),
            ])
        );
    }
}
