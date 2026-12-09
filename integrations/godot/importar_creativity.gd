@tool
extends EditorScript
# Creativity importer for Godot 4: reads creativity.json next to this script,
# instances the glTF scene and saves it as a .tscn.

func _run() -> void:
	var dir := (get_script() as Script).resource_path.get_base_dir()
	var f := FileAccess.open(dir.path_join("creativity.json"), FileAccess.READ)
	if f == null:
		push_error("Creativity: no se encuentra creativity.json")
		return
	var m: Dictionary = JSON.parse_string(f.get_as_text())
	var glb: String = dir.path_join(m.get("file", ""))
	var res := load(glb)
	if res == null or not (res is PackedScene):
		push_error("Creativity: Godot aún no ha importado " + glb)
		return
	var root: Node3D = (res as PackedScene).instantiate()
	root.name = str(m.get("scene", "Creativity"))
	var packed := PackedScene.new()
	packed.pack(root)
	var out := dir.path_join(root.name + "_importada.tscn")
	ResourceSaver.save(packed, out)
	print("Creativity: escena guardada en ", out)
