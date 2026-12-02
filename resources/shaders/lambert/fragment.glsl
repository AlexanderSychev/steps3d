// Освещение по модели Ламберта: фрагментный шейдер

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

uniform sampler2D diffuse_texture; // Текстура
uniform vec4 object_color;         // Цвет объекта
uniform vec3 ambient_color;        // Цвет фонового освещения

uniform int lights_count;
uniform Light lights[MAX_LIGHTS];

out vec4 out_color;

vec3 evaluate_light(Light light, vec3 normal, vec3 world_pos, vec3 albedo) {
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

    // Затухание с плавным обнулением на границе range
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

  float diff = max(dot(normal, to_light), 0.0);
  return diff * light.color * albedo * attenuation;
}

void main() {
  vec3 normal = normalize(frag_normal);
  vec4 tex_sample = texture(diffuse_texture, frag_tex_coords);
  vec3 albedo = tex_sample.rgb * object_color.xyz;

  vec3 total_light = ambient_color * albedo;
  int count = clamp(lights_count, 0, MAX_LIGHTS);
  for (int i = 0; i < count; ++i) {
    total_light += evaluate_light(lights[i], normal, frag_world_pos, albedo);
  }

  // Линейное пространство -> sRGB
  vec3 srgb = pow(max(total_light, vec3(0.0)), vec3(1.0 / 2.2));
  out_color = vec4(srgb, tex_sample.a);
}
