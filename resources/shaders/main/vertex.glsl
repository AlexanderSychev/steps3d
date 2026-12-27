// Освещение по модели Ламберта: вершинный шейдер

#version 330 core

layout (location = 0) in vec3 in_position;
layout (location = 1) in vec2 in_tex_coords;
layout (location = 2) in vec3 in_normal;
layout (location = 3) in vec3 in_tangent;
layout (location = 4) in vec3 in_binormal;

uniform mat4 model;                   // Модель
uniform mat4 model_view_projection;   // Модель-Вид-Проекция
uniform mat3 normal_matrix;           // Матрица нормали
uniform bool use_clip_plane;          // Нужно ли использовать плоскость отсечения
uniform vec4 clip_plane;              // Плоскость отсечения
uniform vec3 camera_position;         // Позиция камеры в мировых координатах
uniform sampler2D displacement_map;   // Карта высот (линейные данные)
uniform bool has_displacement_map;    // Нужно ли использовать смещение
uniform float displacement_scale;     // Максимальное смещение относительно средней высоты
uniform mat4 light_space_matrix;      // Матрица протяженного источника света
uniform mat4 spot_light_space_matrix; // Матрица прожектора

out vec3 frag_world_pos;            // Мировая позиция вершины
out vec2 frag_tex_coords;           // Текстурные координаты
out mat3 frag_tbn;                  // Матрица перехода из касательного пространства (TBN) в мировое
out vec3 frag_view_dir;             // Направление на камеру
out vec4 frag_light_space_pos;      // Позиция фрагмента в пространстве цвета для протяженного источника света
out vec4 frag_spot_light_space_pos; // Позиция фрагмента в пространстве цвета для прожектора

void main() {
  vec3 local_position = in_position;
  if (has_displacement_map) {
    float height = textureLod(displacement_map, in_tex_coords, 0.0).r;
    local_position += normalize(in_normal) * ((height * 2.0 - 1.0) * displacement_scale);
  }

  vec4 world_pos = model * vec4(local_position, 1.0);
  frag_world_pos = world_pos.xyz;
  frag_tex_coords = in_tex_coords;

  vec3 T = normalize(normal_matrix * in_tangent);
  vec3 B = normalize(normal_matrix * in_binormal);
  vec3 N = normalize(normal_matrix * in_normal);
  frag_tbn = mat3(T, B, N);

  frag_view_dir = normalize(camera_position - world_pos.xyz);

  frag_light_space_pos = light_space_matrix * world_pos;

  frag_spot_light_space_pos = spot_light_space_matrix * world_pos;

  gl_ClipDistance[0] = use_clip_plane
    ? dot(clip_plane, world_pos)
    : 1.0;

  gl_Position = model_view_projection * vec4(local_position, 1.0);
}
