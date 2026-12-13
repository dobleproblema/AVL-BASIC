"""Run Blender's Decimate modifier for obj_to_data.py --lod in background mode."""

import json
from pathlib import Path
import sys

import bpy


def simplify(vertices, faces, uv, ratio):
    if len(faces) <= 4:
        return None

    mesh = bpy.data.meshes.new("Mesh")
    mesh.from_pydata(vertices, [], faces)
    if mesh.validate():
        raise ValueError("Blender could not represent a source mesh without changing it.")
    if uv:
        layer = mesh.uv_layers.new()
        for item, texel in zip(layer.uv, uv, strict=True):
            item.vector = texel

    obj = bpy.data.objects.new("Part", mesh)
    bpy.context.collection.objects.link(obj)
    try:
        modifier = obj.modifiers.new("Level of detail", "DECIMATE")
        modifier.ratio = ratio
        modifier.use_collapse_triangulate = True
        result = obj.evaluated_get(bpy.context.evaluated_depsgraph_get()).data
        if not result.polygons or len(result.polygons) >= len(faces):
            return None
        if any(len(face.vertices) != 3 for face in result.polygons):
            raise ValueError("Decimate returned a non-triangle face.")
        return (
            [v.co[:] + v.normal[:] for v in result.vertices],
            [face.vertices[:] for face in result.polygons],
            [item.vector[:] for item in result.uv_layers.active.uv] if uv else [],
        )
    finally:
        bpy.data.objects.remove(obj, do_unlink=True)
        bpy.data.meshes.remove(mesh)


if __name__ == "__main__":
    source, output, ratio = sys.argv[sys.argv.index("--") + 1:]
    parts = json.loads(Path(source).read_text(encoding="utf-8"))
    simplified = [simplify(*part, float(ratio)) for part in parts]
    Path(output).write_text(json.dumps(simplified, allow_nan=False), encoding="utf-8")
