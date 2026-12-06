--[[ Параметры функции-конструктора камеры ]]
export type CameraCreateParams = {
  --[[ Угол обзора в радианах ]]
  field_of_view: number?,
  --[[ Ближняя плоскость отсечения ]]
  near: number?,
  --[[ Дальняя плоскость отсечения ]]
  far: number?,
  --[[ Сделать камеру активной ]]
  active: boolean?,
}

--[[ Камера ]]
declare extern type Camera extends Pivot with
  --[[ Угол обзора в радианах ]]
  field_of_view: number
  --[[ Ближняя плоскость отсечения ]]
  near: number
  --[[ Дальняя плоскость отсечения ]]
  far: number
  --[[ Сделать камеру текущей ]]
  function activate(self): ()
end

--[[ Модуль для работы с камерами ]]
export type CameraModule = {
  --[[
    Создать камеру
    @param params Параметры камеры
  ]]
  new: (params: CameraCreateParams?) -> Camera,
}
