//! Очередь команд OpenGL

use super::context::OpenGlContext;
use super::handles::OpenGlContextId;
use simple_error::{SimpleResult, simple_error};
use std::future::Future;
use std::pin::Pin;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, Waker};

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

/// Внутреннее общее состояние задачи рендерера
#[derive(Debug)]
struct TaskState<T> {
    result: OnceLock<SimpleResult<T>>,
    wakers: Mutex<Vec<Waker>>,
}

impl<T> TaskState<T> {
    fn new() -> Self {
        Self {
            result: OnceLock::new(),
            wakers: Mutex::new(Vec::new()),
        }
    }

    /// Записать результат и разбудить все ожидающие Future
    fn complete(&self, res: SimpleResult<T>) {
        if self.result.set(res).is_ok() {
            let wakers = {
                let mut registered = self
                    .wakers
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                std::mem::take(&mut *registered)
            };
            for waker in wakers {
                waker.wake();
            }
        }
    }
}

/// Дескриптор задания для рендерера.
/// Поддерживает как синхронный поллинг (`try_get`), так и асинхронное ожидание (`.await`).
#[derive(Debug, Clone)]
pub struct RenderTaskHandle<T> {
    state: Arc<TaskState<T>>,
}

impl<T> RenderTaskHandle<T> {
    /// Неблокирующая проверка результата (полностью совместима с существующим кодом)
    pub fn try_get(&self) -> Option<&SimpleResult<T>> {
        self.state.result.get()
    }

    /// Блокирующее ожидание результата (только для синхронных фоновых потоков!)
    pub fn wait(&self) -> &SimpleResult<T> {
        self.state.result.wait()
    }

    /// Вспомогательный конструктор для сразу проваленной задачи
    fn failed(message: &str) -> Self {
        let state = Arc::new(TaskState::new());
        state.complete(Err(simple_error!(message)));
        Self { state }
    }
}

/// Позволяет ожидать завершения команды OpenGL через `.await`.
/// Возвращает `SimpleResult<T>`, клонируя результат (если `T: Clone`).
impl<T: Clone> Future for RenderTaskHandle<T> {
    type Output = SimpleResult<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // 1. Быстрый путь: результат уже готов
        if let Some(res) = self.state.result.get() {
            return Poll::Ready(res.clone());
        }

        // Регистрируем Waker и повторно проверяем результат под той же блокировкой,
        // что использует complete() при извлечении ожидающих задач. Это исключает
        // потерю пробуждения между проверкой и возвратом Pending.
        let mut wakers = self
            .state
            .wakers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(res) = self.state.result.get() {
            return Poll::Ready(res.clone());
        }
        if !wakers.iter().any(|waker| waker.will_wake(cx.waker())) {
            wakers.push(cx.waker().clone());
        }
        Poll::Pending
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
    context_id: OpenGlContextId,
    producer: Sender<Box<dyn ErasedRenderCommand>>,
}

impl RenderQueueCommandProducer {
    pub(in crate::opengl) fn new(
        context_id: OpenGlContextId,
        producer: Sender<Box<dyn ErasedRenderCommand>>,
    ) -> Self {
        Self {
            context_id,
            producer,
        }
    }

    pub fn get_context_id(&self) -> OpenGlContextId {
        self.context_id
    }

    /// Отправить пустую команду-заглушку
    pub fn stub(&self) -> RenderTaskHandle<SimpleResult<()>> {
        self.publish(|_: &mut OpenGlContext| Ok(()))
    }

    /// Отправить команду в очередь. Возвращает хендл, который можно опрашивать или ожидать через `.await`.
    pub fn publish<C>(&self, command: C) -> RenderTaskHandle<C::Output>
    where
        C: RenderCommand,
    {
        let state = Arc::new(TaskState::new());
        let state_for_worker = Arc::clone(&state);
        let boxed_cmd = Box::new(command);

        let erased = Box::new(move |context: &mut OpenGlContext| {
            let output = boxed_cmd.execute(context);
            state_for_worker.complete(Ok(output));
        });

        if let Err(err) = self.producer.send(erased) {
            log::error!(
                "Failed to send command to OpenGL context {:?}: {}",
                self.context_id,
                err
            );
            return RenderTaskHandle::failed("OpenGL context has been destroyed");
        }

        RenderTaskHandle { state }
    }
}

/// Очередь команд рендеринга
#[derive(Debug)]
pub struct RenderQueue {
    context_id: OpenGlContextId,
    consumer: Receiver<Box<dyn ErasedRenderCommand>>,
    producer: Sender<Box<dyn ErasedRenderCommand>>,
}

impl RenderQueue {
    pub(in crate::opengl) fn new(context_id: OpenGlContextId) -> Self {
        let (producer, consumer) = std::sync::mpsc::channel();
        Self {
            context_id,
            consumer,
            producer,
        }
    }

    pub(in crate::opengl) fn take_producer(&self) -> RenderQueueCommandProducer {
        RenderQueueCommandProducer::new(self.context_id, self.producer.clone())
    }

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

    pub(in crate::opengl) fn try_recv_command(&self) -> Option<Box<dyn ErasedRenderCommand>> {
        self.consumer.try_recv().ok()
    }
}

/// Снимок статуса инициализации GPU-ресурса или группы ресурсов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuInitStatus {
    Pending,
    Ready,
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
        let state = Arc::new(TaskState::new());
        state.complete(result);
        RenderTaskHandle { state }
    }

    #[test]
    fn status_distinguishes_pending_queue_and_initialization_errors() {
        let pending = RenderTaskHandle {
            state: Arc::new(TaskState::new()),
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
    fn awaiting_task_wakes_registered_executor() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::task::{Wake, Waker};

        #[derive(Debug)]
        struct WakeCounter(AtomicUsize);

        impl Wake for WakeCounter {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }

            fn wake_by_ref(self: &Arc<Self>) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let state = Arc::new(TaskState::new());
        let mut handle = RenderTaskHandle {
            state: Arc::clone(&state),
        };
        let counter = Arc::new(WakeCounter(AtomicUsize::new(0)));
        let waker = Waker::from(counter.clone());
        let mut context = Context::from_waker(&waker);

        assert!(matches!(
            Pin::new(&mut handle).poll(&mut context),
            Poll::Pending
        ));
        state.complete(Ok(()));

        assert!(counter.0.load(Ordering::SeqCst) > 0);
        assert!(matches!(
            Pin::new(&mut handle).poll(&mut context),
            Poll::Ready(Ok(()))
        ));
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
