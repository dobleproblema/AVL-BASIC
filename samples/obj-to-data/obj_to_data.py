#!/usr/bin/env python3
"""Generate an AVL BASIC IMPORT library from a static Wavefront OBJ mesh."""

import argparse
from collections import defaultdict
from dataclasses import dataclass, field
import hashlib
import io
import json
import math
from pathlib import Path
import shutil
import struct
import subprocess
import sys
from tempfile import NamedTemporaryFile, TemporaryDirectory

from wavefront import Model, Triangle, Vec3, cross, difference, normalized, read_obj


@dataclass(frozen=True)
class Texture:
    filename: str
    width: int
    height: int
    png: bytes


@dataclass
class Part:
    name: str
    vertices: list[tuple]
    faces: list[tuple]
    uv: list[tuple]
    texture: Texture | None
    object_name: str = ""
    position_ids: list[int] = field(default_factory=list, repr=False)


def face_normal(model: Model, triangle: Triangle) -> tuple[float, float, float]:
    a, b, c = (model.positions[corner.position] for corner in triangle.corners)
    normal = cross(difference(b, a), difference(c, a))
    if not any(normal) or not all(math.isfinite(value) for value in normal):
        raise ValueError(f"OBJ line {triangle.line}: face coordinates are outside the supported range.")
    return normal


