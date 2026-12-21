// Диффузное освещение Ламберта и блики Блинна—Фонга: фрагментный шейдер

#version 330 core

// Максимальное число источников света
const int MAX_LIGHTS = 16;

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

in vec3 frag_world_pos;  // Мировая позиция вершины
in vec2 frag_tex_coords; // Текстурные координаты
in vec3 frag_normal;     // Нормаль в мировых координатах
in vec3 frag_view_dir;   //

uniform sampler2D diffuse_texture; // Текстура
uniform vec4 object_color;         // Цвет объекта
uniform vec3 ambient_color;        // Цвет фонового освещения
uniform bool use_cubemap;          // Использовать кубическую текстуру
uniform samplerCube cubemap;       // Кубическая текстура
uniform float reflection_strength; // Сила отражения в диапазоне [0, 1]
uniform vec4 reflection_tint;      // Тонировка отражения
uniform vec4 specular_color;       // Линейный RGB цвет блика
uniform float specular_strength;   // Множитель яркости блика
uniform float shininess;           // Показатель степени блика (>= 1.0)

uniform int lights_count;
uniform Light lights[MAX_LIGHTS];

out vec4 out_color;

vec3 evaluate_light(
  Light light,
  vec3 normal,
  vec3 world_pos,
  vec3 view_dir,
  vec3 albedo
) {
  vec3 to_light;
  float attenuation = 1.0;

  if (light.type == LIGHT_DIRECTIONAL) {
    to_light = normalize(-light.direction);
  } else {
    vec3 offset = light.position - world_pos;
    float dist = length(offset);
    if (dist >= light.range) {
      return vec3(0.0);
    }
    to_light = offset / max(dist, 0.0001);

    float ratio = dist / light.range;
    float window = pow(clamp(1.0 - pow(ratio, 4.0), 0.0, 1.0), 2.0);
    attenuation = window / (1.0 + dist * dist);

    if (light.type == LIGHT_SPOT) {
      float theta = dot(-to_light, normalize(light.direction));
      float epsilon = max(light.inner_cos - light.outer_cos, 0.0001);
      float spot = clamp((theta - light.outer_cos) / epsilon, 0.0, 1.0);
      attenuation *= spot;
    }
  }

  // Диффузная составляющая (Ламберт)
  float diff = max(dot(normal, to_light), 0.0);
  vec3 diffuse = diff * albedo;

  // Блик Блинна—Фонга: степень от скалярного произведения нормали и полувектора.
  vec3 specular = vec3(0.0);
  if (diff > 0.0 && specular_strength > 0.0) {
    vec3 half_dir = normalize(to_light + view_dir);
    float spec_angle = max(dot(normal, half_dir), 0.0);
    float spec = pow(spec_angle, max(shininess, 1.0));
    specular = spec * specular_strength * specular_color.rgb;
  }

  return (diffuse + specular) * light.color * attenuation;
}

void main() {
  vec3 normal = normalize(frag_normal);
  vec3 view_dir = normalize(frag_view_dir); // Обязательно нормализуем после интерполяции

  // 1. Базовый цвет поверхности (альбедо)
  vec4 tex_sample = texture(diffuse_texture, frag_tex_coords);
  vec3 albedo = tex_sample.rgb * object_color.rgb;

  // 2. Прямое освещение (диффузная модель Ламберта + блики Блинна—Фонга) и фоновый свет
  vec3 lit_color = ambient_color * albedo;
  int count = clamp(lights_count, 0, MAX_LIGHTS);
  for (int i = 0; i < count; ++i) {
    lit_color += evaluate_light(lights[i], normal, frag_world_pos, view_dir, albedo);
  }

  vec3 final_linear_color = lit_color;

  // 3. Зеркальное отражение окружения
  if (use_cubemap) {
    // Вектор от камеры к фрагменту: -view_dir
    vec3 reflect_dir = reflect(-view_dir, normal);
    vec3 env_color = texture(cubemap, reflect_dir).rgb;

    // Отражение — отдельный слой: его оттенок и сила не зависят от albedo.
    vec3 reflection = env_color * reflection_tint.rgb;
    float reflection_weight = clamp(reflection_strength, 0.0, 1.0);
    final_linear_color = mix(lit_color, reflection, reflection_weight);
  }

  // 4. Линейное пространство -> sRGB
  vec3 srgb = pow(max(final_linear_color, vec3(0.0)), vec3(1.0 / 2.2));
  out_color = vec4(srgb, tex_sample.a * object_color.a);
}
