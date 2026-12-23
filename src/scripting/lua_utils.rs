//! Утилиты для Lua-скриптов
use crate::utils::{Easing, ExecutionTimer};
use getset::CopyGetters;
use mlua::{Function, Lua, Result as LuaResult, Table, UserData, UserDataFields, UserDataMethods};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use strum::VariantArray;
use tokio::sync::watch;
use tokio::task::{JoinHandle, spawn_local};

/// Кольцевой счетчик (обычно, нужен для подсчета кадров)
#[derive(Debug, CopyGetters)]
pub struct LuaRingCounter {
    /// Текущее значение
    #[getset(get_copy = "pub with_prefix")]
    current: u64,
    /// Максимальное значение
    #[getset(get_copy = "pub with_prefix")]
    max: u64,
}
impl LuaRingCounter {
    pub fn new(maybe_max: Option<u64>) -> Self {
        let max = maybe_max.unwrap_or(u64::MAX);
        Self { current: 0, max }
    }

    /// Увеличивает счетчик на 1, сбрасывая его при достижении максимума
    pub fn increment(&mut self) {
        if self.current == self.max {
            self.current = 0;
        } else {
            self.current += 1;
        }
    }

    fn create_static_methods(lua: &Lua) -> LuaResult<Table> {
        let counter_table = lua.create_table()?;
        counter_table.set(
            "new",
            lua.create_function(|_, maybe_max: Option<u64>| Ok(LuaRingCounter::new(maybe_max)))?,
        )?;
        Ok(counter_table)
    }
}
impl UserData for LuaRingCounter {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("current", |_, this| Ok(this.current));
        fields.add_field_method_get("max", |_, this| Ok(this.max));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("increment", |_, this, ()| {
            this.increment();
            Ok(())
        });
    }
}

/// Создаёт таблицу с функциями логирования для Lua-скриптов
fn create_logger(lua: &Lua) -> LuaResult<Table> {
    let logger = lua.create_table()?;

    logger.set(
        "debug",
        lua.create_function(|_, msg: String| {
            log::debug!("[LUAU] {}", msg);
            Ok(())
        })?,
    )?;
    logger.set(
        "error",
        lua.create_function(|_, msg: String| {
            log::error!("[LUAU] {}", msg);
            Ok(())
        })?,
    )?;
    logger.set(
        "info",
        lua.create_function(|_, msg: String| {
            log::info!("[LUAU] {}", msg);
            Ok(())
        })?,
    )?;
    logger.set(
        "trace",
        lua.create_function(|_, msg: String| {
            log::trace!("[LUAU] {}", msg);
            Ok(())
        })?,
    )?;
    logger.set(
        "warn",
        lua.create_function(|_, msg: String| {
            log::warn!("[LUAU] {}", msg);
            Ok(())
        })?,
    )?;

    Ok(logger)
}

