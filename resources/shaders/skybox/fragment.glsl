#version 330 core

in vec3 tex_coords;

uniform samplerCube skybox;
uniform vec3 tint;       // Оттенок неба (по умолчанию vec3(1.0))
uniform float intensity; // Множитель яркости (по умолчанию 1.0)

out vec4 out_color;

void main() {
  vec3 env_color = texture(skybox, tex_coords).rgb * tint * intensity;
  // Ваша CubemapTexture загружается как GL_SRGB8_ALPHA8, поэтому texture()
  // возвращает линейный цвет — переводим его обратно в sRGB перед выводом
  vec3 srgb = pow(max(env_color, vec3(0.0)), vec3(1.0 / 2.2));
  out_color = vec4(srgb, 1.0);
}
