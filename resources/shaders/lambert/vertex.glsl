// Освещение по модели Ламберта: вершинный шейдер

#version 330 core

layout (location = 0) in vec3 in_position;
layout (location = 1) in vec2 in_tex_coords;
layout (location = 2) in vec3 in_normal;

uniform mat4 model_view_projection;
uniform mat3 normal_matrix;

out vec2 frag_tex_coords;
out vec3 frag_normal;

void main() {
  gl_Position = model_view_projection * vec4(in_position, 1.0);
  frag_tex_coords = in_tex_coords;
  frag_normal = normalize(normal_matrix * in_normal);
}
