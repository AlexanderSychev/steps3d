#version 330 core

layout (location = 0) in vec3 in_position;

uniform mat4 view_projection_no_translation; // projection * mat4(mat3(view))

out vec3 tex_coords;

void main() {
  // Модельная матрица не применяется, поэтому локальные координаты куба — это
  // направления в мировом пространстве. Направление выборки должно совпадать с
  // тем, что использует main/fragment.glsl для отражений (reflect_dir), иначе
  // скайбокс и отражения материалов показывают разные стороны окружения.
  tex_coords = in_position;
  vec4 pos = view_projection_no_translation * vec4(in_position, 1.0);
  gl_Position = pos.xyww;
}
