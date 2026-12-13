"""Read the polygonal subset of Wavefront OBJ and its diffuse MTL materials."""

import math
import shlex
from collections.abc import Iterator
from dataclasses import dataclass, field
from pathlib import Path


Vec2 = tuple[float, float]
Vec3 = tuple[float, float, float]
FACE_EPSILON = 1e-12
PLANAR_TOLERANCE = 1e-4


@dataclass(frozen=True)
class Corner:
    position: int
    uv: int | None
    normal: int | None


@dataclass(frozen=True)
class Triangle:
    corners: tuple[Corner, Corner, Corner]
    material: str | None
    smoothing: str | None
    line: int
    object_name: str = ""
    group: str = ""


@dataclass
class Material:
    color: Vec3 = (1.0, 1.0, 1.0)
    texture: Path | None = None


@dataclass
class Model:
    positions: list[Vec3] = field(default_factory=list)
    texcoords: list[Vec2] = field(default_factory=list)
    normals: list[Vec3] = field(default_factory=list)
    triangles: list[Triangle] = field(default_factory=list)
    materials: dict[str, Material] = field(default_factory=dict)
    warnings: list[str] = field(default_factory=list)


def statements(path: Path) -> Iterator[tuple[int, str, str]]:
    pieces: list[str] = []
    with path.open(encoding="utf-8-sig") as file:
        for line, raw in enumerate(file, start=1):
            text = raw.split("#", 1)[0].strip()
            if not text:
                continue
            if not pieces:
                start = line
            if text.endswith("\\"):
                pieces.append(text[:-1].rstrip())
                continue
            pieces.append(text)
            operation, *args = " ".join(pieces).split(maxsplit=1)
            yield start, operation, args[0] if args else ""
            pieces.clear()
    if pieces:
        raise ValueError(f"{path}:{start}: unfinished line continuation.")


def numbers(text: str, minimum: int, maximum: int | None = None) -> list[float]:
    values = [float(word) for word in text.split()]
    if len(values) < minimum or (maximum is not None and len(values) > maximum):
        raise ValueError("Wrong number of coordinate or color values.")
    if any(not math.isfinite(value) for value in values):
        raise ValueError("Expected finite numeric values.")
    return values


def required_name(text: str, operation: str) -> str:
    if not text:
        raise ValueError(f"{operation} requires a name.")
    return text


def relative_path(directory: Path, text: str) -> Path:
    return directory / text.strip('"').replace("\\", "/")


def material_paths(directory: Path, text: str) -> list[Path]:
    whole_path = relative_path(directory, required_name(text, "mtllib"))
    if whole_path.is_file():
        return [whole_path]
    # A single filename may include spaces, while mtllib can also list multiple
    # files. Quoting disambiguates the latter without eating Windows separators.
    lexer = shlex.shlex(text, posix=True)
    lexer.whitespace_split = True
    lexer.escape = ""
    lexer.quotes = '"'
    filenames = list(lexer)
    if len(filenames) > 1 and all(Path(name).suffix.lower() == ".mtl" for name in filenames):
        return [relative_path(directory, name) for name in filenames]
    return [whole_path]


def read_materials(path: Path, model: Model) -> None:
    material: Material | None = None
    name = ""
    for line, operation, args in statements(path):
        try:
            if operation == "newmtl":
                name = required_name(args, operation)
                material = Material()
                model.materials[name] = material
                continue
            if material is None:
                continue
            if operation == "Kd":
                if args.startswith(("spectral ", "xyz ")):
                    model.warnings.append(f"{path}:{line}: ignoring non-RGB Kd for {name}.")
                    continue
                values = numbers(args, 1, 3)
                if len(values) == 1:
                    values *= 3
                if len(values) != 3:
                    raise ValueError("Kd requires one value or three RGB values.")
                red, green, blue = (max(0.0, min(value, 1.0)) for value in values)
                material.color = red, green, blue
            elif operation == "map_Kd":
                if args.startswith("-"):
                    material.texture = None
                    model.warnings.append(
                        f"{path}:{line}: ignoring map_Kd with options for {name}; using Kd."
                    )
                else:
                    material.texture = relative_path(path.parent, required_name(args, operation))
            elif operation in {"d", "Tr", "map_d"}:
                opaque = (
                    operation != "map_d"
                    and not args.startswith("-")
                    and numbers(args, 1, 1)[0] == (1.0 if operation == "d" else 0.0)
                )
                if not opaque:
                    model.warnings.append(
                        f"{path}:{line}: ignoring MTL opacity settings for {name}."
                    )
        except ValueError as error:
            raise ValueError(f"{path}:{line}: {error}") from error


def obj_index(value: str, size: int, label: str) -> int:
    index = int(value)
    if index == 0 or index < -size:
        raise ValueError(f"{label} index {value} is out of range.")
    return index - 1 if index > 0 else size + index


