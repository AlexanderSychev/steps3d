// Источники счета

// Типы источников
const int LIGHT_DIRECTIONAL = 0; // Удаленный и направленный источник света
const int LIGHT_POINT       = 1; // Точечный источник света
const int LIGHT_SPOT        = 2; // Прожектор

struct Light {
  int type;        // 0 = Directional, 1 = Point, 2 = Spot
  vec3 position;   // Мировая позиция (для Point и Spot)
  vec3 direction;  // Направление ЛУЧА света в мире (для Directional и Spot)
  vec3 color;      // Линейный RGB * intensity
  float range;     // Радиус затухания (для Point и Spot)
  float inner_cos; // cos(inner_angle * 0.5) для Spot
  float outer_cos; // cos(outer_angle * 0.5) для Spot
};
