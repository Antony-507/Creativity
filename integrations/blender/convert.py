"""Convert the file after `--` to GLB. Run by Creativity:
blender --background --factory-startup --disable-autoexec --python convert.py -- in out.glb
"""
import sys

import bpy

src, out = sys.argv[sys.argv.index("--") + 1 :][:2]
if src.lower().endswith(".fbx"):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.fbx(filepath=src)
else:
    bpy.ops.wm.open_mainfile(filepath=src, load_ui=False, use_scripts=False)
# Apply modifiers, tangents excluded: Creativity and Roblox compute their own.
bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", export_apply=True, export_yup=True, export_animations=False)
