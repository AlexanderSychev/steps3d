-- Устройства ввода

--[[ Кнопки мыши ]]
export type MouseButton = {
  Left: number,
  Middle: number,
  Right: number,
  X1: number,
  X2: number,
}

--[[ Клавиши клавиатуры ]]
export type KeyboardButton = {
  -- Буквы
  A: number,
  B: number,
  C: number,
  D: number,
  E: number,
  F: number,
  G: number,
  H: number,
  I: number,
  J: number,
  K: number,
  L: number,
  M: number,
  N: number,
  O: number,
  P: number,
  Q: number,
  R: number,
  S: number,
  T: number,
  U: number,
  V: number,
  W: number,
  X: number,
  Y: number,
  Z: number,
  -- Цифры верхнего ряда
  Num0: number,
  Num1: number,
  Num2: number,
  Num3: number,
  Num4: number,
  Num5: number,
  Num6: number,
  Num7: number,
  Num8: number,
  Num9: number,
  -- Управляющие клавиши и модификаторы
  Escape: number,
  Space: number,
  Return: number,
  Tab: number,
  Backspace: number,
  LShift: number,
  RShift: number,
  LCtrl: number,
  RCtrl: number,
  LAlt: number,
  RAlt: number,
  Up: number,
  Down: number,
  Left: number,
  Right: number,
  F1: number,
  F2: number,
  F3: number,
  F4: number,
  F5: number,
  F6: number,
  F7: number,
  F8: number,
  F9: number,
  F10: number,
  F11: number,
  F12: number,
}

--[[ Модуль устройств ввода ]]
export type InputModule = {
  --[[ SDL-коды кнопок мыши ]]
  MouseButton: MouseButton,
  --[[ SDL-коды клавиш клавиатуры ]]
  KeyboardButton: KeyboardButton,
  --[[ Получить изменения координат мыши ]]
  consume_mouse_delta: () -> Vector2D,
  --[[
    Проверить, нажата ли клавиша
    @param code Код клавишы (из `cranberry.input.MouseButton`)
  ]]
  is_key_pressed: (code: number) -> boolean,
  --[[
    Проверить, нажата ли кнопка мыши
    @param code Код кнопки (из `cranberry.input.MouseButton`)
  ]]
  is_mouse_button_pressed: (code: number) -> boolean,
}