def read_corner(word: str, model: Model) -> Corner:
    fields = word.split("/")
    if len(fields) > 3 or not fields[0] or not fields[-1]:
        raise ValueError(f"Invalid face corner {word!r}.")
    position = obj_index(fields[0], len(model.positions), "Position")
    uv = (
        obj_index(fields[1], len(model.texcoords), "UV") if len(fields) > 1 and fields[1] else None
    )
    normal = obj_index(fields[2], len(model.normals), "Normal") if len(fields) == 3 else None
    return Corner(position, uv, normal)


def difference(a: Vec3, b: Vec3) -> Vec3:
    return a[0] - b[0], a[1] - b[1], a[2] - b[2]


def cross(a: Vec3, b: Vec3) -> Vec3:
    return (
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    )


def normalized(vector: Vec3) -> Vec3:
    scale = max(map(abs, vector))
    if scale == 0:
        raise ValueError("A normal must have nonzero length.")
    x, y, z = (component / scale for component in vector)
    length = math.hypot(x, y, z)
    return x / length, y / length, z / length


def scaled_face(points: list[Vec3]) -> list[Vec3]:
    offsets = [difference(point, points[0]) for point in points]
    scale = max(abs(value) for point in offsets for value in point)
    if not math.isfinite(scale):
        raise ValueError("Face coordinates are too far apart.")
    if scale == 0:
        return offsets
    return [(x / scale, y / scale, z / scale) for x, y, z in offsets]


def convex_quad(points: list[Vec3]) -> bool:
    # The diagonals' cross product is the quadrilateral's area vector.
    # Project onto the axis with the largest projected area before validating turns.
    area = cross(points[2], difference(points[3], points[1]))
    axis = max(range(3), key=lambda i: abs(area[i]))
    turns = [
        cross(difference(points[i], points[i - 1]), difference(points[(i + 1) % 4], points[i]))[
            axis
        ]
        for i in range(4)
    ]
    return all(turn > FACE_EPSILON for turn in turns) or all(turn < -FACE_EPSILON for turn in turns)


def turn_2d(a: Vec2, b: Vec2, c: Vec2) -> float:
    return (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])