def bload_png_size(png: bytes, cutout: bool = False) -> tuple[int, int] | None:
    # BLOAD AS RGBA also expands palette and grayscale PNGs.
    if len(png) < 33 or not png.startswith(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR"):
        return None
    width, height, depth, color_type = struct.unpack_from(">IIBB", png, 16)
    if width and height and (cutout or (depth == 8 and color_type in (2, 6))):
        return width, height
    return None


def convert_to_png(path: Path, warnings: list[str], cutout: bool) -> tuple[bytes, tuple[int, int]] | None:
    try:
        from PIL import Image
    except ImportError as error:
        raise ValueError(
            f"Texture {path} needs conversion. Use an 8-bit RGB or RGBA PNG, "
            "or install Pillow with python -m pip install Pillow."
        ) from error

    try:
        with Image.open(path) as source:
            if not cutout and ("A" in source.getbands() or "transparency" in source.info):
                alpha = source.convert("RGBA").getchannel("A")
                if alpha.getextrema()[0] < 255:
                    warnings.append(f"Texture {path.name} has alpha. Use --cutout to preserve holes.")
            image = source.convert("RGBA" if cutout else "RGB")
    except OSError as error:
        warnings.append(f"Texture {path} could not be decoded ({error}). Using the material color.")
        return None

    buffer = io.BytesIO()
    image.save(buffer, format="PNG")
    return buffer.getvalue(), image.size


def load_texture(path: Path, stem: str, warnings: list[str], cutout: bool = False) -> Texture | None:
    if not path.is_file():
        warnings.append(f"Texture {path} is missing. Using the material color.")
        return None

    png = path.read_bytes()
    size = bload_png_size(png, cutout)
    if size is None:
        converted = convert_to_png(path, warnings, cutout)
        if converted is None:
            return None
        png, size = converted

    width, height = size
    digest = hashlib.sha256(png).hexdigest()[:16]
    return Texture(f"{stem}-texture-{digest}.png", width, height, png)


def build_parts(
    model: Model, output_stem: str, *, split: str | None = None, cutout: bool = False
) -> list[Part]:
    normals = [face_normal(model, triangle) for triangle in model.triangles]
    # Accumulate area-weighted normals across material boundaries and UV seams.
    smooth = defaultdict(lambda: [0.0, 0.0, 0.0])
    for triangle, normal in zip(model.triangles, normals):
        if triangle.smoothing is not None:
            for corner in triangle.corners:
                total = smooth[triangle.smoothing, corner.position]
                for axis, value in enumerate(normal):
                    total[axis] += value

    textures: dict[Path, Texture | None] = {}
    parts: dict[tuple[str, str | None, bool], Part] = {}
    indices: dict[tuple[str, str | None, bool], dict[tuple, int]] = {}
    for triangle, normal in zip(model.triangles, normals):
        material = model.materials.get(triangle.material)
        name = triangle.material or "Default"
        color = tuple(round(value * 255) for value in material.color) if material else (210, 210, 210)
        texture = None
        if material is None and triangle.material is not None:
            model.warnings.append(f"Material {name!r} is undefined. Using the default color.")
        if material and material.texture:
            path = material.texture
            if any(corner.uv is None for corner in triangle.corners):
                model.warnings.append(f"Material {name!r} has faces with missing UVs. Using color on those faces.")
            else:
                if path not in textures:
                    textures[path] = load_texture(path, output_stem, model.warnings, cutout)
                texture = textures[path]

        object_name = ""
        if split == "objects":
            object_name = triangle.object_name
        elif split == "groups":
            object_name = triangle.group
        key = (object_name, triangle.material, texture is not None)
        if key not in parts:
            parts[key] = Part(name, [], [], [], texture, object_name)
            indices[key] = {}
        part = parts[key]
        vertex_indices = indices[key]
        face = []
        flat_normal = normalized(normal)
        for corner in triangle.corners:
            shading_normal = flat_normal
            if corner.normal is not None:
                shading_normal = model.normals[corner.normal]
            elif triangle.smoothing is not None:
                average = smooth[triangle.smoothing, corner.position]
                if any(average) and all(math.isfinite(value) for value in average):
                    shading_normal = normalized(average)
            vertex = (corner.position, shading_normal)
            if vertex not in vertex_indices:
                vertex_indices[vertex] = len(part.vertices)
                part.vertices.append((*model.positions[corner.position], *shading_normal, *color))
                part.position_ids.append(corner.position)
            face.append(vertex_indices[vertex])
            if texture is not None:
                u, v = model.texcoords[corner.uv]
                # OBJ and TMESH both count V from the bottom of the image.
                part.uv.append((u * texture.width, v * texture.height))
        part.faces.append(tuple(face))
    return list(parts.values())


def bounds(parts: list[Part]) -> tuple[Vec3, Vec3]:
    # Use only positions that survived triangulation, including every material.
    low = [math.inf] * 3
    high = [-math.inf] * 3
    for part in parts:
        for vertex in part.vertices:
            for axis in range(3):
                low[axis] = min(low[axis], vertex[axis])
                high[axis] = max(high[axis], vertex[axis])
    return tuple(low), tuple(high)


def transform(
    parts: list[Part], center: bool, ground: bool, scale: float, fit: tuple[int, float] | None
) -> None:
    low, high = bounds(parts)
    if fit is not None:
        axis, size = fit
        span = high[axis] - low[axis]
        if span == 0:
            raise ValueError(f"Cannot resize a model with zero {'XYZ'[axis]} extent.")
        scale = size / span
    if not math.isfinite(scale) or scale <= 0:
        raise ValueError("Scale and target dimensions must be finite and positive.")

    origin = [0.0, low[1] if ground else 0.0, 0.0]
    if center:
        for axis in (0, 2):
            origin[axis] = low[axis] / 2 + high[axis] / 2
    # One transform for the whole model keeps all of its parts aligned.
    for part in parts:
        for index, vertex in enumerate(part.vertices):
            xyz = tuple((vertex[axis] - origin[axis]) * scale for axis in range(3))
            part.vertices[index] = xyz + vertex[3:]


def basic_number(value: float) -> str:
    if not math.isfinite(value):
        raise ValueError("A generated mesh coordinate is too large.")
    return format(value, ".16g")


def simplify_parts(parts: list[Part], ratio: float, blender: str | None) -> None:
    if not 0 < ratio < 1:
        raise ValueError("--lod must be a fraction between 0 and 1, for example 0.5.")
    blender = blender or shutil.which("blender") or shutil.which("blender-launcher")
    if not blender:
        raise ValueError("--lod requires Blender. Specify its executable with --blender PATH.")

    meshes = []
    for part in parts:
        # Restore OBJ connectivity across hard normals without joining unrelated objects.
        positions = {key: v[:3] for key, v in zip(part.position_ids, part.vertices)}
        indices = {key: index for index, key in enumerate(positions)}
        faces = [[indices[part.position_ids[i]] for i in face] for face in part.faces]
        meshes.append((list(positions.values()), faces, part.uv))
    with TemporaryDirectory() as folder:
        source, output = Path(folder) / "parts.json", Path(folder) / "lod.json"
        source.write_text(json.dumps(meshes, allow_nan=False), encoding="utf-8")
        command = [
            blender, "--background", "--factory-startup", "--disable-autoexec",
            "--python-exit-code", "1", "--python", str(Path(__file__).with_name("simplify.py")),
            "--", str(source), str(output), str(ratio),
        ]
        if subprocess.run(command).returncode or not output.is_file():
            raise ValueError("Blender could not simplify the mesh.")
        simplified = json.loads(output.read_text(encoding="utf-8"))
    for part, result in zip(parts, simplified, strict=True):
        if result is not None:
            vertices, part.faces, part.uv = result
            color = part.vertices[0][6:]
            part.vertices = [tuple(vertex) + color for vertex in vertices]
            part.position_ids.clear()


def bounds_data(parts: list[Part]) -> str:
    low, high = bounds(parts)
    return ",".join(basic_number(value) for value in (*low, *high))


def library_source(
    input_name: str, parts: list[Part], *, metadata: bool = False, cutout: bool = False
) -> str:
    # Strip line separators from display names before including them in comments.
    input_name = " ".join(input_name.splitlines())
    directory_line = 1000
    lines = [
        f"10 REM Generated from {input_name} by obj_to_data.py.",
        "20 REM LoadMesh fills XYZ, normals and RGB in V, triangle indices in F and texel coordinates in UV.",
        f"30 DEF FNPartCount()={len(parts)}",
        "40 DEF FNDataLine(Part)",
        "50 IF Part<>INT(Part) OR Part<1 OR Part>FNPartCount() THEN ERROR 5",
        f"60 FNDataLine={directory_line}+Part-1",
        "70 FNEND",
        "80 DEF FNTexture$(Part)",
        "90 LOCAL TexturePath$,Image$",
        "100 RESTORE FNDataLine(Part)",
        "110 READ TexturePath$",
        '120 IF TexturePath$<>"" THEN BLOAD TexturePath$,Image$' + (" AS RGBA" if cutout else ""),
        "130 FNTexture$=Image$",
        "140 FNEND",
        "150 DEF SUB LoadMesh(Part,V,F,UV)",
        "160 LOCAL TexturePath$,DataStart,NV,NF,I,J",
        "170 RESTORE FNDataLine(Part)",
        "180 READ TexturePath$,DataStart",
        "190 RESTORE DataStart",
        "200 READ NV,NF",
        "210 REDIM V(NV-1,8),F(NF-1,2)",
        "220 FOR I=0 TO NV-1",
        "230 READ V(I,0),V(I,1),V(I,2),V(I,3),V(I,4),V(I,5),V(I,6),V(I,7),V(I,8)",
        "240 NEXT I",
        "250 FOR I=0 TO NF-1",
        "260 READ F(I,0),F(I,1),F(I,2)",
        "270 NEXT I",
        '280 IF TexturePath$="" THEN REDIM UV(0,0,1) : EXIT SUB',
        "290 REDIM UV(NF-1,2,1)",
        "300 FOR I=0 TO NF-1 : FOR J=0 TO 2",
        "310 READ UV(I,J,0),UV(I,J,1)",
        "320 NEXT J : NEXT I",
        "330 EXIT SUB",
    ]
    if metadata:
        lines.extend([
            "340 SUBEND",
            "350 DEF FNObject$(Part)",
            "360 LOCAL Path$,StartLine,Name$",
            "370 RESTORE FNDataLine(Part)",
            "380 READ Path$,StartLine,Name$",
            "390 FNObject$=Name$",
            "400 FNEND",
            "410 DEF FNMaterial$(Part)",
            "420 LOCAL Path$,StartLine,Name$,Material$",
            "430 RESTORE FNDataLine(Part)",
            "440 READ Path$,StartLine,Name$,Material$",
            "450 FNMaterial$=Material$",
            "460 FNEND",
            "470 DEF SUB LoadBounds(Part,B)",
            "480 LOCAL Path$,StartLine,Name$,Material$",
            "490 IF Part=0 THEN RESTORE 999 ELSE RESTORE FNDataLine(Part)",
            "500 REDIM B(1,2)",
            "510 READ Path$,StartLine,Name$,Material$,B(0,0),B(0,1),B(0,2),B(1,0),B(1,1),B(1,2)",
            "520 EXIT SUB",
            f'999 DATA "",0,"","",{bounds_data(parts)}',
        ])
    directory = []
    data = []
    line = directory_line + len(parts)
    for index, part in enumerate(parts):
        name = " ".join(part.name.splitlines())
        data.append(f"{line} REM Part {index + 1}: {name}.")
        line += 1
        texture = part.texture.filename if part.texture else ""
        entry = f'{directory_line + index} DATA "{texture}",{line}'
        if metadata:
            # A double quote would close a BASIC DATA field.
            label = " ".join(part.object_name.splitlines()).replace('"', "'")
            material = name.replace('"', "'")
            entry += f',"{label}","{material}",{bounds_data([part])}'
        directory.append(entry)
        data.append(f"{line} DATA {len(part.vertices)},{len(part.faces)}")
        line += 1
        for rows in (part.vertices, part.faces, part.uv):
            for row in rows:
                data.append(f"{line} DATA " + ",".join(basic_number(value) for value in row))
                line += 1
    return "\n".join([*lines, *directory, *data, f"{line} SUBEND", ""])


def write_atomic(path: Path, contents: bytes) -> None:
    temporary = NamedTemporaryFile(dir=path.parent, delete=False)
    temp_path = Path(temporary.name)
    try:
        with temporary:
            temporary.write(contents)
        temp_path.replace(path)
    finally:
        temp_path.unlink(missing_ok=True)


def convert(
    input_path: Path, output_path: Path, *, center: bool = False, ground: bool = False,
    scale: float = 1.0, fit: tuple[int, float] | None = None, split: str | None = None,
    metadata: bool = False, cutout: bool = False, lod: float | None = None, blender: str | None = None,
) -> tuple[list[Part], list[str]]:
    if output_path.suffix.lower() != ".bas":
        raise ValueError("The output IMPORT library must have a .bas extension.")
    if input_path.resolve() == output_path.resolve():
        raise ValueError("The input OBJ and output library must be different files.")
    if "\\" in output_path.name or any(char in output_path.name for char in '\r\n"'):
        raise ValueError("The output name contains characters that cannot be used in a BASIC file path.")

    model = read_obj(input_path)
    parts = build_parts(model, output_path.stem, split=split, cutout=cutout)
    if lod is not None:
        simplify_parts(parts, lod, blender)
    if center or ground or scale != 1 or fit is not None:
        transform(parts, center, ground, scale, fit)
    source = library_source(input_path.name, parts, metadata=metadata or bool(split), cutout=cutout)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    textures = {part.texture.filename: part.texture.png for part in parts if part.texture}
    for filename, png in textures.items():
        write_atomic(output_path.with_name(filename), png)
    write_atomic(output_path, source.encode("utf-8"))
    return parts, list(dict.fromkeys(model.warnings))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("obj", type=Path, help="Input OBJ. The MTL is relative to the OBJ, and textures to the MTL.")
    parser.add_argument("basic", type=Path, help="Output .bas library. Referenced PNGs are written beside it.")
    parser.add_argument("--center", action="store_true", help="Center the model on X and Z.")
    parser.add_argument("--ground", action="store_true", help="Put the base of the model at Y=0.")
    size = parser.add_mutually_exclusive_group()
    size.add_argument("--scale", type=float, default=1.0, help="Multiply all coordinates by this factor.")
    for direction in ("width", "height", "depth"):
        size.add_argument(f"--{direction}", type=float, help=f"Resize uniformly to this {direction}.")
    parser.add_argument("--bounds", action="store_true", help="Include LoadBounds and part names.")
    parser.add_argument("--split", choices=("objects", "groups"), help="Also split by OBJ names (implies --bounds).")
    parser.add_argument("--cutout", action="store_true", help="Keep texture alpha for TMESH cutouts.")
    parser.add_argument("--lod", type=float, help="Use Blender to keep a fraction of the triangles (e.g. 0.5).")
    parser.add_argument("--blender", help="Path to Blender for --lod if absent from PATH.")
    args = parser.parse_args()
    if args.blender and args.lod is None:
        parser.error("--blender requires --lod.")
    sizes = args.width, args.height, args.depth
    fit = next(((axis, size) for axis, size in enumerate(sizes) if size is not None), None)
    try:
        parts, warnings = convert(
            args.obj, args.basic, center=args.center, ground=args.ground, scale=args.scale, fit=fit,
            split=args.split, metadata=args.bounds, cutout=args.cutout, lod=args.lod, blender=args.blender,
        )
    except (OSError, ValueError) as error:
        parser.exit(1, f"error: {error}\n")
    for warning in warnings:
        print(f"warning: {warning}", file=sys.stderr)
    print(f"{args.basic}: {sum(len(part.faces) for part in parts)} triangles in {len(parts)} part(s)")


if __name__ == "__main__":
    main()
