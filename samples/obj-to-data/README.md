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
The [KayKit cabinet sample](../g-kaykit-cabinet.bas) shows a generated library in use.

```basic
10 IMPORT "model.bas" AS Model
20 MODE 640 : SCREEN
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

Use opaque materials, since translucency, cutouts, reflections, bump mapping
and texture-map options are outside this subset. The converter reports
missing textures and uses the diffuse color for those faces.