async fn wait_for_frame(
    mut frame_rx: watch::Receiver<f64>,
    cancel_requested: Arc<AtomicBool>,
) -> LuaResult<f64> {
    if cancel_requested.load(Ordering::Acquire) {
        return Err(mlua::Error::RuntimeError(
            "Script execution cancelled".to_string(),
        ));
    }

    frame_rx
        .changed()
        .await
        .map_err(|_| mlua::Error::RuntimeError("Render loop closed".to_string()))?;

    if cancel_requested.load(Ordering::Acquire) {
        return Err(mlua::Error::RuntimeError(
            "Script execution cancelled".to_string(),
        ));
    }

    // Each call owns an independent receiver subscribed at call time, so calls
    // wait for the next frame without replaying stale changes or competing with
    // other script tasks.
    Ok(*frame_rx.borrow_and_update())
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ScriptTaskOutcome {
    Succeeded,
    Failed(String),
    Cancelled,
}

#[derive(Debug)]
struct ScriptTaskState {
    id: u64,
    outcome: watch::Sender<Option<ScriptTaskOutcome>>,
    awaited: AtomicBool,
}

impl ScriptTaskState {
    fn new(id: u64) -> Arc<Self> {
        let (outcome, _) = watch::channel(None);
        Arc::new(Self {
            id,
            outcome,
            awaited: AtomicBool::new(false),
        })
    }

    fn complete(&self, outcome: ScriptTaskOutcome) {
        if let ScriptTaskOutcome::Failed(message) = &outcome
            && !self.awaited.load(Ordering::Acquire)
        {
            log::error!("Luau spawned task {} failed: {}", self.id, message);
        }
        self.outcome.send_replace(Some(outcome));
    }
}

#[derive(Debug, Clone)]
struct LuaTaskHandle {
    state: Arc<ScriptTaskState>,
}

impl UserData for LuaTaskHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("is_finished", |_, this, ()| {
            Ok(this.state.outcome.borrow().is_some())
        });
        methods.add_async_method("await", |_, this, ()| {
            let state = Arc::clone(&this.state);
            state.awaited.store(true, Ordering::Release);
            let mut outcome_rx = state.outcome.subscribe();
            async move {
                loop {
                    if let Some(outcome) = outcome_rx.borrow_and_update().clone() {
                        return match outcome {
                            ScriptTaskOutcome::Succeeded => Ok(()),
                            ScriptTaskOutcome::Failed(message) => {
                                Err(mlua::Error::RuntimeError(message))
                            }
                            ScriptTaskOutcome::Cancelled => Err(mlua::Error::RuntimeError(
                                "Script task was cancelled".to_string(),
                            )),
                        };
                    }
                    outcome_rx.changed().await.map_err(|_| {
                        mlua::Error::RuntimeError("Script task result channel closed".to_string())
                    })?;
                }
            }
        });
    }
}

#[derive(Debug, Default)]
pub(super) struct ScriptTaskGroup {
    accepting: bool,
    next_id: u64,
    joins: Vec<JoinHandle<()>>,
}

impl ScriptTaskGroup {
    pub(super) fn new() -> Self {
        Self {
            accepting: true,
            ..Self::default()
        }
    }
    fn spawn(
        &mut self,
        func: Function,
        cancel_children: Arc<AtomicBool>,
    ) -> LuaResult<LuaTaskHandle> {
        if !self.accepting {
            return Err(mlua::Error::RuntimeError(
                "Script task group is shutting down".to_string(),
            ));
        }

        self.joins.retain(|join| !join.is_finished());
        self.next_id += 1;
        let state = ScriptTaskState::new(self.next_id);
        let state_for_task = Arc::clone(&state);
        let join = spawn_local(async move {
            let mut completion = TaskCompletionGuard {
                state: Arc::clone(&state_for_task),
                completed: false,
            };
            let outcome = match func.call_async::<()>(()).await {
                Ok(()) => ScriptTaskOutcome::Succeeded,
                Err(_) if cancel_children.load(Ordering::Acquire) => ScriptTaskOutcome::Cancelled,
                Err(err) => ScriptTaskOutcome::Failed(err.to_string()),
            };
            completion.finish(outcome);
        });
        self.joins.push(join);

        Ok(LuaTaskHandle { state })
    }

    pub(super) async fn cancel_and_join(
        group: Rc<RefCell<Self>>,
        cancel_children: Arc<AtomicBool>,
    ) {
        let joins = {
            let mut group = group.borrow_mut();
            group.accepting = false;
            std::mem::take(&mut group.joins)
        };
        cancel_children.store(true, Ordering::Release);
        for join in &joins {
            join.abort();
        }
        for join in joins {
            if let Err(err) = join.await
                && !err.is_cancelled()
            {
                log::error!("Failed to join Luau spawned task: {err}");
            }
        }
    }
}

struct TaskCompletionGuard {
    state: Arc<ScriptTaskState>,
    completed: bool,
}

