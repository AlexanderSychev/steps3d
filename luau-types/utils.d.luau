--[[ Статус инициализации GPU ]]
export type GpuInitStatus = {
  --[[ Тип статуса ]]
  state: "pending" | "ready" | "failed",
  --[[ Ошибки GPU ]]
  errors: { string },
}

--[[ Кольцевой счётчик (обычно нужен для подсчёта кадров) ]]
declare extern type RingCounter with
  --[[ Текущее значение ]]
  current: number
  --[[ Максимальное значение ]]
  max: number
  --[[ Увеличить счётчик на 1, сбрасывая его при достижении максимума ]]
  function increment(self): ()
end

--[[ Логгер. В отличие от встроенного "print" пишет в лог движка и нормально работает с русским алфавитом. ]]
export type LoggerModule = {
  debug: (message: string) -> (),
  error: (message: string) -> (),
  info: (message: string) -> (),
  trace: (message: string) -> (),
  warn: (message: string) -> (),
};

--[[ Функции плавного изменения значения с использованием выбранной кривой ]]
export type Easing = {
  --[[ Линейная интерполяция ]]
  Linear: (t: number) -> number,
  --[[ Квадратичная кривая с ускорением ]]
  QuadIn: (t: number) -> number,
  --[[ Квадратичная кривая с замедлением ]]
  QuadOut: (t: number) -> number,
  --[[ Квадратичная кривая с ускорением и замедлением ]]
  QuadInOut: (t: number) -> number,
  --[[ Кубическая кривая с ускорением ]]
  CubicIn: (t: number) -> number,
  --[[ Кубическая кривая с замедлением ]]
  CubicOut: (t: number) -> number,
  --[[ Кубическая кривая с ускорением и замедлением ]]
  CubicInOut: (t: number) -> number,
  --[[ Синусоидальная кривая с ускорением ]]
  SineInOut: (t: number) -> number,
  --[[ Кривая с отскоком в конце ]]
  BackOut: (t: number) -> number,
}

--[[ Таймер для измерения времени выполнения операций ]]
declare extern type ExecutionTimer with
  --[[ Завершает измерение и выводит затраченное время в лог ]]
  function finish(self): ()
end

--[[ Дополнительные утилиты ]]
export type UtilsModule = {
  --[[ Ожидать следующий кадр ]]
  wait_frame: () -> (),
  --[[
    Запустить независимую фоновую корутину (задачу)
    @param callback Функция с циклом поведения объекта
  ]]
  spawn: (callback: () -> ()) -> (),
  --[[ Получить текущее время в секундах с плавающей точкой (используется таймер Rust) ]]
  time: () -> number,
  --[[ Функции плавного изменения значения с использованием выбранной кривой ]]
  Easing: Easing,
  --[[ Логгер ]]
  Logger: LoggerModule,
  --[[ Статические методы кольцевого счетчика ]]
  RingCounter: {
    --[[ Создать новый кольцевой счетчик ]]
    new: (max: number?) -> RingCounter
  },
  ExecutionTimer: {
    --[[
      Создаёт новый таймер с указанным именем операции
      @param name Имя операции
    ]]
    new: (name: string) -> ExecutionTimer
  }
}
