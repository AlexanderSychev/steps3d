// Зеркало: фрагментный шейдер

#version 330 core

uniform sampler2D image; // Текстура отражения

in vec4 reflection_clip_position; // Позиция вершины в мировых координатах после отражения
out vec4 out_color;  // Итоговый цвет фрагмента

void main(void) {
	out_color = 0.7 * texture(image, reflection_clip_position.xy / reflection_clip_position.w);
}
