#version 330 core

const int MAX_LIGHTS = 16;

const int LIGHT_DIRECTIONAL = 0;
const int LIGHT_POINT       = 1;
const int LIGHT_SPOT        = 2;

struct Light {
  int type;
  vec3 position;
  vec3 direction;
  vec3 color;
  float range;
  float inner_cos;
  float outer_cos;
};

in vec3 frag_world_pos;
in vec2 frag_tex_coords;
in mat3 frag_tbn;
in vec3 frag_view_dir;

uniform sampler2D diffuse_texture; // Базовый цвет (sRGB)
uniform sampler2D normal_map;      // Карта нормалей (Linear)
uniform sampler2D specular_map;    // Карта бликов (Linear)
uniform sampler2D ambient_map;     // Карта фонового затенения AO (Linear)

uniform vec4 object_color;
uniform vec3 ambient_color;
uniform bool use_cubemap;
uniform samplerCube cubemap;
uniform float reflection_strength;
uniform vec4 reflection_tint;
uniform vec4 specular_color;
uniform float specular_strength;
uniform float shininess;

uniform int lights_count;
uniform Light lights[MAX_LIGHTS];

out vec4 out_color;

vec3 evaluate_light(
  Light light,
  vec3 normal,
  vec3 world_pos,
  vec3 view_dir,
  vec3 albedo,
  float spec_mask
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

  // Блик Блинна—Фонга с учётом карты бликов
  vec3 specular = vec3(0.0);
  float effective_spec = specular_strength * spec_mask;
  if (diff > 0.0 && effective_spec > 0.0) {
    vec3 half_dir = normalize(to_light + view_dir);
    float spec_angle = max(dot(normal, half_dir), 0.0);
    float spec = pow(spec_angle, max(shininess, 1.0));
    specular = spec * effective_spec * specular_color.rgb;
  }

  return (diffuse + specular) * light.color * attenuation;
}

void main() {
  // 1. Нормаль из карты нормалей (из касательного пространства в мировое)
  vec3 tangent_normal = texture(normal_map, frag_tex_coords).xyz * 2.0 - 1.0;
  // Примечание: если рельеф выглядит «вдавленным» (DirectX-формат карты нормалей), раскомментируйте строку ниже:
  // tangent_normal.y = -tangent_normal.y;
  vec3 normal = normalize(frag_tbn * tangent_normal);

  vec3 view_dir = normalize(frag_view_dir);

  // 2. Сэмплируем текстуры материала
  vec4 tex_sample = texture(diffuse_texture, frag_tex_coords);
  vec3 albedo = tex_sample.rgb * object_color.rgb;
  float ao = texture(ambient_map, frag_tex_coords).r;
  float spec_mask = texture(specular_map, frag_tex_coords).r;

  // 3. Прямое освещение (Ламберт + Блинн—Фонг) и фоновый свет с учётом AO
  vec3 lit_color = ambient_color * albedo * ao;
  int count = clamp(lights_count, 0, MAX_LIGHTS);
  for (int i = 0; i < count; ++i) {
    lit_color += evaluate_light(lights[i], normal, frag_world_pos, view_dir, albedo, spec_mask);
  }

  vec3 final_linear_color = lit_color;

  // 4. Зеркальное отражение окружения (уже с рельефной нормалью!)
  if (use_cubemap) {
    vec3 reflect_dir = reflect(-view_dir, normal);
    vec3 env_color = texture(cubemap, reflect_dir).rgb;

    vec3 reflection = env_color * reflection_tint.rgb;
    float reflection_weight = clamp(reflection_strength, 0.0, 1.0);
    final_linear_color = mix(lit_color, reflection, reflection_weight);
  }

  // 5. Линейное пространство -> sRGB
  vec3 srgb = pow(max(final_linear_color, vec3(0.0)), vec3(1.0 / 2.2));
  out_color = vec4(srgb, tex_sample.a * object_color.a);
}