impl TaskCompletionGuard {
    fn finish(&mut self, outcome: ScriptTaskOutcome) {
        self.state.complete(outcome);
        self.completed = true;
    }
}

impl Drop for TaskCompletionGuard {
    fn drop(&mut self) {
        if !self.completed {
            self.state.complete(ScriptTaskOutcome::Cancelled);
        }
    }
}

/// Обёртка над [`ExecutionTimer`] для использования в Lua-скриптах
struct LuaExecutionTimer(ExecutionTimer);
impl LuaExecutionTimer {
    fn new(name: &str) -> Self {
        Self(ExecutionTimer::new(name))
    }

    /// Создать статические методы для `ExecutionTimer`
    fn create_static_methods(lua: &Lua) -> LuaResult<Table> {
        let result = lua.create_table()?;
        result.set(
            "new",
            lua.create_function(|_, name: String| Ok(LuaExecutionTimer::new(&name)))?,
        )?;
        result.set_readonly(true);
        Ok(result)
    }
}
impl UserData for LuaExecutionTimer {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("finish", |_, this, ()| {
            this.0.finish();
            Ok(())
        });
    }
}

/// Создаёт таблицу с утилитами для Lua-скриптов
pub(super) fn create_utils_table(
    lua: &Lua,
    cancel_requested: Arc<AtomicBool>,
    frame_tx: watch::Sender<f64>,
    task_group: Rc<RefCell<ScriptTaskGroup>>,
    cancel_children: Arc<AtomicBool>,
) -> LuaResult<Table> {
    let start_instant = Instant::now();

    let utils = lua.create_table()?;

    let frame_tx_for_wait = frame_tx;
    let cancel_for_frame = Arc::clone(&cancel_requested);
    utils.set(
        "wait_frame",
        lua.create_async_function(move |_, ()| {
            wait_for_frame(frame_tx_for_wait.subscribe(), Arc::clone(&cancel_for_frame))
        })?,
    )?;
    utils.set(
        "spawn",
        lua.create_function(move |_, func: Function| {
            task_group
                .borrow_mut()
                .spawn(func, Arc::clone(&cancel_children))
        })?,
    )?;
    utils.set("Logger", create_logger(&lua)?)?;
    utils.set("RingCounter", LuaRingCounter::create_static_methods(&lua)?)?;
    utils.set(
        "ExecutionTimer",
        LuaExecutionTimer::create_static_methods(&lua)?,
    )?;
    utils.set(
        "time",
        lua.create_function(move |_, ()| Ok(start_instant.elapsed().as_secs_f64()))?,
    )?;

    let easing_table = lua.create_table()?;
    for easing in Easing::VARIANTS {
        let easing = *easing;
        easing_table.set(
            easing.to_string(),
            lua.create_function(move |_, value: f32| Ok(easing.sample(value)))?,
        )?;
    }
    utils.set("Easing", easing_table)?;

    Ok(utils)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::runtime::Builder;

    #[test]
    fn wait_frame_waits_for_a_new_frame_on_each_call() {
        let runtime = Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("Tokio runtime should be created");
        let (frame_tx, _frame_rx) = watch::channel(0.0);
        let cancel_requested = Arc::new(AtomicBool::new(false));

        tokio::task::LocalSet::new().block_on(&runtime, async {
            let first_waiter = tokio::task::spawn_local(wait_for_frame(
                frame_tx.subscribe(),
                Arc::clone(&cancel_requested),
            ));
            let second_waiter = tokio::task::spawn_local(wait_for_frame(
                frame_tx.subscribe(),
                Arc::clone(&cancel_requested),
            ));
            tokio::task::yield_now().await;
            frame_tx.send(1.0).expect("receiver should be alive");
            assert_eq!(first_waiter.await.unwrap().unwrap(), 1.0);
            assert_eq!(second_waiter.await.unwrap().unwrap(), 1.0);

            let mut next_waiter = tokio::task::spawn_local(wait_for_frame(
                frame_tx.subscribe(),
                Arc::clone(&cancel_requested),
            ));
            assert!(
                tokio::time::timeout(std::time::Duration::from_millis(10), &mut next_waiter,)
                    .await
                    .is_err()
            );

            frame_tx.send(2.0).expect("receiver should be alive");
            assert_eq!(next_waiter.await.unwrap().unwrap(), 2.0);
        });
    }

    #[test]
    fn awaiting_task_propagates_its_error() {
        let runtime = Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("Tokio runtime should be created");
        let lua = Lua::new();
        let state = ScriptTaskState::new(7);
        lua.globals()
            .set(
                "task",
                LuaTaskHandle {
                    state: Arc::clone(&state),
                },
            )
            .expect("task handle should be registered");

        tokio::task::LocalSet::new().block_on(&runtime, async {
            let state_for_task = Arc::clone(&state);
            tokio::task::spawn_local(async move {
                tokio::task::yield_now().await;
                state_for_task.complete(ScriptTaskOutcome::Failed("expected failure".into()));
            });

            let err = lua
                .load("task:await()")
                .exec_async()
                .await
                .expect_err("await should propagate the child task error");
            assert!(err.to_string().contains("expected failure"));
            assert!(state.awaited.load(Ordering::Acquire));
        });
    }

    #[test]
    fn spawned_task_error_propagates_through_lua_await() {
        let runtime = Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("Tokio runtime should be created");
        let lua = Lua::new();
        let function = lua
            .load("return function() error('spawned failure') end")
            .eval::<Function>()
            .expect("failing child function should be compiled");
        let group = Rc::new(RefCell::new(ScriptTaskGroup::new()));
        let cancel_children = Arc::new(AtomicBool::new(false));

        tokio::task::LocalSet::new().block_on(&runtime, async {
            let task = group
                .borrow_mut()
                .spawn(function, Arc::clone(&cancel_children))
                .expect("task should be spawned");
            let task_state = Arc::clone(&task.state);
            lua.globals()
                .set("task", task)
                .expect("task handle should be registered");

            let err = lua
                .load("task:await()")
                .exec_async()
                .await
                .expect_err("task:await should propagate the child's error");
            assert!(err.to_string().contains("spawned failure"));
            assert!(task_state.awaited.load(Ordering::Acquire));
            assert!(matches!(
                task_state.outcome.borrow().as_ref(),
                Some(ScriptTaskOutcome::Failed(message)) if message.contains("spawned failure")
            ));

            ScriptTaskGroup::cancel_and_join(Rc::clone(&group), Arc::clone(&cancel_children)).await;
        });
    }

    #[test]
    fn task_group_cancels_children_when_shutdown_starts() {
        let runtime = Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("Tokio runtime should be created");
        let lua = Lua::new();
        let blocker = lua
            .create_async_function(|_, ()| async {
                std::future::pending::<()>().await;
                Ok(())
            })
            .expect("async blocker should be created");
        lua.globals()
            .set("block", blocker)
            .expect("blocker should be registered");
        let function = lua
            .load("return function() block() end")
            .eval::<Function>()
            .expect("child function should be compiled");
        let group = Rc::new(RefCell::new(ScriptTaskGroup::new()));
        let cancel_children = Arc::new(AtomicBool::new(false));

        let task = tokio::task::LocalSet::new().block_on(&runtime, async {
            let task = group
                .borrow_mut()
                .spawn(function, Arc::clone(&cancel_children))
                .expect("task should be spawned");
            tokio::task::yield_now().await;
            ScriptTaskGroup::cancel_and_join(Rc::clone(&group), Arc::clone(&cancel_children)).await;
            task
        });

        assert!(cancel_children.load(Ordering::Acquire));
        assert_eq!(
            task.state.outcome.borrow().as_ref(),
            Some(&ScriptTaskOutcome::Cancelled)
        );
    }
}
