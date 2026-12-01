// Освещение по модели Ламберта: фрагментный шейдер

#version 330 core

out vec4 out_color;

in vec3 frag_normal;

uniform vec3 object_color;
uniform vec3 light_direction; // Направление ОТ поверхности К источнику (нормализованное)
uniform vec3 light_color;     // Линейный RGB цвет света, уже умноженный на интенсивность

void main() {
  vec3 normal = normalize(frag_normal);

  // Фоновое освещение (ambient)
  float ambient_strength = 0.15;
  vec3 ambient = ambient_strength * light_color;

  // Диффузное освещение (diffuse)
  float diff = max(dot(normal, normalize(light_direction)), 0.0);
  vec3 diffuse = diff * light_color;

  vec3 result = (ambient + diffuse) * object_color;

  // Если фреймбуфер без GL_FRAMEBUFFER_SRGB, переводим из linear в sRGB:
  result = pow(result, vec3(1.0 / 2.2));

  out_color = vec4(result, 1.0);
}
