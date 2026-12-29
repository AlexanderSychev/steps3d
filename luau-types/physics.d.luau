--[[ Физический модуль ]]
export type PhysicsModule = {
  --[[ Задать вектор гравитации ]]
  set_gravity: (x: number, y: number, z: number) -> (),
  --[[ Обновить состояние физического мира ]]
  update_state: () -> (),
}
