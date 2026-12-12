// Зеркало: фрагментный шейдер

#version 330 core

uniform sampler2D image;        // Текстура отражения
uniform float multiplier = 1.0; // Коэффициент
uniform float opacity = 1.0;    // Прозрачность

in vec4 reflection_clip_position; // Позиция в clip space отражённой камеры
out vec4 out_color;  // Итоговый цвет фрагмента

void main(void) {
  if (reflection_clip_position.w <= 0.0) {
    out_color = vec4(0.0, 0.0, 0.0, clamp(opacity, 0.0, 1.0));
    return;
  }

  vec3 ndc = reflection_clip_position.xyz / reflection_clip_position.w;
  vec2 uv = ndc.xy * 0.5 + 0.5;

  if (any(lessThan(uv, vec2(0.0))) ||
    any(greaterThan(uv, vec2(1.0))) ||
    ndc.z < -1.0 || ndc.z > 1.0) {
    out_color = vec4(0.0, 0.0, 0.0, clamp(opacity, 0.0, 1.0));
    return;
  }

  vec4 reflected_color = texture(image, uv);
  out_color = vec4(
    reflected_color.rgb * clamp(multiplier, 0.0, 1.0),
    clamp(opacity, 0.0, 1.0)
  );
}
