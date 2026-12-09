"""Creativity → Unreal Engine 5.

Ejecútalo en el editor (Herramientas > Ejecutar script de Python, o
`py "ruta/importar_creativity.py" "carpeta-del-paquete"` en la consola de
salida). La carpeta es la que generó `creativity-cli connect run unreal` y
contiene creativity.json y un .glb. Necesita el complemento «Python Editor
Script Plugin» activado; el glTF lo lee el importador Interchange de UE5.
"""
import json
import os
import re
import sys

import unreal


def importar(carpeta):
    with open(os.path.join(carpeta, "creativity.json"), encoding="utf-8") as f:
        m = json.load(f)
    archivo = m.get("file", "")
    if m.get("creativity") != 1 or not archivo or ".." in archivo or os.path.isabs(archivo):
        raise ValueError("creativity.json no es válido o es de otra versión")
    nombre = re.sub(r"[^A-Za-z0-9_]", "_", m["scene"]) or "Escena"
    destino = "/Game/Creativity/" + nombre

    tarea = unreal.AssetImportTask()
    tarea.filename = os.path.join(carpeta, archivo)
    tarea.destination_path = destino
    tarea.automated = True
    tarea.replace_existing = True
    tarea.save = True
    unreal.AssetToolsHelpers.get_asset_tools().import_asset_tasks([tarea])

    rutas = list(tarea.imported_object_paths)
    if not rutas:
        unreal.log_error("Creativity: Unreal no importó nada de " + tarea.filename)
        return []
    # El glTF viene en metros (1 stud = 0,28 m); Unreal lo pasa a centímetros.
    unreal.log("Creativity: «%s» importada en %s (%d recursos)" % (m["scene"], destino, len(rutas)))
    for perdido in m.get("lost", []):
        unreal.log_warning("Creativity: no viaja: " + perdido)
    return rutas


if __name__ == "__main__":
    if len(sys.argv) < 2:
        unreal.log_error("Uso: py importar_creativity.py <carpeta del paquete>")
    else:
        importar(sys.argv[1])
