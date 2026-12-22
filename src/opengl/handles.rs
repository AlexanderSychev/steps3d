//! Дескрипторы объектов OpenGL

use super::buffer_object::{ElementBufferObject, VertexArrayObject, VertexBufferObject};
use super::shader::UniformMetadata;
use super::texture::TextureTarget;
use getset::{CopyGetters, Getters, MutGetters, Setters};
use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Макрос, генерирующий типы дескрипторов OpenGL
macro_rules! handle_type {
    (
        $(#[$meta:meta])*
        $type_name:ident
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $type_name(u64);
        impl $type_name {
            /// Создать новый дескриптор
            pub fn next() -> Self {
                static NEXT_ID: AtomicU64 = AtomicU64::new(1);
                Self(NEXT_ID.fetch_add(1, Ordering::Relaxed))
            }

            /// Получить значение дескриптора
            pub fn get_value(&self) -> u64 {
                self.0
            }
        }
        impl std::fmt::Debug for $type_name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Display::fmt(self, f)
            }
        }
        impl std::fmt::Display for $type_name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}({:#x})", stringify!($type_name), self.0)
            }
        }
    };
}

handle_type!(
    /// Дескриптор контекста OpenGL
    OpenGlContextId
);

handle_type!(
    /// Дескриптор буфера кадра OpenGL
    FrameBufferId
);

handle_type!(
    /// Дескриптор буфера отрисовки OpenGL
    RenderBufferId
);

handle_type!(
    /// Дескриптор шейдера OpenGL
    ShaderId
);

handle_type!(
    /// Дескриптор шейдерной программы OpenGL
    ShaderProgramId
);

handle_type!(
    /// Дескриптор текстуры OpenGL
    TextureId
);

handle_type!(
    /// Дескриптор сетки в OpenGl
    OpenGlMeshId
);

/// Таблица отображения дескриптора объекта приложения в дескриптор объекта OpenGL
#[derive(Debug)]
pub struct HandlersMapper<AppObjectId, Descriptor>
where
    AppObjectId: Clone + Copy + PartialEq + Eq + PartialOrd + Ord,
{
    mapping: BTreeMap<AppObjectId, Descriptor>,
}
impl<AppObjectId, Descriptor> HandlersMapper<AppObjectId, Descriptor>
where
    AppObjectId: Clone + Copy + PartialEq + Eq + PartialOrd + Ord,
{
    /// Создать новый маппер. Создается только реестром, и существует только в его рамках.
    fn new() -> Self {
        Self {
            mapping: BTreeMap::new(),
        }
    }

    /// Получить ссылку на нативный дескриптор OpenGL по дескриптору объекта для чтения
    pub fn get_native_descriptor(&self, app_id: AppObjectId) -> Option<&Descriptor> {
        self.mapping.get(&app_id)
    }

    /// Получить ссылку на нативный дескриптор OpenGL по дескриптору объекта для записи
    pub fn get_native_descriptor_mut(&mut self, app_id: AppObjectId) -> Option<&mut Descriptor> {
        self.mapping.get_mut(&app_id)
    }

    /// Получить клон нативного дескриптора OpenGL по дескриптору объекта
    /// (метод доступен только если Descriptor: Clone)
    pub fn get_native_descriptor_cloned(&self, app_id: AppObjectId) -> Option<Descriptor>
    where
        Descriptor: Clone,
    {
        self.mapping.get(&app_id).cloned()
    }

    /// Задать нативный дескриптор OpenGL по дескриптору объекта
    pub fn set_native_descriptor(&mut self, app_id: AppObjectId, native_id: Descriptor) {
        self.mapping.insert(app_id, native_id);
    }

    /// Удалить нативный дескриптор OpenGL по дескриптору объекта
    pub fn remove_native_descriptor(&mut self, app_id: AppObjectId) -> Option<Descriptor> {
        self.mapping.remove(&app_id)
    }
}

/// Дескриптор буфера кадра OpenGL
#[derive(Debug, Clone, Getters, CopyGetters, Setters, PartialEq, Eq)]
pub struct FrameBufferDescriptor {
    /// Идентификатор буфера кадра в OpenGL
    #[getset(get_copy = "pub with_prefix")]
    frame_buffer_id: NonZeroU32,
    /// Идентификатор буфера отрисовки
    #[getset(get_copy = "pub with_prefix")]
    render_buffer_id: Option<NonZeroU32>,
    /// Идентификатор текстуры, связанной с этим буфером кадра
    #[getset(get_copy = "pub with_prefix", set = "pub with_prefix")]
    texture_id: NonZeroU32,
}
impl FrameBufferDescriptor {
    pub fn new(
        frame_buffer_id: NonZeroU32,
        render_buffer_id: Option<NonZeroU32>,
        texture_id: NonZeroU32,
    ) -> Self {
        Self {
            frame_buffer_id,
            render_buffer_id,
            texture_id,
        }
    }
}

