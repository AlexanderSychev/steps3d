#version 330 core

in vec4 frag_world_pos;

uniform vec3 light_pos;
uniform float far_plane;

void main() {
  float light_distance = length(frag_world_pos.xyz - light_pos);
  gl_FragDepth = light_distance / max(far_plane, 0.0001);
}
