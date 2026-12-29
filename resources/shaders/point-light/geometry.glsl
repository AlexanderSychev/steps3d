#version 330 core

// Геометрийный шейдер разворачивает каждый треугольник в шесть граней кубической карты
// (слои FBO соответствуют граням +X, -X, +Y, -Y, +Z, -Z).

layout (triangles) in;
layout (triangle_strip, max_vertices = 18) out;

uniform mat4 shadow_matrices[6];

out vec4 frag_world_pos;

void main() {
  for (int face = 0; face < 6; ++face) {
    gl_Layer = face;
    for (int i = 0; i < 3; ++i) {
      // В вершинном шейдере в gl_Position записана мировая позиция без проекции
      frag_world_pos = gl_in[i].gl_Position;
      gl_Position = shadow_matrices[face] * frag_world_pos;
      EmitVertex();
    }
    EndPrimitive();
  }
}
