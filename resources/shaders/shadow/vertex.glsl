#version 330 core

layout (location = 0) in vec3 in_position;
layout (location = 1) in vec2 in_tex_coords;
layout (location = 2) in vec3 in_normal;

uniform mat4 light_space_matrix;
uniform mat4 model;
uniform sampler2D displacement_map;
uniform bool has_displacement_map;
uniform float displacement_scale;

void main() {
  vec3 local_position = in_position;
  if (has_displacement_map) {
    float height = textureLod(displacement_map, in_tex_coords, 0.0).r;
    local_position += normalize(in_normal) * ((height * 2.0 - 1.0) * displacement_scale);
  }
  gl_Position = light_space_matrix * model * vec4(local_position, 1.0);
}
