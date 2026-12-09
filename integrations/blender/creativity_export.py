"""Creativity for Blender: send the selection to a Creativity project.

Install: Edit > Preferences > Add-ons > Install from Disk, choose this file.
The panel is in the 3D view, N, tab Creativity. It writes a GLB into the
project's `inbox` folder; in Creativity, import or update it from there.
Nothing leaves this computer.
"""

bl_info = {
    "name": "Creativity",
    "author": "Creativity",
    "version": (1, 0, 0),
    "blender": (4, 2, 0),
    "location": "View3D > Sidebar > Creativity",
    "description": "Exports the selection to a Creativity project as GLB",
    "category": "Import-Export",
}

import os
import re

import bpy


def problems(objects):
    """Things that would not arrive the way they look here."""
    out = []
    for o in objects:
        if o.type not in {"MESH", "EMPTY"}:
            out.append(f"{o.name}: {o.type} no se exporta")
        if o.type == "MESH":
            s = o.scale
            if min(s) < 0:
                out.append(f"{o.name}: escala negativa; aplica la escala (Ctrl+A)")
            if not o.data.uv_layers and any(m for m in o.data.materials):
                out.append(f"{o.name}: tiene material pero no UV")
            if sum(max(len(p.vertices) - 2, 0) for p in o.data.polygons) > 20000:
                out.append(f"{o.name}: más de 20 000 triángulos")
    return out


def target(project, name):
    if not os.path.isfile(os.path.join(project, "creativity.json")):
        raise ValueError("Elige la carpeta de un proyecto de Creativity")
    clean = re.sub(r"[^\w-]+", "-", name).strip("-") or "modelo"
    folder = os.path.join(project, "inbox")
    os.makedirs(folder, exist_ok=True)
    return os.path.join(folder, clean + ".glb")


class CREATIVITY_OT_export(bpy.types.Operator):
    bl_idname = "creativity.export"
    bl_label = "Enviar a Creativity"
    bl_description = "Exporta la selección como GLB a la carpeta inbox del proyecto"

    def execute(self, context):
        picked = list(context.selected_objects)
        if not picked:
            self.report({"ERROR"}, "Selecciona al menos un objeto")
            return {"CANCELLED"}
        name = context.active_object.name if context.active_object else picked[0].name
        try:
            path = target(bpy.path.abspath(context.scene.creativity_project), name)
        except ValueError as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        for p in problems(picked):
            self.report({"WARNING"}, p)
        # Written beside and moved, so Creativity never reads half a file.
        tmp = path + ".part.glb"
        bpy.ops.export_scene.gltf(filepath=tmp, export_format="GLB", use_selection=True, export_apply=True, export_yup=True, export_animations=False)
        if not os.path.isfile(tmp) or os.path.getsize(tmp) == 0:
            self.report({"ERROR"}, "Blender no generó el archivo")
            return {"CANCELLED"}
        os.replace(tmp, path)
        self.report({"INFO"}, f"Guardado en {path}")
        return {"FINISHED"}


class CREATIVITY_PT_panel(bpy.types.Panel):
    bl_label = "Creativity"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Creativity"

    def draw(self, context):
        self.layout.prop(context.scene, "creativity_project", text="Proyecto")
        self.layout.operator("creativity.export")


CLASSES = (CREATIVITY_OT_export, CREATIVITY_PT_panel)


def register():
    for c in CLASSES:
        bpy.utils.register_class(c)
    bpy.types.Scene.creativity_project = bpy.props.StringProperty(name="Proyecto", subtype="DIR_PATH")


def unregister():
    del bpy.types.Scene.creativity_project
    for c in reversed(CLASSES):
        bpy.utils.unregister_class(c)