/// Дескриптор шейдерной программы OpenGL
#[derive(Debug, Clone, Getters, CopyGetters, PartialEq, Eq)]
pub struct ShaderProgramDescriptor {
    /// Идентификатор программы в OpenGL (внутренний дескриптор OpenGL)
    #[getset(get_copy = "pub with_prefix")]
    opengl_id: NonZeroU32,
    /// Метаданные uniform-переменных
    #[getset(get = "pub with_prefix")]
    uniform_metadata: Arc<HashMap<String, UniformMetadata>>,
}
impl ShaderProgramDescriptor {
    /// Создать новый дескриптор шейдерной программы
    pub fn new(opengl_id: NonZeroU32, uniform_metadata: HashMap<String, UniformMetadata>) -> Self {
        Self {
            opengl_id,
            uniform_metadata: Arc::new(uniform_metadata),
        }
    }
}

/// Дескриптор текстуры в реестре контекста OpenGL
#[derive(Debug, Clone, Copy, CopyGetters, PartialEq, Eq)]
pub struct TextureDescriptor {
    /// Идентификатор текстуры в OpenGL
    #[getset(get_copy = "pub with_prefix")]
    opengl_id: NonZeroU32,
    /// Назначение текстуры (Texture2d, TextureCubeMap и т.д.)
    #[getset(get_copy = "pub with_prefix")]
    target: TextureTarget,
}
impl TextureDescriptor {
    /// Создать новый дескриптор текстуры
    pub fn new(opengl_id: NonZeroU32, target: TextureTarget) -> Self {
        Self { opengl_id, target }
    }
}

/// Дескриптор сетки в реестре контекста OpenGL
#[derive(Debug, CopyGetters, Getters, MutGetters)]
pub struct OpenGlMeshDescriptor {
    /// Объект состояния вершинных буферов (VAO)
    #[getset(get = "pub with_prefix")]
    vao: VertexArrayObject,
    /// Буфер вершин (VBO)
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    vbo: VertexBufferObject,
    /// Буфер индексов вершин (EBO)
    #[getset(get = "pub with_prefix")]
    ebo: ElementBufferObject,
    /// Размер EBO (количество индексов)
    #[getset(get_copy = "pub with_prefix")]
    pub element_buffer_size: i32,
}
impl OpenGlMeshDescriptor {
    /// Создать новый дескриптор сетки
    pub fn new(
        vao: VertexArrayObject,
        vbo: VertexBufferObject,
        ebo: ElementBufferObject,
        element_buffer_size: i32,
    ) -> Self {
        Self {
            vao,
            vbo,
            ebo,
            element_buffer_size,
        }
    }
}

/// Реестр дескрипторов. Существует только в рамках одного конкретного контекста OpenGL
#[derive(Debug, CopyGetters, Getters, MutGetters)]
pub struct HandlersRegistry {
    /// Идентификатор контекста OpenGL
    #[getset(get_copy = "pub with_prefix")]
    context_id: OpenGlContextId,
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    render_buffers_mapper: HandlersMapper<RenderBufferId, NonZeroU32>,
    /// Соответствие между дескрипторами буферов кадра в приложении и в OpenGL
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    frame_buffers_mapper: HandlersMapper<FrameBufferId, FrameBufferDescriptor>,
    /// Соответствие между дескрипторами шейдеров в приложении и в OpenGL
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    shaders_mapper: HandlersMapper<ShaderId, NonZeroU32>,
    /// Соответствие между дескрипторами шейдерных программ в приложении и в OpenGL
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    shader_programs_mapper: HandlersMapper<ShaderProgramId, ShaderProgramDescriptor>,
    /// Дескрипторы текстур
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    textures_mapper: HandlersMapper<TextureId, TextureDescriptor>,
    /// Дескрипторы полигональных сеток
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    meshes_mapper: HandlersMapper<OpenGlMeshId, OpenGlMeshDescriptor>,
}
impl HandlersRegistry {
    /// Создать реестр для контекста
    pub(in crate::opengl) fn new(context_id: OpenGlContextId) -> Self {
        Self {
            context_id,
            render_buffers_mapper: HandlersMapper::new(),
            frame_buffers_mapper: HandlersMapper::new(),
            shaders_mapper: HandlersMapper::new(),
            shader_programs_mapper: HandlersMapper::new(),
            textures_mapper: HandlersMapper::new(),
            meshes_mapper: HandlersMapper::new(),
        }
    }
}
