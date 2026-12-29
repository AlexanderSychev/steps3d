#version 330 core

in vec4 frag_world_pos;

uniform vec3 light_pos;
uniform float far_plane;

void main() {
  // В карту пишется линейное расстояние до источника (от 0 до far_plane), а не
  // автоматическая глубина проекции: main-шейдер сравнивает его с длиной вектора
  // до фрагмента, поэтому линеаризация глубины при чтении не нужна.
  float light_distance = length(frag_world_pos.xyz - light_pos);
  gl_FragDepth = light_distance / max(far_plane, 0.0001);
}
