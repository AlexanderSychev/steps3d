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
in vec4 frag_light_space_pos;      // Позиция фрагмента в пространстве цвета для протяженного источника
in vec4 frag_spot_light_space_pos; // Позиция фрагмента в пространстве цвета для прожектора

uniform sampler2D diffuse_texture; // Базовый цвет (sRGB)
uniform sampler2D normal_map;      // Карта нормалей (Linear)
uniform sampler2D specular_map;    // Карта бликов (Linear)
uniform sampler2D ambient_map;     // Карта фонового затенения AO (Linear)
uniform sampler2D metallic_roughness_map; // glTF: roughness=G, metallic=B (Linear)
uniform sampler2D emissive_map;     // Карта свечения (sRGB)
uniform sampler2D specular_color_map; // Specular color map KHR (sRGB)

uniform vec4 object_color;
uniform vec3 ambient_color;
uniform bool use_cubemap;
uniform samplerCube cubemap;
uniform float reflection_strength;
uniform vec4 reflection_tint;
uniform vec4 specular_color;
uniform float specular_strength;
uniform float shininess;
uniform float ambient_strength;
uniform float normal_scale;
uniform float metallic_factor;
uniform float roughness_factor;
uniform bool specular_map_alpha;
uniform vec3 emissive_color;
uniform vec3 specular_color_factor;
uniform bool has_specular_color_map;

uniform sampler2D shadow_map;
uniform bool has_shadow_map;
uniform int shadow_light_index;

uniform sampler2D spot_shadow_map;
uniform bool has_spot_shadow_map;
uniform int spot_shadow_light_index;

uniform samplerCube point_shadow_map;
uniform bool has_point_shadow_map;
uniform int point_shadow_light_index;
uniform float point_shadow_far_plane;

const vec3 POINT_SAMPLE_OFFSETS[20] = vec3[](
  vec3( 1,  1,  1), vec3( 1, -1,  1), vec3(-1, -1,  1), vec3(-1,  1,  1),
  vec3( 1,  1, -1), vec3( 1, -1, -1), vec3(-1, -1, -1), vec3(-1,  1, -1),
  vec3( 1,  1,  0), vec3( 1, -1,  0), vec3(-1, -1,  0), vec3(-1,  1,  0),
  vec3( 1,  0,  1), vec3(-1,  0,  1), vec3( 1,  0, -1), vec3(-1,  0, -1),
  vec3( 0,  1,  1), vec3( 0, -1,  1), vec3( 0, -1, -1), vec3( 0,  1, -1)
);

float calc_point_shadow(vec3 world_pos, vec3 light_pos, vec3 normal, float far_plane) {
  vec3 frag_to_light = world_pos - light_pos;
  float current_depth = length(frag_to_light);
  if (current_depth >= far_plane) {
    return 0.0;
  }

  vec3 to_light = -frag_to_light / max(current_depth, 0.0001);
  float bias = max(0.05 * (1.0 - dot(normal, to_light)), 0.005);
  float disk_radius = (1.0 + (current_depth / far_plane)) / 60.0;

  float shadow = 0.0;
  for (int i = 0; i < 20; ++i) {
    float closest_depth = texture(
      point_shadow_map,
      frag_to_light + POINT_SAMPLE_OFFSETS[i] * disk_radius
    ).r * far_plane;
    shadow += (current_depth - bias > closest_depth) ? 1.0 : 0.0;
  }
  return shadow / 20.0;
}

uniform int lights_count;
uniform Light lights[MAX_LIGHTS];

out vec4 out_color;

float calc_shadow_2d(
  sampler2D map,
  vec4 light_space_pos,
  vec3 normal,
  vec3 to_light,
  float max_bias,
  float min_bias
) {
  // Перспективное деление и перевод из [-1, 1] в текстурные координаты [0, 1]
  vec3 proj_coords = light_space_pos.xyz / light_space_pos.w;
  proj_coords = proj_coords * 0.5 + 0.5;

  // Вне объёма карты теней (вне поля зрения или за ближней/дальней плоскостью)
  // координаты некорректны — тени там не считаем, не полагаясь на цвет границы.
  if (proj_coords.z < 0.0 || proj_coords.z > 1.0 ||
      proj_coords.x < 0.0 || proj_coords.x > 1.0 ||
      proj_coords.y < 0.0 || proj_coords.y > 1.0) {
    return 0.0;
  }

  // Адаптивный bias от угла наклона поверхности к свету
  float bias = max(max_bias * (1.0 - max(dot(normal, to_light), 0.0)), min_bias);
  float shadow = 0.0;
  vec2 texel_size = 1.0 / vec2(textureSize(map, 0));
  for (int x = -1; x <= 1; ++x) {
    for (int y = -1; y <= 1; ++y) {
      float closest_depth = texture(map, proj_coords.xy + vec2(x, y) * texel_size).r;
      shadow += (proj_coords.z - bias > closest_depth) ? 1.0 : 0.0;
    }
  }
  return shadow / 9.0;
}

