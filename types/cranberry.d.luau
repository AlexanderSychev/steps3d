-- types/cranberry.d.luau

declare extern type TextureId with
end

export type Vector3D = {
  x: number,
  y: number,
  z: number,
}

declare extern type SceneNode with
  -- Get node position
  function get_position(self): Vector3D
  function set_position(self, x: number, y: number, z: number): ()
  function translate_local(self, x: number, y: number, z: number): ()
  function translate_global(self, x: number, y: number, z: number): ()
  function rotate(self, x: number, y: number, z: number): ()
  function turn(self, x: number, y: number, z: number): ()
  function set_scale(self, x: number, y: number, z: number): ()
  function increase(self, x: number, y: number, z: number): ()
  function grow(self, x: number, y: number, z: number): ()
end

export type Cranberry = {
	wait: (seconds: number) -> (),
	set_ambient_color: (r: number, g: number, b: number) -> (),
	load_texture: (path: string) -> TextureId,
	spawn_cube: (texture: TextureId?, r: number?, g: number?, b: number?) -> SceneNode,
}

declare cranberry: Cranberry
