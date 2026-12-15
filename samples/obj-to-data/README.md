# Wavefront OBJ to AVL BASIC

`obj_to_data.py` converts a static OBJ mesh into an AVL BASIC library with
indexed faces, normals, colors and texture coordinates. Standard Python 3.10
or later is enough for untextured models and 8-bit RGB or RGBA PNG textures.

```powershell
python samples/obj-to-data/obj_to_data.py path/to/model.obj path/to/model.bas
```

Keep the generated library and its PNGs together. The original filenames
referenced by the OBJ and MTL are resolved from those source files during
conversion. The generated library loads its PNGs from its own directory.
The [KayKit cabinet sample](../3d-kaykit-cabinet.bas) shows a generated library in use.

```basic
10 IMPORT "model.bas" AS Model
20 MODE 640 : SCREEN : MAT BASE 0
30 DIM D(WIDTH-1,HEIGHT-1),V(0,0),F(0,0),UV(0,0,0)
40 CALL Model.LoadMesh(1,V,F,UV)
50 TEX$=Model.FNTexture$(1)
60 MESHPOSE 0,0,0,0,0,0
70 MESHCAMERA 0,0,4,0,0,0,420
80 MESHLIGHT -2,2,2,.4,1,.1
90 PAPER 0 : CLG OFFSCREEN : MAT D=0
100 IF TEX$="" THEN GMESH D,V,F SCENE ELSE TMESH TEX$,D,V,F,UV SCENE
110 FRAME : PAUSE 3000 : SCREEN CLOSE : END
```

The example shows the model for three seconds. `PAUSE` takes milliseconds.

`Model.FNPartCount()` gives the number of parts, numbered from 1. Load a
part once into its own arrays with `LoadMesh` and keep its texture string
from `FNTexture$`. An empty string identifies an untextured part. Draw all
parts with the same depth array and scene. Clear the depth array once
per frame. Set the pose and camera to frame the model using its original
coordinates.

If you generated a library with the converter bundled with AVL BASIC 1.8.0,
run the current converter on the original OBJ to get the English routine names.

## Place a model on the floor

OBJ files use the units chosen by the author. For a room measured in meters,
this command makes a chair 95 cm tall and puts its origin at floor level in
the middle of its footprint. Place it with `MESHPOSE X,0,Z,0,Angle,0`.

```powershell
python samples/obj-to-data/obj_to_data.py chair.obj chair.bas --center --ground --height .95 --bounds
```

By default the converter keeps the original coordinates. Each option works
independently. `--center` aligns the X and Z midpoints with zero. `--ground`
places the lowest Y at zero. Choose one of `--width`, `--height`, `--depth`
or `--scale` to resize the entire model uniformly. For example, `--scale .01`
converts centimeters to meters. All parts move together.

## Find the bounds and names

`--bounds` adds a small directory to the library. You can get the dimensions
for collision checks without loading the vertices or the texture.

```basic
10 IMPORT "chair.bas" AS Chair
20 DIM B(1,2)
30 CALL Chair.LoadBounds(0,B)
40 HalfWidth=(B(1,0)-B(0,0))/2
50 HalfDepth=(B(1,2)-B(0,2))/2
60 PRINT HalfWidth,HalfDepth
```

Part 0 in `LoadBounds` covers the entire model. Parts 1 through
`FNPartCount()` each have their own bounds. Rows 0 and 1 hold the minimum
and maximum X, Y, Z in model coordinates, after conversion. For a part
already placed or rotated in the scene, use `MESHBOUNDS V,B SCENE` on its
loaded vertices to get the world coordinates.

By default faces sharing a material are combined. To keep distinct objects
from a single OBJ, add `--split objects` or use `--split groups` for OBJ
groups. Both include `--bounds`. Each object can have several parts when
materials differ or some faces lack texture coordinates.

```powershell
python samples/obj-to-data/obj_to_data.py room.obj room.bas --split objects
```

```basic
10 IMPORT "room.bas" AS Room
20 DIM B(1,2)
30 FOR P=1 TO Room.FNPartCount()
40 CALL Room.LoadBounds(P,B)
50 PRINT Room.FNObject$(P),Room.FNMaterial$(P),B(0,0),B(1,0)
60 NEXT P
```

`FNObject$` returns the selected `o` or `g` name, or an empty string when
absent or splitting is off. Use distinct names. Repeated names are combined,
and a `g` line listing several groups counts as one label. A double quote in
a name becomes an apostrophe in BASIC.

## Make a lighter model for distant views

Only `--lod` requires Blender. Choose a separate output file for the distant
version. The fraction is the approximate share of triangles to keep.

```powershell
python samples/obj-to-data/obj_to_data.py chair.obj chair-far.bas --lod .5 --center --ground --height .95
```

The converter runs Blender in the background. Use `--blender "path/to/blender"`
if the executable is outside your PATH. Blender simplifies each part separately,
updates per-corner texture coordinates and recalculates normals. Parts with
four triangles or fewer are kept as supplied. Sizing and alignment happen
after simplification. Check silhouettes, seams and small details before using
the result. Load both versions once and choose which one to draw in BASIC.

## Export tips

The converter accepts triangles, convex quads and simple planar polygons
with five or more corners, including concave polygons. Quads are split along
their first diagonal. Larger faces are split into triangles that use the
original corners, UVs and vertex normals and keep the original winding.
The converter resolves positive and negative OBJ indices and uses smoothing
groups when generating missing normals. It tolerates small deviations from
the plane caused by export rounding. Fix self-intersecting polygons and
triangulate substantially nonplanar faces and concave quads in your modeling
tool before exporting. Export curves and free-form surfaces as polygon meshes.

For materials, export a diffuse color (`Kd`) and an optional image
(`map_Kd`) with UVs. Compatible PNGs are copied as-is, and `TMESH` uses their
RGB colors. For JPEG, indexed PNG or other image formats, save the image as
an 8-bit RGB PNG and update `map_Kd`, or install Pillow with
`python -m pip install Pillow` to let the converter do it.

For leaves or fences, add `--cutout` to load textures with `BLOAD ... AS RGBA`.
`TMESH` skips texels with alpha below 128 and draws the rest as opaque.
With this option, indexed and grayscale PNGs also work without Pillow.
Store the alpha in the diffuse texture. Separate opacity maps, translucency,
reflections, bump mapping and texture-map options are outside this subset.
The converter reports missing textures and uses the diffuse color for those faces.
