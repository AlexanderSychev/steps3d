//! Интеграция LuaU-скриптов

mod lua_color;
mod lua_engine;
mod lua_input_state;
mod lua_light;
mod lua_material;
mod lua_node;
mod lua_texture;

pub use lua_engine::spawn_script_engine;