def segments_intersect(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool:
    for axis in (0, 1):
        lower = max(min(a[axis], b[axis]), min(c[axis], d[axis]))
        upper = min(max(a[axis], b[axis]), max(c[axis], d[axis]))
        if lower > upper + FACE_EPSILON:
            return False
    for start, end, first, second in ((a, b, c, d), (c, d, a, b)):
        sides = turn_2d(start, end, first), turn_2d(start, end, second)
        if min(sides) > FACE_EPSILON or max(sides) < -FACE_EPSILON:
            return False
    return True


def inside_or_on_triangle(point: Vec2, a: Vec2, b: Vec2, c: Vec2, winding: float) -> bool:
    return min(
        winding * turn_2d(a, b, point),
        winding * turn_2d(b, c, point),
        winding * turn_2d(c, a, point),
    ) >= -FACE_EPSILON


def triangulate_polygon(
    corners: tuple[Corner, ...], points: list[Vec3]
) -> list[tuple[Corner, Corner, Corner]]:
    # Summing the cross products gives the polygon's oriented area vector, even
    # when the first three corners are collinear or form a concave turn.
    edges = [cross(a, b) for a, b in zip(points, points[1:] + points[:1])]
    area = tuple(math.fsum(components) for components in zip(*edges))
    length = math.hypot(*area)
    if length <= FACE_EPSILON:
        raise ValueError("Polygon is degenerate or self-intersecting.")
    if any(
        abs(math.fsum(x * n for x, n in zip(point, area))) > length * PLANAR_TOLERANCE
        for point in points
    ):
        raise ValueError("Polygon is nonplanar; triangulate it in the source model.")

    # Use the projection with the largest signed area to find diagonals.
    # The output still uses the original 3D corners and their attributes.
    axis = max(range(3), key=lambda index: abs(area[index]))
    projected = [(point[(axis + 1) % 3], point[(axis + 2) % 3]) for point in points]
    winding = math.copysign(1, area[axis])
    boundary = list(zip(projected, projected[1:] + projected[:1]))
    if any(math.hypot(b[0] - a[0], b[1] - a[1]) <= FACE_EPSILON for a, b in boundary):
        raise ValueError("Polygon has a repeated corner.")
    for index, (a, b) in enumerate(boundary):
        end = len(boundary) - 1 if index == 0 else len(boundary)
        for c, d in boundary[index + 2:end]:
            if segments_intersect(a, b, c, d):
                raise ValueError("Polygon is self-intersecting.")

    remaining = list(range(len(corners)))
    triangles = []
    cursor = 0
    while len(remaining) > 3:
        for offset in range(len(remaining)):
            index = (cursor + offset) % len(remaining)
            middle = remaining[index]
            previous = remaining[index - 1]
            following = remaining[(index + 1) % len(remaining)]
            a, b, c = projected[previous], projected[middle], projected[following]
            if winding * turn_2d(a, b, c) <= FACE_EPSILON:
                continue
            # A corner on a diagonal also blocks the ear. Keeping it avoids
            # losing data at collinear boundary corners.
            if any(
                inside_or_on_triangle(projected[other], a, b, c, winding)
                for other in remaining
                if other not in (previous, middle, following)
            ):
                continue
            triangles.append((corners[previous], corners[middle], corners[following]))
            del remaining[index]
            # Resume past the next corner to distribute diagonals around the face.
            cursor = index + 1
            break
        else:
            raise ValueError("Polygon could not be triangulated without a degenerate triangle.")
    a_index, b_index, c_index = remaining
    a, b, c = projected[a_index], projected[b_index], projected[c_index]
    if winding * turn_2d(a, b, c) <= FACE_EPSILON:
        raise ValueError("Polygon could not be triangulated without a degenerate triangle.")
    triangles.append((corners[a_index], corners[b_index], corners[c_index]))
    return triangles


def triangulate(
    corners: tuple[Corner, ...], model: Model
) -> tuple[list[tuple[Corner, Corner, Corner]], bool]:
    for corner in corners:
        for index, count, label in (
            (corner.position, len(model.positions), "Position"),
            (corner.uv, len(model.texcoords), "UV"),
            (corner.normal, len(model.normals), "Normal"),
        ):
            if index is not None and index >= count:
                raise ValueError(f"{label} index {index + 1} is out of range.")
    points = scaled_face([model.positions[corner.position] for corner in corners])
    if len(corners) > 4:
        return triangulate_polygon(corners, points), False
    normal = cross(points[1], points[2])
    length = math.hypot(*normal)
    if len(corners) == 3:
        if length <= FACE_EPSILON:
            return [], False
        a, b, c = corners
        return [(a, b, c)], False
    if not convex_quad(points):
        raise ValueError("Quad is concave, self-intersecting or degenerate; export it triangulated.")
    a, b, c, d = corners
    off_plane = abs(sum(x * n for x, n in zip(points[3], normal))) / length
    # Common OBJ exporters round coordinates, so very small offsets are expected.
    return [(a, b, c), (a, c, d)], off_plane > PLANAR_TOLERANCE


def read_obj(path: Path) -> Model:
    """Read an OBJ, resolving relative indices at the face where they occur."""
    path = path.resolve()
    model = Model()
    material: str | None = None
    smoothing: str | None = None
    object_name = group = ""
    faces: list[tuple[int, tuple[Corner, ...], str | None, str | None, str, str]] = []
    libraries: set[Path] = set()
    ignored: set[str] = set()
    for line, operation, args in statements(path):
        try:
            if operation == "v":
                x, y, z, *extra = numbers(args, 3)
                model.positions.append((x, y, z))
                if extra and extra != [1.0]:
                    ignored.add("extra vertex components")
            elif operation == "vt":
                u, *extra = numbers(args, 1, 3)
                model.texcoords.append((u, extra[0] if extra else 0.0))
                if len(extra) == 2 and extra[1] != 0:
                    ignored.add("third texture coordinate")
            elif operation == "vn":
                x, y, z = numbers(args, 3, 3)
                model.normals.append(normalized((x, y, z)))
            elif operation == "f":
                words = args.split()
                if len(words) < 3:
                    raise ValueError("A face needs at least three corners.")
                corners = tuple(read_corner(word, model) for word in words)
                faces.append((line, corners, material, smoothing, object_name, group))
            elif operation == "o":
                object_name = args
            elif operation == "g":
                group = args
            elif operation == "usemtl":
                material = required_name(args, operation)
            elif operation == "s":
                value = required_name(args, operation)
                smoothing = None if value.lower() in {"off", "0"} else value
            elif operation == "mtllib":
                for library in material_paths(path.parent, args):
                    library = library.resolve()
                    if library not in libraries:
                        libraries.add(library)
                        if library.is_file():
                            read_materials(library, model)
                        else:
                            model.warnings.append(f"{path}:{line}: missing material library {library}.")
            elif operation in {"p", "l", "curv", "curv2", "surf", "call"}:
                ignored.add(operation)
        except ValueError as error:
            raise ValueError(f"{path}:{line}: {error}") from error

    degenerate = 0
    nonplanar = 0
    for line, corners, material, smoothing, object_name, group in faces:
        try:
            triangles, off_plane = triangulate(corners, model)
        except ValueError as error:
            raise ValueError(f"{path}:{line}: {error}") from error
        degenerate += not triangles
        nonplanar += off_plane
        for triangle in triangles:
            model.triangles.append(Triangle(triangle, material, smoothing, line, object_name, group))
    if not model.triangles:
        raise ValueError(f"{path}: no usable triangle faces; export the object as a polygon mesh.")
    if ignored:
        model.warnings.append(f"{path}: ignored {', '.join(sorted(ignored))}.")
    if degenerate:
        model.warnings.append(f"{path}: skipped {degenerate} degenerate triangle(s).")
    if nonplanar:
        model.warnings.append(f"{path}: split {nonplanar} nonplanar quad(s) along the first diagonal.")
    return model
