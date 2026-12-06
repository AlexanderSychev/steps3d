--[[ Статус инициализации GPU ]]
export type GpuInitStatus = {
  --[[ Тип статуса ]]
  state: "pending" | "ready" | "failed",
  --[[ Ошибки GPU ]]
  errors: { string },
}

--[[ Дополнительные утилиты ]]
export type UtilsModule = {
  --[[ Получить статус инициализации GPU ]]
  get_gpu_init_status: () -> GpuInitStatus,
  --[[ Получить текущее время в секундах с плавающей точкой (используется таймер Rust) ]]
  time: () -> number,
  --[[
    Перевести градусы в радианы
    @param degrees Значение угла в градусах
  ]]
  degrees_to_radians: (degrees: number) -> number,
  --[[
    Перевести радианы в градусы
    @param radians Значение угла в радианах
  ]]
  radians_to_degrees: (radians: number) -> number,
}
