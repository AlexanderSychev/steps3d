// Зеркало: вершинный шейдер

#version 330 core

layout (location = 0) in vec3 in_position;   // Позиция вершины в локальных координатах

uniform mat4 model;
uniform mat4 view_projection;
uniform mat4 reflection_view_projection;

out vec4 reflection_clip_position;

void main() {
  vec4 world_position = model * vec4(in_position, 1.0);

  gl_Position = view_projection * world_position;
  reflection_clip_position = reflection_view_projection * world_position;
}
