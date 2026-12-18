//! Дескрипторы игровых ресурсов

use slotmap::new_key_type;

new_key_type! {
    /// Дескриптор узла сцены
    pub struct NodeId;
    /// Дескриптор сетки
    pub struct MeshId;
    /// Дескриптор камеры
    pub struct CameraId;
    /// Дескриптор источника света
    pub struct LightId;
    /// Дескриптор текстуры
    pub struct TextureId;
    /// Дескриптор кубической текстуры
    pub struct CubemapId;
    /// Дескриптор материала
    pub struct MaterialId;
}