vec3 evaluate_light(
  Light light,
  vec3 normal,
  vec3 world_pos,
  vec3 view_dir,
  vec3 albedo,
  vec3 specular_tint,
  float specular_color_mask,
  float spec_mask,
  float effective_shininess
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
    float spec = pow(spec_angle, max(effective_shininess, 1.0));
    specular = spec * effective_spec * specular_tint;
  }

  return (diffuse + specular) * light.color * attenuation;
}

void main() {
  // 1. Нормаль из карты нормалей (из касательного пространства в мировое)
  vec3 tangent_normal = texture(normal_map, frag_tex_coords).xyz * 2.0 - 1.0;
  tangent_normal.xy *= normal_scale;
  vec3 normal = normalize(frag_tbn * normalize(tangent_normal));

  vec3 view_dir = normalize(frag_view_dir);

  // 2. Сэмплируем текстуры материала
  vec4 tex_sample = texture(diffuse_texture, frag_tex_coords);
  vec3 albedo = tex_sample.rgb * object_color.rgb;
  float ao_sample = texture(ambient_map, frag_tex_coords).r;
  float ao = mix(1.0, ao_sample, clamp(ambient_strength, 0.0, 1.0));
  vec4 spec_sample = texture(specular_map, frag_tex_coords);
  float spec_mask = specular_map_alpha ? spec_sample.a : spec_sample.r;
  vec4 mr_sample = texture(metallic_roughness_map, frag_tex_coords);
  float metallic = clamp(metallic_factor * mr_sample.b, 0.0, 1.0);
  float roughness = clamp(roughness_factor * mr_sample.g, 0.0, 1.0);
  // glTF PBR-факторы аппроксимируются параметрами классической модели Блинна—Фонга.
  float effective_shininess = mix(256.0, 2.0, roughness);
  vec3 diffuse_albedo = albedo * (1.0 - metallic);
  vec4 specular_color_sample = texture(specular_color_map, frag_tex_coords);
  vec3 specular_tint = has_specular_color_map
    ? specular_color_sample.rgb * specular_color_factor
    : specular_color.rgb * specular_color_factor;
  specular_tint = mix(specular_tint, albedo, metallic);
  float specular_color_mask = 0.0;

  // 3. Прямое освещение и фоновый свет с учётом AO
  vec3 lit_color = ambient_color * albedo * ao;
  int count = clamp(lights_count, 0, MAX_LIGHTS);
  for (int i = 0; i < count; ++i) {
    vec3 contribution = evaluate_light(
      lights[i], normal, frag_world_pos, view_dir,
      diffuse_albedo, specular_tint, specular_color_mask, spec_mask, effective_shininess
    );
    if (has_shadow_map && i == shadow_light_index) {
      vec3 to_dir_light = normalize(-lights[i].direction);
      float shadow = calc_shadow_2d(shadow_map, frag_light_space_pos, normal, to_dir_light, 0.003, 0.0005);
      contribution *= (1.0 - shadow);
    } else if (has_spot_shadow_map && i == spot_shadow_light_index) {
      vec3 to_spot_light = normalize(lights[i].position - frag_world_pos);
      float shadow = calc_shadow_2d(spot_shadow_map, frag_spot_light_space_pos, normal, to_spot_light, 0.0008, 0.0001);
      contribution *= (1.0 - shadow);
    } else if (has_point_shadow_map && i == point_shadow_light_index) {
      float shadow = calc_point_shadow(frag_world_pos, lights[i].position, normal, point_shadow_far_plane);
      contribution *= (1.0 - shadow);
    }
    lit_color += contribution;
  }
  vec3 emission = emissive_color * texture(emissive_map, frag_tex_coords).rgb;
  vec3 final_linear_color = lit_color;

  // 4. Зеркальное отражение окружения (уже с рельефной нормалью!)
  if (use_cubemap) {
    vec3 reflect_dir = reflect(-view_dir, normal);
    vec3 env_color = texture(cubemap, reflect_dir).rgb;

    vec3 reflection = env_color * reflection_tint.rgb;
    float reflection_weight = clamp(reflection_strength, 0.0, 1.0);
    final_linear_color = mix(lit_color, reflection, reflection_weight);
  }

  final_linear_color += emission;

  // 5. Линейное пространство -> sRGB
  vec3 srgb = pow(max(final_linear_color, vec3(0.0)), vec3(1.0 / 2.2));
  out_color = vec4(srgb, tex_sample.a * object_color.a);
}
