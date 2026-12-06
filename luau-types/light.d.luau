--[[ Параметры направленного источника света ]]
export type DirectionalLightParams = {
  --[[ Тип источника света ]]
  type: "directional",
  --[[ Интенсивность ]]
  intensity: number?,
  --[[ Интенсивность ]]
  color: Color?,
}

--[[ Параметры точечного источника света ]]
export type PointLightParams = {
  --[[ Тип источника света ]]
  type: "point",
  --[[ Интенсивность ]]
  intensity: number?,
  --[[ Радиус затухания ]]
  range: number?,
  --[[ Интенсивность ]]
  color: Color?,
}

--[[ Параметры прожектора ]]
export type SpotLightParams = {
  --[[ Тип источника света ]]
  type: "spot",
  --[[ Интенсивность ]]
  intensity: number?,
  --[[ Радиус затухания ]]
  range: number?,
  --[[ **Полный** угол внутреннего "конуса" (в радианах) ]]
  inner_angle: number?,
  --[[ **Полный** угол внешнего "конуса" (в радианах) ]]
  outer_angle: number?,
  --[[ Цвет ]]
  color: Color?,
}

--[[ Параметры источника света ]]
export type LightParams = DirectionalLightParams | PointLightParams | SpotLightParams

--[[ Источник света ]]
declare extern type Light extends Pivot with
  --[[ Тип источника света. Только для чтения. ]]
  type: "directional" | "point" | "spot"
  --[[ Интенсивность ]]
  intensity: number
  --[[ Цвет ]]
  color: Color
  --[[ Радиус затухания. Только для прожектора и точечного источника. ]]
  range: number
  --[[ **Полный** угол внутреннего "конуса" (в радианах). Только для прожектора. ]]
  inner_angle: number
  --[[ **Полный** угол внешнего "конуса" (в радианах). Только для прожектора ]]
  outer_angle: number
end

--[[ Модуль источников света ]]
export type LightModule = {
  --[[
    Добавить новый источник света
    @param params Параметры источника света
  ]]
  new: (params: LightParams) -> Light,
}
