// Освещение по модели Ламберта: вершинный шейдер

#version 330 core

layout (location = 0) in vec3 in_position;
layout (location = 1) in vec2 in_tex_coords;
layout (location = 2) in vec3 in_normal;

uniform mat4 model;                 // Модель
uniform mat4 model_view_projection; // Модель-Вид-Проекция
uniform mat3 normal_matrix;         // Матрица нормали
uniform bool use_clip_plane;        // Нужно ли использовать плоскость отсечения
uniform vec4 clip_plane;            // Плоскость отсечения

out vec3 frag_world_pos;  // Мировая позиция вершины
out vec2 frag_tex_coords; // Текстурные координаты
out vec3 frag_normal;     // Нормаль в мировых координатах

void main() {
  vec4 world_pos = model * vec4(in_position, 1.0);
  frag_world_pos = world_pos.xyz;
  frag_tex_coords = in_tex_coords;
  frag_normal = normalize(normal_matrix * in_normal);

  gl_ClipDistance[0] = use_clip_plane
    ? dot(clip_plane, world_pos)
    : 1.0;

  gl_Position = model_view_projection * vec4(in_position, 1.0);
}
