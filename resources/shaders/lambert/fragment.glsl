// Освещение по модели Ламберта: фрагментный шейдер

#version 330 core

in vec2 frag_tex_coords;
in vec3 frag_normal;

uniform sampler2D diffuse_texture;
uniform vec3 object_color;
uniform vec3 light_direction; // Направление ОТ поверхности К источнику (нормализованное)
uniform vec3 light_color;     // Линейный RGB цвет света, уже умноженный на интенсивность

out vec4 out_color;

void main() {
  vec3 normal = normalize(frag_normal);
  vec4 tex_sample = texture(diffuse_texture, frag_tex_coords);

  // Фоновое освещение (ambient)
  float ambient_strength = 0.15;
  vec3 ambient = ambient_strength * light_color;

  // Диффузное освещение (diffuse)
  float diff = max(dot(normal, normalize(light_direction)), 0.0);
  vec3 diffuse = diff * light_color;

  // Умножаем освещение на цвет текстуры и общий оттенок объекта
  vec3 albedo = tex_sample.rgb * object_color;
  vec3 result = (ambient + diffuse) * albedo;

  // Перевод из линейного пространства в sRGB
  result = pow(result, vec3(1.0 / 2.2));

  out_color = vec4(result, tex_sample.a);
}
