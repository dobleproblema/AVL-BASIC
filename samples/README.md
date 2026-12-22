# AVL BASIC sample gallery

Explore the built-in 3D engine in the first two demos. The **175 runnable
programs** also include games, numerical algorithms, interactive explorers,
and focused teaching examples.

The 23 visual highlights below are followed by the complete
175-program catalog. On GitHub, select any image or program name
to inspect its BASIC source.

See the [historical examples](historical/README.md) for earlier implementations
and their current counterparts.

Try the [seven short 3D examples](#short-3d-examples) to explore the mesh commands one step at a time.

To find a program in AVL BASIC, enter `CD "/samples"` and filter by prefix.
Use `CAT "3d-*.bas"` for 3D examples, `CAT "3d-mesh-*.bas"` for the seven short
examples, or `CAT "game-*.bas"` for playable games. Try `RUN "3d-mesh-lights.bas"`.

## Start here

<table>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-furniture-room-lights"></a><a id="highlight-3d-furniture-room-lights"></a>
  <a href="3d-furniture-room-lights.bas"><img src="showcase/3d-furniture-room-lights.png" alt="Red and blue lamps cast shadows on opposite walls and on either side of the cactus on the coffee table" width="100%"></a><br>
  <strong>1. KayKit Room with Two Lamps</strong><br>
  Click either lamp or press 1 or 2. Hold the left mouse button on the armchair and use WASD to move it and its two shadows.<br>
  <sub>Imported models · picking · independent shadow maps</sub><br>
  <code>RUN "/samples/3d-furniture-room-lights.bas"</code><br>
  <a id="highlight-g-furniture-room"></a><a id="highlight-3d-furniture-room"></a>
  <a href="3d-furniture-room.bas">Daylight variant</a> · <a href="showcase/3d-furniture-room.png">Screenshot</a>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-utah-teapot"></a><a id="highlight-3d-utah-teapot"></a>
  <a href="3d-utah-teapot.bas"><img src="showcase/3d-utah-teapot.png" alt="Utah Teapot rendered in AVL BASIC" width="100%"></a><br>
  <strong>2. Utah Teapot</strong><br>
  Load Frank Crow's 1987 Utah Teapot from DATA, switch between flat and Gouraud shading, and move the light with the mouse.<br>
  <sub>Gouraud shading with GMESH SCENE · model data · depth-tested line and triangle</sub><br>
  <code>RUN "/samples/3d-utah-teapot.bas"</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-dustline"></a><a id="highlight-game-dustline"></a>
  <a href="game-dustline.bas"><img src="showcase/game-dustline.png" alt="Dustline running in AVL BASIC" width="100%"></a><br>
  <strong>3. Dustline</strong><br>
  Race a banked dirt circuit with controllable drifts, persistent pixel mud, ramp jumps, a session-best ghost and colored sector times. Press 1 for 960×540 or 2 for 1280×720.<br>
  <sub><strong>Shows:</strong> DEF SUB · multiline DEF FN · LOCAL · array references · block IF · procedure error handling · BLOAD · TRECTANGLE · ALPHA · fixed-step physics · KEYDOWN · AUDIO · sequential files · spatial indexing · MODE · SCREEN FULL · SCREEN SYNC</sub><br>
  <code>RUN "/samples/game-dustline.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-raytracer"></a><a id="highlight-3d-raytracer"></a>
  <a href="3d-raytracer.bas"><img src="showcase/3d-raytracer.png" alt="Ray Tracer running in AVL BASIC" width="100%"></a><br>
  <strong>4. Ray Tracer</strong><br>
  A 640×480 glass-and-mirrors scene ray-traced entirely in BASIC.<br>
  <sub><strong>Shows:</strong> ray tracing · Fresnel · reflection and refraction</sub><br>
  <code>RUN "/samples/3d-raytracer.bas"</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-arkanoid"></a><a id="highlight-game-arkanoid"></a>
  <a href="game-arkanoid.bas"><img src="showcase/game-arkanoid.png" alt="AVL Arkanoid running in AVL BASIC" width="100%"></a><br>
  <strong>5. AVL Arkanoid</strong><br>
  A playable brick-breaker with stereo sound effects and sprite/color collisions.<br>
  <sub><strong>Shows:</strong> sprite collisions · color collisions · mouse input · AUDIO · WAV</sub><br>
  <code>RUN "/samples/game-arkanoid.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-bigbang"></a>
  <a href="g-bigbang.bas"><img src="showcase/g-bigbang.png" alt="Big Bang running in AVL BASIC" width="100%"></a><br>
  <strong>6. Big Bang</strong><br>
  Thousands of pixels explode into particles and reassemble as a second image.<br>
  <sub><strong>Shows:</strong> BLOAD · TEST · particle morphing</sub><br>
  <code>RUN "/samples/g-bigbang.bas"</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-crystal"></a><a id="highlight-game-crystal"></a>
  <a href="game-crystal.bas"><img src="showcase/game-crystal.png" alt="Crystal Siege running in AVL BASIC" width="100%"></a><br>
  <strong>7. Crystal Siege</strong><br>
  Rescue the golden core, then demolish one of three crystal constructions with ten shots; switch between three 4:3 resolutions, fullscreen and windowed presentation. Starts in a window with the mouse pointer hidden.<br>
  <sub><strong>Shows:</strong> GOSUB · shared arrays · fixed-step Verlet/PBD · GTRIANGLE · depth buffer · AUDIO · WAV · CSV</sub><br>
  <code>RUN "/samples/game-crystal.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-dungeon"></a><a id="highlight-game-dungeon"></a>
  <a href="game-dungeon.bas"><img src="showcase/game-dungeon.png" alt="Shadows from blue and amber wall torches cross the floor of a stone maze" width="100%"></a><br>
  <strong>8. AVL Dungeon</strong><br>
  Find the key and escape by torchlight. Press L to compare four lighting modes. In LIVE, up to four torches cast moving shadows.<br>
  <sub>TMESH · coloured lights · shadow maps · original music and sound effects</sub><br>
  <code>RUN "/samples/game-dungeon.bas"</code><br>
  <a href="historical/game-dungeon.bas">Original with raycasting</a> · <a href="historical/game-dungeon.png">Screenshot</a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-animation2"></a><a id="highlight-3d-animation2"></a>
  <a href="3d-animation2.bas"><img src="showcase/3d-animation2.png" alt="Real-Time Moving Light running in AVL BASIC" width="100%"></a><br>
  <strong>9. Real-Time Moving Light</strong><br>
  A rotating light shades a mathematical surface while the camera stays fixed; SPACE pauses motion and C toggles the 60 FPS cap.<br>
  <sub><strong>Shows:</strong> MAT · @ · GTRIANGLE · procedural mesh · moving light · vertex lighting · FRAME</sub><br>
  <code>RUN "/samples/3d-animation2.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-voxel"></a><a id="highlight-3d-voxel"></a>
  <a href="3d-voxel.bas"><img src="showcase/3d-voxel.png" alt="Voxel World running in AVL BASIC" width="100%"></a><br>
  <strong>10. Voxel World</strong><br>
  Fly over a procedural landscape with filtered lighting, cached fog colors and adjustable viewing distance.<br>
  <sub><strong>Shows:</strong> voxel terrain · procedural generation · lighting · fog · FRAME</sub><br>
  <code>RUN "/samples/3d-voxel.bas"</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-smoke"></a>
  <a href="g-smoke.bas"><img src="showcase/g-smoke.png" alt="Smoke Simulation running in AVL BASIC" width="100%"></a><br>
  <strong>11. Smoke Simulation</strong><br>
  Interactive two-dimensional fluid simulation with pressure projection, vorticity and smoothly shaded dye.<br>
  <sub><strong>Shows:</strong> fluid simulation · MAT · bilinear interpolation · FRAME</sub><br>
  <code>RUN "/samples/g-smoke.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-fmandelbrot"></a>
  <a href="g-fmandelbrot.bas"><img src="showcase/g-fmandelbrot.png" alt="Mandelbrot Explorer running in AVL BASIC" width="100%"></a><br>
  <strong>12. Mandelbrot Explorer</strong><br>
  Scroll up or down to zoom around the pointer, or left-click to zoom in and recenter.<br>
  <sub><strong>Shows:</strong> complex iteration · ON MOUSE WHEEL · MOUSEWHEEL · SCALE</sub><br>
  <code>RUN "/samples/g-fmandelbrot.bas"</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-chess960"></a>
  <a href="g-chess960.bas"><img src="showcase/g-chess960.png" alt="Chess960 Generator running in AVL BASIC" width="100%"></a><br>
  <strong>13. Chess960 Generator</strong><br>
  Generate legal Chess960 back ranks, rendered with real pieces and one-key rerolls.<br>
  <sub><strong>Shows:</strong> DEF SUB · constrained randomization · sprites</sub><br>
  <code>RUN "/samples/g-chess960.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-maze"></a>
  <a href="g-maze.bas"><img src="showcase/g-maze.png" alt="Maze Generator running in AVL BASIC" width="100%"></a><br>
  <strong>14. Maze Generator</strong><br>
  A fresh maze appears with its solution stitched through it in a dashed path.<br>
  <sub><strong>Shows:</strong> DFS/Prim · bit masks · path reconstruction</sub><br>
  <code>RUN "/samples/g-maze.bas"</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-jelly"></a>
  <a href="g-jelly.bas"><img src="showcase/g-jelly.png" alt="Jelly running in AVL BASIC" width="100%"></a><br>
  <strong>15. Jelly</strong><br>
  Ten thousand points fold into a living neon form.<br>
  <sub><strong>Shows:</strong> parametric plotting · offscreen rendering · FRAME</sub><br>
  <code>RUN "/samples/g-jelly.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-balls"></a>
  <a href="g-balls.bas"><img src="showcase/g-balls.png" alt="Colliding Balls running in AVL BASIC" width="100%"></a><br>
  <strong>16. Colliding Balls</strong><br>
  Fifty numbered sprites bounce and collide without full clears.<br>
  <sub><strong>Shows:</strong> sprite collisions · dirty redraw · COLMODE</sub><br>
  <code>RUN "/samples/g-balls.bas"</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-ftree4"></a>
  <a href="g-ftree4.bas"><img src="showcase/g-ftree4.png" alt="Animated Tree running in AVL BASIC" width="100%"></a><br>
  <strong>17. Animated Tree</strong><br>
  Animated swaying tree redraws recursive branches each frame.<br>
  <sub><strong>Shows:</strong> simulated recursion · EVERY · offscreen rendering</sub><br>
  <code>RUN "/samples/g-ftree4.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-old-school"></a>
  <a href="g-old-school.bas"><img src="showcase/g-old-school.png" alt="Old-School Demo running in AVL BASIC" width="100%"></a><br>
  <strong>18. Old-School Demo</strong><br>
  A demoscene postcard with a starfield, copper bars, sine scroller and original looping music.<br>
  <sub><strong>Shows:</strong> 3D starfield · SPRITE$ · sine scroller · AUDIO · WAV</sub><br>
  <code>RUN "/samples/g-old-school.bas"</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-bifurcation"></a>
  <a href="g-bifurcation.bas"><img src="showcase/g-bifurcation.png" alt="Bifurcation Explorer running in AVL BASIC" width="100%"></a><br>
  <strong>19. Bifurcation Explorer</strong><br>
  Explore chaos by clicking into a rainbow logistic-map bifurcation diagram.<br>
  <sub><strong>Shows:</strong> logistic map · Lyapunov exponent · mouse zoom</sub><br>
  <code>RUN "/samples/g-bifurcation.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-knot-light"></a><a id="highlight-3d-knot-light"></a>
  <a href="3d-knot-light.bas"><img src="showcase/3d-knot-light.png" alt="Procedural Knot Light running in AVL BASIC" width="100%"></a><br>
  <strong>20. Procedural Knot Light</strong><br>
  A nearby mouse-controlled point light shades a smooth tubular knot drawn with GMESH SCENE. SPACE pauses rotation while the light stays active, C toggles the 60 FPS cap and ESC exits.<br>
  <sub><strong>Shows:</strong> GMESH · SCENE · parametric mesh · smooth normals · point lighting · MOUSE · depth buffer</sub><br>
  <code>RUN "/samples/3d-knot-light.bas"</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-shadow-adaptive"></a><a id="highlight-g-shadow"></a><a id="highlight-3d-shadow"></a>
  <a href="3d-shadow.bas"><img src="showcase/3d-shadow.png" alt="Arch Shadows running in AVL BASIC" width="100%"></a><br>
  <strong>21. Arch Shadows</strong><br>
  Move the light with the mouse to cast shadows on the arch and floor. Q cycles through four shadow map resolutions, S toggles shadows, C toggles the 60 FPS cap and ESC exits.<br>
  <sub><strong>Shows:</strong> GMESH · SCENE · MESHCAMERA · MESHLIGHT · MESHSHADOW SCALE · MESHSHADOW MAP · MESHSHADOW USE · MESHPROJECT</sub><br>
  <code>RUN "/samples/3d-shadow.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="highlight-g-cloth"></a><a id="highlight-3d-cloth"></a>
  <a href="3d-cloth.bas"><img src="showcase/3d-cloth.png" alt="Cloth running in AVL BASIC" width="100%"></a><br>
  <strong>22. Cloth</strong><br>
  Watch satin cloth fall and drape over a sphere in real time; SPACE pauses, R restarts the fall, and mouse dragging pulls the fabric while it runs.<br>
  <sub><strong>Shows:</strong> DEF SUB · DEF FN · LOCAL · array references · block IF · MAT · XPBD · GTRIANGLE · fixed-step physics · state interpolation · MOUSE · FRAME</sub><br>
  <code>RUN "/samples/3d-cloth.bas"</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
  <a id="highlight-g-kaykit-cabinet"></a><a id="highlight-3d-kaykit-cabinet"></a>
  <strong><a href="3d-kaykit-cabinet.bas">23. KayKit Decorated Cabinet</a></strong><br>
  Import the cabinet used in Room from a BASIC library that supplies its mesh DATA and loads its separate PNG texture. Edit <code>FOC</code> and <code>CAMZ</code> to compare zooming with moving the camera. Change <code>LIGHTX</code>, <code>LIGHTY</code> and <code>LIGHTZ</code> to move the light, or <code>RY</code> to rotate the model in degrees.<br>
  <sub><strong>Shows:</strong> IMPORT · DATA · TMESH · SCENE · MESHCAMERA · MESHLIGHT · MESHPOSE</sub><br>
  <code>RUN "/samples/3d-kaykit-cabinet.bas"</code><br><br>
  <a id="highlight-g-kaykit-cabinet2"></a><a id="highlight-3d-kaykit-cabinet2"></a>
  <strong><a href="3d-kaykit-cabinet2.bas">Animated version</a></strong><br>
  <a href="3d-kaykit-cabinet2.bas"><img src="showcase/3d-kaykit-cabinet.png" alt="The animated KayKit cabinet with its controls and FPS display" width="100%"></a><br>
  Move the mouse to move the light. T toggles the texture, SPACE pauses rotation, and ESC exits. The display shows measured FPS.<br>
  <code>RUN "/samples/3d-kaykit-cabinet2.bas"</code>
</td>
<td width="50%" valign="top">
  <a id="short-3d-examples"></a>
  <strong>Seven short 3D examples</strong><br>
  Each program loads one KayKit model. Try the change suggested in the code and run it again.<br><br>
  <a href="3d-mesh-measure.bas"><img src="showcase/3d-mesh-measure.png" alt="The cabinet with a vertical ruler showing its height of 1.83 units" width="100%"></a><br>
  <a href="3d-mesh-measure.bas">Measure the cabinet</a> with a 3D ruler.<br>
  <a href="3d-mesh-lights.bas">Light a sofa</a> from two sides.<br>
  <a href="3d-mesh-fog.bas">Compare fog and clipping</a> on two rows of lamps.<br>
  <a href="3d-mesh-visible.bas">Skip pots outside the view</a> and count the <code>TMESH</code> calls.<br>
  <a href="3d-mesh-pick.bas">Click a chair</a> to turn it.<br>
  <a href="3d-mesh-cutout.bas">Look through a porthole</a> in a PNG texture.<br>
  <a href="3d-mesh-shadow.bas">Cast a shadow</a> on the ground.
</td>
</tr>
</table>

Every image above was captured from the real Rust runtime.

## Suggested learning routes

- **From solid meshes to perspective textures.** `3d-cube2.bas` uses one mesh from DATA and one depth buffer to draw two cubes with `FMESH`. `3d-cube-mesh.bas` switches among flat colors, Gouraud shading and texture mapping for a single cube. In `3d-cube-tquad.bas`, press T to compare one `TMESH` call with six `TQUAD` calls for the same textured cube.
- **Compare texture filters up close and at a distance.** In [the two cubes](3d-cube-bilinear.bas), press 0 for a front view, then T to compare the macaw’s beak at 64 × 64 and 32 × 32 with bilinear filtering off and on. On [the moving floor](3d-mipmap.bas), watch how mipmapping reduces shimmer in the distance. Press Space to pause either demo and F to swap sides.
- **Load a textured mesh from a library.** [`3d-kaykit-cabinet.bas`](3d-kaykit-cabinet.bas) imports the same [mesh library](lib/furniture-bits/cabinet_medium_decorated/cabinet_medium_decorated.bas) as Room, loads its separate PNG texture, and draws the cabinet with `TMESH ... SCENE`. [OBJ-to-DATA guide](obj-to-data/README.md).
- **Build a room from imported models.** [`3d-furniture-room-lights.bas`](3d-furniture-room-lights.bas) uses `MESHBOUNDS` to place the table on the rug and the cactus on the table. `MESHPICK` identifies the visible object under the mouse. Press Q to change the resolution of both shadow maps. Moving the armchair updates them. The [interior module](lib/furniture-room/interior.bas) builds the walls, floor, door and openwork wall decoration.
- **See which light casts each shadow.** In [the two-lamp room](3d-furniture-room-lights.bas), each light’s shadow map includes the other lamp, even when it is off. Press 1 to switch off the red lamp and see its shadow on the left wall. Press 1 again, then 2, to see the blue lamp's shadow across the picture on the right wall. In the [daylight variant](3d-furniture-room.bas), watch the cactus’s shadow on the table. Press M to switch between per-light and global shadows, then press L to turn off the lamp and see the daylight alone.
- **Interpolate colors and hide faces with depth:** `3d-cube3.bas` → `3d-cube-gouraud.bas`.
- **Move a diffuse light with the mouse:** `3d-cube-gouraud.bas` → `3d-cube-light.bas`.
- **Combine perspective textures, lighting, and shared depth:** `3d-cube-tquad.bas` + `3d-cube-light.bas` → `3d-cube-textured-light.bas`; a paused cube and nearby point light expose four vertex brightness values. Move the mouse; F compares nearby/broad light, V toggles vertex markers, SPACE resumes rotation, 1/2 compare texture and lighting, T switches quads/triangles, G toggles the Gouraud fin, M animates the light, C toggles the frame-rate cap, and ESC exits. The four light samples are interpolated across two triangles; a small spot within a face needs explicit subdivision or per-pixel lighting.
- **Cut holes in 2D textured shapes:** `g-texture-transparent.bas`; compare opaque and transparent rows over a checkerboard. Four columns show TRECTANGLE with automatic UVs, TRECTANGLE with repeating UVs, TTRIANGLE, and TQUAD. Adding final color 6 (magenta) opens the grille holes, just as in SPRITE; ESC exits.
- **Fade a flying fairy over a picture.** `g-sprite-alpha.bas` loads the shared fairy PNG as RGB and uses a black color key for the empty area. `SPRITE MOVE ... ALPHA` fades the entire fairy from 0% to 100% over an anime background.
- **Give parts of a sprite different opacity.** `g-sprite-layers.bas` loads the same PNG as RGBA, crops its transparent margins with `CROP$` and moves one fairy with an opaque body and wings at about 70% opacity.
- **See through a rotating textured cube:** `g-texture-transparent.bas` → `3d-cube-transparent.bas`; six perspective-correct grille faces share depth with a four-corner Gouraud background, so each hole reveals the farther faces or the interpolated background colors.
- **Explore light on curves and overlapping surfaces:** `3d-cube-light.bas` → `3d-knot-light.bas`.
- **Compare lighting in a 3D maze.** [AVL Dungeon](game-dungeon.bas) starts in LIVE with up to four independent shadow maps at 25% scale. Watch the shadows move with the flames. Press **L** to try FLAT (uniform lighting), COLOR (flickering lights) and SHADOWS (cached shadows), then return to LIVE. Both shadow modes give visible torches priority over those behind walls or outside the camera's field of view. Turn a corner to see how the game fades between shadows as torches exchange maps (BLEND). **Q** changes the map scale (100%, 75%, 50% or 25%). **F** turns off VSYNC for an uncapped FPS comparison.
- **Explore the same maze with different techniques.** Compare [the current game](game-dungeon.bas) with the [original](historical/game-dungeon.bas) and its [CPC sound variant](game-dungeon-cpc.bas). The classic versions use raycasting for walls and `TQUAD` for floor and ceiling tiles. **Q** changes their wall resolution. The CPC version plays three synthesized voices instead of WAV files. All three start at 960×540 with VSYNC on. Use **WASD** and the **arrow keys** to move and turn, **Space** to run and **E** to open the gate. **M** shows the map, **V** cycles the resolution, **U** and **J** switch between fullscreen and windowed mode, **B** toggles music, **N** mutes sound, **R** restarts and **Esc** exits.
  Dungeon, Arkanoid, Dustline and Crystal hide the operating-system pointer during play. Mouse controls and Crystal's aiming reticle remain available. Crystal starts in a window; U selects fullscreen, J selects a window and Alt+Enter toggles.
- **Cast shadows from a movable light.** [`3d-shadow.bas`](3d-shadow.bas) saves the view from the light with `MESHSHADOW MAP D,1`. A single `MESHSHADOW USE 1` lets the arch cast shadows on itself and the floor. AVL BASIC adjusts the depth bias automatically for each triangle. Press Q to try `MESHSHADOW SCALE` at 100%, 75%, 50% and 25%. The program reuses the map until the light moves or the resolution changes.
- **Explore the original shadow algorithms.** Compare the [uniform floor grid](historical/g-shadow.bas) with the [adaptive grid](historical/g-shadow-adaptive.bas) to see how the second version reduces the number of triangles it draws.
- **Animate the camera, then move the light:** `3d-animation.bas` → `3d-animation2.bas`.
- **Watch and interact with falling cloth:** `3d-cloth.bas`; pause the simulation, restart the fall, or pull the fabric with the mouse.
- **Apply per-vertex shading and perspective:** `3d-animation.bas` uses `MAT` and `@` to combine coordinates with brightness and perspective factors; `3d-animation2.bas` applies `@` to the colors as its light rotates.
- **Use array arithmetic in a simulation:** `3d-cloth.bas` uses `MAT` for particle velocities and light-space coordinates. Its default 128×128 shadow map and 3×3 filter preserve the original penumbra width; set `ShadowSize=256` and `ShadowPcf=5` to restore the original shadow quality. Physical resolution and solver passes stay unchanged.
- **Organize larger BASIC programs:** `3d-cloth.bas`, `game-dungeon.bas` and `game-dungeon-cpc.bas` use named procedures and functions, local variables, array reference parameters, mixed-case names and indented blocks. Short conditions stay inline and closely related statements can share a line with colons. Cloth keeps its solver operations together to avoid extra calls per particle and uses `CONTINUE` to skip inactive constraints and collision candidates in its innermost loops. Its lighting calculation remains a subroutine, while a function validates checkpoint headers. The CPC dungeon retains top-level audio handlers and interrupt-control bridges: `ON SQ`, `DI` and `EI` have procedure restrictions, and a queue callback can interrupt a function, where `CALL` is forbidden. Those handlers keep their legacy `GOSUB`/`RETURN` form.
- **Build a texture mapper, then use the native primitive:** `g-zoomer.bas` →
  `g-zoomer-tquad.bas`.
- **From flat to interpolated light:** `3d-lambert.bas` → `3d-gouraud.bas`.
- **Build a demoscene effect:** `g-starfield.bas` + `g-sine-scroll.bas` →
  `g-old-school.bas`.
- **Compare two tunnel engines:** `g-tunnel.bas` → `g-tunnel-tquad.bas`; two boundary rings and 48 native perspective-correct TQUAD walls replace depth subdivisions. Angular segments still describe the cylindrical geometry.
- **Learn collisions, then build a game:** `g-balls.bas` + `g-sprite5.bas` →
  [`game-arkanoid.bas`](game-arkanoid.bas). To build up to Arkanoid one sprite at a time,
  follow the four-step tutorial in [English](tutorials/arkanoid/README.md) or
  [español](tutorials/arkanoid/README.es.md).
- **Compare canvas size and display presentation:** [`g-widescreen.bas`](g-widescreen.bas) starts at 960×540 with `SCREEN FULL ON` and `SCREEN SYNC ON`. Keys **1–4** select the canvas, **F** selects fullscreen and **W** returns to a window; **Alt+Enter** toggles presentation. **V** toggles synchronization and **C** toggles the independent 60 FPS cap. The moving bars use elapsed time, so their speed stays the same. **S** resets graphics state while preserving the presentation and synchronization settings. Try the 4:3 canvas to check mouse coordinates at the black margins; **Esc** closes the window and resets the settings.
- **Compare frame presentation with VSync.** [`g-vsync.bas`](g-vsync.bas) starts at 640×360 with VSync off and no FPS cap. Press **V** to toggle synchronization and **Esc** to exit. The fast vertical bars make tearing visible on displays that show it. The HUD reports measured FPS and the average time spent in the `FRAME` instruction, including any synchronization wait.
- **Drive a scrolling time trial:** [`game-dustline.bas`](game-dustline.bas) combines controllable drifts, banked corners, spectators, persistent pixel mud, a session-best ghost and a saved lap record; [see the running sample](showcase/game-dustline.png). Mud is thrown only while sliding and covers track arrows, wooden planks and kerbs. Run `RUN "/samples/game-dustline.bas"`. Use arrows or WASD to drive, SPACE for the handbrake, P to pause, R to restart, G to show or hide the ghost, M to mute, and ESC to exit. The ghost appears after the first valid lap and is replaced when you improve the session best, accompanied by a brighter lap sound. Colored splits compare each sector with its best time from completed valid session laps; the minimap highlights the latest completed sector until the next split or the finish. Restarting preserves session records and the ghost, and recording continues while the ghost is hidden. Invalid laps and demo laps cannot improve session records. At the title screen, ENTER starts and D runs the demo.
  Dustline starts at 960×540 in fullscreen with the pointer hidden. Press **1** for 960×540 or **2** for 1280×720 during play or on the title screen. Press **V** to toggle display synchronization and **F** to toggle the 60 FPS cap. Use **U** for fullscreen, **J** for a window or **Alt+Enter** to switch between them. On supported Linux XWayland desktops, fullscreen automatically presents through a 1280×720 surface scaled to the monitor, independently of the drawing canvas. Windows and Linux desktops without that capability use ordinary fullscreen.
  Dustline starts with **SYNC ON** and **UNLIMITED** rendering. Synchronization can still wait for display refresh. The HUD shows measured **FPS** and **MAX**, the longest complete frame interval in the last measurement window (about one second), in milliseconds. These intervals include drawing, presentation, synchronization and any frame-limit wait. The game measures them before clamping the time used by physics, so a long stall remains visible. Switching the FPS cap or resolution resets the statistics. Synchronization improves presentation regularity but may add input latency. Physics keeps its fixed 120 Hz timestep in all settings.
  Repeated passes reshape and recolor the existing mud clods. Untouched patches stay fully visible for 25 seconds of driving, then gradually fade over another 45-65 seconds (70-90 seconds in total), so old trails clear without a sudden reset at the finish. Driving over a patch renews it, and pausing also pauses soil aging. Fully faded patches leave the drawing lists while retaining their soil state for later tyre passes. The split display and minimap share vivid green and red highlights.
  The softer tyre-on-dirt sound is audible only while the rear tyres slide fast enough to leave mud marks; it fades out when grip returns or the car becomes airborne.
  Five automatic audio-only gears let the engine pitch rise and fall at shifts, with separate upshift and downshift speeds to prevent hunting. They shape the sound independently of the car physics.
  Curb impacts and hard landings share a short, low thump.
  The prerendered surroundings use faceted lighting and fixed grass color patterns with a limited palette on a two-pixel grid; the dirt track retains its finer granular material. Scenery silhouettes clear the projected track and raised kerbs; directional shadows follow the terrain and remain attached to their objects. The complete finish is baked into the background, adding no drawing work per frame.
  The source also demonstrates modern BASIC: named procedures, multiline functions, local variables, whole-array reference parameters for initialization and sector records, indentation and apostrophe comments. Compound variable names use mixed case, such as `CarScale`. Block IF statements organize longer branches; short conditions remain inline, with or without ELSE, and closely related statements can share a line with colons. Record loading and saving handle their own file errors with procedure-local `ON ERROR` and `RESUME`; the main program retains a global handler for unexpected errors. This organization preserves the approved driving, mud and scenery.
- **Modernize a classic algorithm:** `pimachin.bas` → `pimachin-modern.bas`.
- **Save and recover data:** `f-scores.bas` → `f-text.bas` → `f-records.bas`.
- **Reuse routines across programs.** Run [`rule30.bas`](rule30.bas) for a text pattern, then [`g-cellular-automata.bas`](g-cellular-automata.bas) for an interactive comparison of Rules 30 and 90. Both import [`lib/automata.bas`](lib/automata.bas). `Automata.FNCell(L,C,R,RuleNo)` computes one cell, and `CALL Automata.NextGeneration(Cells,RuleNo)` updates the caller's whole array.

## Full catalog — 175 programs

The catalog separates polished pieces from small, purposeful probes. That
makes the latter easier to find without pretending every test is a headline
demo.

### Showcase animations and retro effects (21)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-g-bernoulli"></a>[`g-bernoulli.bas`](g-bernoulli.bas) | Animated five-lobed radial point curve. | PLOT, ORIGIN, FRAME |
| <a id="sample-g-bernoulli2"></a>[`g-bernoulli2.bas`](g-bernoulli2.bas) | Time-varying radial lobes with cycling colors. | PLOT, trigonometry, FRAME |
| <a id="sample-g-bigbang"></a>[`g-bigbang.bas`](g-bigbang.bas) [★](#highlight-g-bigbang) | Thousands of pixels explode into particles and reassemble as a second image. | BLOAD, TEST, particle morphing |
| <a id="sample-g-black-hole"></a>[`g-black-hole.bas`](g-black-hole.bas) | A moving star field bends around a Schwarzschild black hole, revealing its shadow and Einstein rings. Esc exits. | gravitational lensing, ray geometry, lookup tables, procedural sky |
| <a id="sample-g-bobs"></a>[`g-bobs.bas`](g-bobs.bas) | Six depth-sorted circles orbit in simulated 3D. | 3D projection, depth sorting, FCIRCLE |
| <a id="sample-g-cooperative"></a>[`g-cooperative.bas`](g-cooperative.bas) | Two animations redraw sequentially on each timer pulse. | EVERY, ORIGIN, sequential redraw |
| <a id="sample-g-dot-tunnel"></a>[`g-dot-tunnel.bas`](g-dot-tunnel.bas) | Twisting 3D dot tunnel with star backdrop. | 3D projection, procedural animation, FRAME |
| <a id="sample-g-falling-letters"></a>[`g-falling-letters.bas`](g-falling-letters.bas) | Colorful letters tumble into a pile and spill over both ends of the floor. C toggles the 60 FPS cap, Space restarts and Esc exits. | Bezier curves, TQUAD, rigid body collisions, spatial grid |
| <a id="sample-g-jelly"></a>[`g-jelly.bas`](g-jelly.bas) [★](#highlight-g-jelly) | Ten thousand points fold into a living neon form. | parametric plotting, offscreen rendering, FRAME |
| <a id="sample-g-liquid"></a>[`g-liquid.bas`](g-liquid.bas) | An isometric glass fills from below. Once full, click the water to send a drop falling and watch the waves reflect. Space refills the glass and Esc exits. | shallow-water model, isometric projection, mouse input, FTRIANGLE, TQUAD |
| <a id="sample-g-old-school"></a>[`g-old-school.bas`](g-old-school.bas) [★](#highlight-g-old-school) | A demoscene postcard with a starfield, copper bars, sine scroller and original looping music. | 3D starfield, SPRITE$, sine scroller, AUDIO, WAV |
| <a id="sample-g-roulette"></a>[`g-roulette.bas`](g-roulette.bas) | Rotating colored circle sectors create a pinwheel. | FCIRCLE, animation, DEG |
| <a id="sample-g-scroll"></a>[`g-scroll.bas`](g-scroll.bas) | Diagonal rotating-text scroll with offscreen redraw. | LDIR, LABEL, offscreen rendering |
| <a id="sample-g-sine-scroll"></a>[`g-sine-scroll.bas`](g-sine-scroll.bas) | Hand-built bitmap font bends through a sine wave. | SPRITE$, TEST, bitmap font |
| <a id="sample-g-smoke"></a>[`g-smoke.bas`](g-smoke.bas) [★](#highlight-g-smoke) | Interactive two-dimensional fluid simulation with pressure projection, vorticity and smoothly shaded dye. | fluid simulation, MAT, bilinear interpolation, FRAME |
| <a id="sample-g-starfield"></a>[`g-starfield.bas`](g-starfield.bas) | Two thousand depth-recycled stars flow through 3D. | 3D projection, depth recycling, FRAME |
| <a id="sample-g-sunflower"></a>[`g-sunflower.bas`](g-sunflower.bas) | Animated phyllotaxis spiral with hue cycling. | phyllotaxis, custom RGB, FRAME |
| <a id="sample-g-tunnel-tquad"></a>[`g-tunnel-tquad.bas`](g-tunnel-tquad.bas) | Two boundary rings form a cylindrical tunnel with 48 native perspective-correct textured walls. | TQUAD, perspective correction, depth buffer, cylindrical geometry, texture animation |
| <a id="sample-g-tunnel"></a>[`g-tunnel.bas`](g-tunnel.bas) | BASIC texture lookup creates a block-rendered tunnel. | BLOAD, TEST, texture mapping |
| <a id="sample-g-zoomer-tquad"></a>[`g-zoomer-tquad.bas`](g-zoomer-tquad.bas) | One textured quad produces rotating zoom feedback. | TQUAD, rotation, zoom |
| <a id="sample-g-zoomer"></a>[`g-zoomer.bas`](g-zoomer.bas) | Block-sampled texture mapping powers a retro zoomer. | BLOAD, TEST, block rendering |

### Games, applications, and algorithmic scenes (9)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-g-arkanoid"></a><a id="sample-game-arkanoid"></a>[`game-arkanoid.bas`](game-arkanoid.bas) [★](#highlight-game-arkanoid) | A playable brick-breaker with stereo sound effects and sprite/color collisions. | sprite collisions, color collisions, mouse input, AUDIO, WAV |
| <a id="sample-g-chess960"></a>[`g-chess960.bas`](g-chess960.bas) [★](#highlight-g-chess960) | Generate legal Chess960 back ranks, rendered with real pieces and one-key rerolls. | DEF SUB, constrained randomization, sprites |
| <a id="sample-g-crystal"></a><a id="sample-game-crystal"></a>[`game-crystal.bas`](game-crystal.bas) [★](#highlight-game-crystal) | Rescue the golden core, then demolish one of three crystal constructions with ten shots; switch between three 4:3 resolutions, fullscreen and windowed presentation. Starts in a window with the mouse pointer hidden. | GOSUB, shared arrays, fixed-step Verlet/PBD, GTRIANGLE, depth buffer, AUDIO, WAV, CSV |
| <a id="sample-g-dungeon"></a><a id="sample-game-dungeon"></a>[`game-dungeon.bas`](game-dungeon.bas) [★](#highlight-game-dungeon) | Find the gold key, unlock the gate and escape by torchlight. Up to four torches cast moving shadows in LIVE. Press L to compare lighting modes and Q to resize the shadow maps. Toggle bilinear filtering with 1 and mipmapping with 2. [Original with raycasting](historical/game-dungeon.bas) · [Screenshot](historical/game-dungeon.png). | TMESH SCENE, FMESH, RGBA, MESHLIGHT ADD, MESHSHADOW, MESHFOG, AUDIO, WAV |
| <a id="sample-g-dungeon-cpc"></a><a id="sample-game-dungeon-cpc"></a>[`game-dungeon-cpc.bas`](game-dungeon-cpc.bas) | Play the same 16:9 maze at 640x360, 960x540 or 1280x720 with the original melody and bass arranged for three CPC voices, percussion yielding to game effects and a three-part victory fanfare; no WAV files required. Shares the resolution, fullscreen and VSYNC controls with Dungeon. | DEF SUB, DEF FN, LOCAL, array references, block IF, MODE, SCREEN FULL, SCREEN SYNC, FRAME, SOUND, ENV, ENT, DATA, ON SQ, channel rendezvous, DDA raycasting, TQUAD, perspective correction, vertex lighting, light map, ALPHA |
| <a id="sample-g-dustline"></a><a id="sample-game-dustline"></a>[`game-dustline.bas`](game-dustline.bas) [★](#highlight-game-dustline) | Race a banked dirt circuit with controllable drifts, persistent pixel mud, ramp jumps, a session-best ghost and colored sector times. Press 1 for 960×540 or 2 for 1280×720. | DEF SUB, multiline DEF FN, LOCAL, array references, block IF, procedure error handling, BLOAD, TRECTANGLE, ALPHA, fixed-step physics, KEYDOWN, AUDIO, sequential files, spatial indexing, MODE, SCREEN FULL, SCREEN SYNC |
| <a id="sample-g-loan"></a>[`g-loan.bas`](g-loan.bas) | Graphical loan calculator with optional amortization table. | GINPUT, DEF FN, formatted output |
| <a id="sample-g-maze"></a>[`g-maze.bas`](g-maze.bas) [★](#highlight-g-maze) | A fresh maze appears with its solution stitched through it in a dashed path. | DFS/Prim, bit masks, path reconstruction |
| <a id="sample-g-random"></a>[`g-random.bas`](g-random.bas) | Random walk runs until it reaches the border. | RND, DRAW, boundary detection |

### 3D, lighting, and texture mapping (34)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-g-animation"></a><a id="sample-3d-animation"></a>[`3d-animation.bas`](3d-animation.bas) | A camera rotates around a mathematical surface with fixed lighting; SPACE pauses motion and C toggles the 60 FPS cap. | MAT, @, GTRIANGLE, procedural mesh, camera rotation, vertex lighting, FRAME |
| <a id="sample-g-animation2"></a><a id="sample-3d-animation2"></a>[`3d-animation2.bas`](3d-animation2.bas) [★](#highlight-3d-animation2) | A rotating light shades a mathematical surface while the camera stays fixed; SPACE pauses motion and C toggles the 60 FPS cap. | MAT, @, GTRIANGLE, procedural mesh, moving light, vertex lighting, FRAME |
| <a id="sample-g-cloth"></a><a id="sample-3d-cloth"></a>[`3d-cloth.bas`](3d-cloth.bas) [★](#highlight-3d-cloth) | Watch satin cloth fall and drape over a sphere in real time; SPACE pauses, R restarts the fall, and mouse dragging pulls the fabric while it runs. | DEF SUB, DEF FN, LOCAL, array references, block IF, MAT, XPBD, GTRIANGLE, fixed-step physics, state interpolation, MOUSE, FRAME |
| <a id="sample-g-cube-gouraud"></a><a id="sample-3d-cube-gouraud"></a>[`3d-cube-gouraud.bas`](3d-cube-gouraud.bas) | One rotating cube combines interpolated corner colors and hidden-face removal; Z toggles depth, SPACE pauses rotation, and C toggles the 60 FPS cap, with measured FPS in the HUD. | GTRIANGLE, RGB interpolation, array depth buffer |
| <a id="sample-g-cube-light"></a><a id="sample-3d-cube-light"></a>[`3d-cube-light.bas`](3d-cube-light.bas) | A mouse-controlled point light shades a rotating cube. SPACE pauses rotation while the light stays active, C toggles the 60 FPS cap and ESC exits. [Historical version with manual lighting and projection](historical/g-cube-light-original.bas). | GMESH, SCENE, DATA, point lighting, MOUSE, depth buffer |
| <a id="sample-g-cube-textured-light"></a><a id="sample-3d-cube-textured-light"></a>[`3d-cube-textured-light.bas`](3d-cube-textured-light.bas) | A paused copper-textured cube exposes four vertex brightness values under a nearby mouse-controlled point light; F compares broad lighting, V toggles markers, SPACE rotates, and a Gouraud fin shares the depth buffer. | TTRIANGLE, TQUAD, perspective correction, RGB modulation, vertex lighting, distance attenuation, GTRIANGLE, shared depth buffer, MOUSE |
| <a id="sample-g-knot-light"></a><a id="sample-3d-knot-light"></a>[`3d-knot-light.bas`](3d-knot-light.bas) [★](#highlight-3d-knot-light) | A nearby mouse-controlled point light shades a smooth tubular knot drawn with GMESH SCENE. SPACE pauses rotation while the light stays active, C toggles the 60 FPS cap and ESC exits. [Historical benchmark with T to switch between GTRIANGLE and GMESH](historical/g-knot-light-original.bas). | GMESH, SCENE, parametric mesh, smooth normals, point lighting, MOUSE, depth buffer |
| <a id="sample-g-shadow-adaptive"></a><a id="sample-g-shadow-mesh"></a><a id="sample-g-shadow"></a><a id="sample-3d-shadow"></a>[`3d-shadow.bas`](3d-shadow.bas) [★](#highlight-3d-shadow) | Move the light with the mouse to cast shadows on the arch and floor. Q cycles through four shadow map resolutions, S toggles shadows, C toggles the 60 FPS cap and ESC exits. Earlier versions calculate shadows in BASIC on a [uniform grid](historical/g-shadow.bas) or an [adaptive grid](historical/g-shadow-adaptive.bas). | GMESH, SCENE, MESHCAMERA, MESHLIGHT, MESHSHADOW SCALE, MESHSHADOW MAP, MESHSHADOW USE, MESHPROJECT |
| <a id="sample-g-cube2"></a><a id="sample-3d-cube2"></a>[`3d-cube2.bas`](3d-cube2.bas) | Two solid cubes orbit in opposite phases using one mesh from DATA and a shared depth buffer. FPS is reported in the console. ESC exits. [Historical version with manual projection](historical/g-cube2-original.bas). | FMESH, SCENE, DATA, shared depth buffer |
| <a id="sample-g-cube"></a><a id="sample-g-cube3"></a><a id="sample-3d-cube3"></a>[`3d-cube3.bas`](3d-cube3.bas) | A solid rotating cube uses one mesh from DATA and FMESH SCENE. [Original with DRAW and FILL](historical/g-cube3-original.bas) · [Later FTRIANGLE version](historical/g-cube.bas). | FMESH, SCENE, DATA, depth buffer |
| <a id="sample-g-cube-mesh"></a><a id="sample-3d-cube-mesh"></a>[`3d-cube-mesh.bas`](3d-cube-mesh.bas) | One cube from DATA shows flat color (1), Gouraud shading (2) and texture mapping (3). A line and a flat triangle pass through the cube using shared depth. L toggles the line and T toggles the triangle. Move the mouse to move the light, press SPACE to pause rotation or ESC to exit. | FMESH, GMESH, TMESH, SCENE, DATA, GLINE, MESHPROJECT, FTRIANGLE, shared depth buffer, MOUSE |
| <a id="sample-g-utah-teapot"></a><a id="sample-3d-utah-teapot"></a>[`3d-utah-teapot.bas`](3d-utah-teapot.bas) [★](#highlight-3d-utah-teapot) | Martin Newell's Utah Teapot in Frank Crow's 1987 version, loaded from DATA. Press 1 for flat shading, 2 for Gouraud, L for the line and T for the triangle. Move the mouse to move the light, press SPACE to pause rotation or ESC to exit. | FMESH, GMESH, SCENE, DATA, GLINE, FTRIANGLE, shared depth buffer, MOUSE |
| <a id="sample-g-kaykit-cabinet"></a><a id="sample-3d-kaykit-cabinet"></a>[`3d-kaykit-cabinet.bas`](3d-kaykit-cabinet.bas) [★](#highlight-3d-kaykit-cabinet) | Import the decorated cabinet used in Room with its mesh DATA and separate PNG texture. Edit the camera, light and model rotation, then run it again to see the effect. | IMPORT, DATA, TMESH, SCENE, MESHCAMERA, MESHLIGHT, MESHPOSE |
| <a id="sample-g-kaykit-cabinet2"></a><a id="sample-3d-kaykit-cabinet2"></a>[`3d-kaykit-cabinet2.bas`](3d-kaykit-cabinet2.bas) | The same cabinet rotates with measured FPS on screen. Move the mouse to move the light. T toggles the texture, SPACE pauses rotation, and ESC exits. [Screenshot](#highlight-3d-kaykit-cabinet2). | TMESH, GMESH, SCENE, MOUSE, FRAME |
| <a id="sample-g-mesh-measure"></a><a id="sample-3d-mesh-measure"></a>[`3d-mesh-measure.bas`](3d-mesh-measure.bas) | Change Size to .7. The ruler follows the cabinet and the label changes from 1.83 to 1.28 world units. [Screenshot](showcase/3d-mesh-measure.png). | MESHBOUNDS, GLINE ... SCENE, MESHPROJECT, TMESH, LABEL |
| <a id="sample-g-mesh-lights"></a><a id="sample-3d-mesh-lights"></a>[`3d-mesh-lights.bas`](3d-mesh-lights.bas) | A white sofa catches light from above and colored light from both sides. Set the sun's power to 0 or change the color of the left lamp. [Screenshot](showcase/3d-mesh-lights.png). | MESHLIGHT SUN, MESHLIGHT ADD, GMESH, RGB |
| <a id="sample-g-mesh-fog"></a><a id="sample-3d-mesh-fog"></a>[`3d-mesh-fog.bas`](3d-mesh-fog.bas) | Two rows of lamps fade into the distance. Try MESHFOG OFF, then set FarZ to 8 to clip all but the first two pairs. [Screenshot](showcase/3d-mesh-fog.png). | MESHFOG, MESHCAMERA, far clipping, TMESH |
| <a id="sample-g-mesh-visible"></a><a id="sample-3d-mesh-visible"></a>[`3d-mesh-visible.bas`](3d-mesh-visible.bas) | Only five of 41 pots need a TMESH call. Change Focal to 450 to bring two more into view, or use IF 1 THEN to see the same picture with all 41 calls. [Screenshot](showcase/3d-mesh-visible.png). | MESHBOUNDS, MESHVISIBLE, TMESH |
| <a id="sample-g-mesh-pick"></a><a id="sample-3d-mesh-pick"></a>[`3d-mesh-pick.bas`](3d-mesh-pick.bas) | Click either chair to turn it 45 degrees. Where the chairs overlap, the visible one turns. Esc exits. [Screenshot](showcase/3d-mesh-pick.png). | MESHID, MESHPICK, ON MOUSE LEFTDOWN, MESHPOSE |
| <a id="sample-g-mesh-cutout"></a><a id="sample-3d-mesh-cutout"></a>[`3d-mesh-cutout.bas`](3d-mesh-cutout.bas) | The cabinet is drawn after the panel and shows through the transparent center of its PNG. Remove AS RGBA to close the porthole. [Screenshot](showcase/3d-mesh-cutout.png). | BLOAD AS RGBA, TMESH, depth buffer |
| <a id="sample-g-mesh-shadow"></a><a id="sample-3d-mesh-shadow"></a>[`3d-mesh-shadow.bas`](3d-mesh-shadow.bas) | Save the view from the lamp and apply the shadow to the ground. Set LZ to -.5 to move the shadow toward you. [Screenshot](showcase/3d-mesh-shadow.png). | MESHSHADOW MAP, MESHSHADOW USE, MESHCAMERA, TMESH, FMESH |
| <a id="sample-g-furniture-room-lights"></a><a id="sample-3d-furniture-room-lights"></a>[`3d-furniture-room-lights.bas`](3d-furniture-room-lights.bas) [★](#highlight-3d-furniture-room-lights) | Walk with WASD and look around with the arrow keys. Click a lamp or press 1 or 2 to toggle it. H cycles through both shadow maps, no shadows and red only. Q changes the shadow map resolution, C switches camera views and T changes the tabletop. | TMESH, SCENE, MESHLIGHT ADD, MESHSHADOW MAP, MESHSHADOW USE, MESHSHADOW SCALE, MAT |
| <a id="sample-g-furniture-room"></a><a id="sample-3d-furniture-room"></a>[`3d-furniture-room.bas`](3d-furniture-room.bas) | Press M to compare two shadow techniques in daylight. PER LIGHT blocks only the lamp. GLOBAL darkens the final image in shadowed areas. Walk with WASD and look around with the arrow keys. Click the lamp or press L to switch it on and off. Click the door to open or close it. Hold the left mouse button on the armchair and use WASD to move it. H toggles shadows, Q changes the shadow map resolution, G toggles fog, V toggles vertical sync and F toggles the 60 FPS cap. R resets the camera and Esc exits. [Screenshot](showcase/3d-furniture-room.png). | IMPORT, FMESH, TMESH, SCENE, MESHPOSE, MESHCAMERA, MESHLIGHT SUN, MESHLIGHT ADD, MESHBOUNDS, MESHVISIBLE, MESHID, MESHPICK, MESHFOG, MESHSHADOW MAP, MESHSHADOW USE, MESHSHADOW, MESHSHADOW SCALE, RGBA |
| <a id="sample-g-cube-tquad"></a><a id="sample-3d-cube-tquad"></a>[`3d-cube-tquad.bas`](3d-cube-tquad.bas) | Press T to draw the same rotating cube with one TMESH call or six TQUAD calls. C toggles the 60 FPS cap. | 3D projection, DATA, depth buffer, TMESH, TQUAD |
| <a id="sample-g-cube-bilinear"></a><a id="sample-3d-cube-bilinear"></a>[`3d-cube-bilinear.bas`](3d-cube-bilinear.bas) | Compare bilinear filtering on two cubes. Press 0 for a front view and T to switch between 64 x 64 (default) and 32 x 32. R toggles a pre-enlarged copy, F swaps sides and Space pauses or resumes rotation. | SCREEN BILINEAR, SCREEN MIPMAP, BLOAD, TRECTANGLE, SPRITE$, TMESH, UV coordinates |
| <a id="sample-g-mipmap"></a><a id="sample-3d-mipmap"></a>[`3d-mipmap.bas`](3d-mipmap.bas) | Watch the distant tiles shimmer as the floor moves. Both sides use bilinear filtering, but only one uses mipmapping. Press Space to pause or resume and F to swap sides. | SCREEN MIPMAP, SCREEN BILINEAR, SPRITE$, TQUAD, perspective correction |
| <a id="sample-g-cube-transparent"></a><a id="sample-3d-cube-transparent"></a>[`3d-cube-transparent.bas`](3d-cube-transparent.bas) | Six perspective-correct grille faces rotate over a four-corner Gouraud background; transparent texels reveal farther faces and background colors through a shared depth buffer. | TQUAD, color-key transparency, SPRITE$, perspective correction, GTRIANGLE, RGB interpolation, shared depth buffer |
| <a id="sample-g-demo"></a><a id="sample-3d-demo"></a>[`3d-demo.bas`](3d-demo.bas) | Filled rotating cube behind a diagonal text scroll. | 3D projection, FTRIANGLE, LDIR |
| <a id="sample-g-gouraud"></a><a id="sample-3d-gouraud"></a>[`3d-gouraud.bas`](3d-gouraud.bas) | A mathematical surface rendered with a software Z-buffer and per-vertex lighting. | Z-buffer, barycentric rasterization, vertex lighting |
| <a id="sample-g-lambert"></a><a id="sample-3d-lambert"></a>[`3d-lambert.bas`](3d-lambert.bas) | Painter-sorted surface uses flat Lambert lighting. | painter's algorithm, Lambert shading, quicksort |
| <a id="sample-g-origin"></a><a id="sample-3d-origin"></a>[`3d-origin.bas`](3d-origin.bas) | Rotating cube moves inside a bouncing viewport. | ORIGIN, 3D projection, viewport animation |
| <a id="sample-g-raytracer"></a><a id="sample-3d-raytracer"></a>[`3d-raytracer.bas`](3d-raytracer.bas) [★](#highlight-3d-raytracer) | A 640×480 glass-and-mirrors scene ray-traced entirely in BASIC. | ray tracing, Fresnel, reflection and refraction |
| <a id="sample-g-sphere"></a><a id="sample-3d-sphere"></a>[`3d-sphere.bas`](3d-sphere.bas) | Parametric line sweep sketches a colored sphere. | parametric plotting, SCALE, DRAW |
| <a id="sample-g-voxel"></a><a id="sample-3d-voxel"></a>[`3d-voxel.bas`](3d-voxel.bas) [★](#highlight-3d-voxel) | Fly over a procedural landscape with filtered lighting, cached fog colors and adjustable viewing distance. | voxel terrain, procedural generation, lighting, fog, FRAME |

### Fractals, curves, and procedural geometry (16)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-g-cellular-automata"></a>[`g-cellular-automata.bas`](g-cellular-automata.bas) | Draws Rule 90 at startup. Press Space to switch between Rules 30 and 90 or Esc to quit. | IMPORT, array references, cellular automata, graphics |
| <a id="sample-g-chords"></a>[`g-chords.bas`](g-chords.bas) | Complete chord graph drawn around a circle. | polar coordinates, DRAW, FRAME |
| <a id="sample-g-fdragon"></a>[`g-fdragon.bas`](g-fdragon.bas) | Dragon curve drawn with simulated recursive calls. | simulated recursion, DRAWR, arrays |
| <a id="sample-g-fhilbert"></a>[`g-fhilbert.bas`](g-fhilbert.bas) | Start at order 0 and use the mouse wheel to explore the Hilbert curve up to order 7. Each redraw shows how long it took. Press Esc to exit. | string rewriting, MID$, DRAWR, ON MOUSE WHEEL, LABEL, TIME |
| <a id="sample-g-flevy"></a>[`g-flevy.bas`](g-flevy.bas) | Lévy curve uses an explicit recursion state machine. | recursion state machine, arrays, DRAW |
| <a id="sample-g-flevy2"></a>[`g-flevy2.bas`](g-flevy2.bas) | Iterative L-system draws a Lévy C curve. | L-system, string expansion, DRAWR |
| <a id="sample-g-fmandelbrot"></a>[`g-fmandelbrot.bas`](g-fmandelbrot.bas) [★](#highlight-g-fmandelbrot) | Scroll up or down to zoom around the pointer, or left-click to zoom in and recenter. | complex iteration, ON MOUSE WHEEL, MOUSEWHEEL, SCALE |
| <a id="sample-g-fsierpinski"></a>[`g-fsierpinski.bas`](g-fsierpinski.bas) | Recursive Sierpiński triangle drawn through shrinking steps. | recursion, trigonometry, DRAW |
| <a id="sample-g-fsnow"></a>[`g-fsnow.bas`](g-fsnow.bas) | Koch snowflake generated by iterative L-system expansion. | L-system, string expansion, DRAWR |
| <a id="sample-g-ftree"></a>[`g-ftree.bas`](g-ftree.bas) | Monochrome binary tree simulates recursion with arrays. | simulated recursion, arrays, FRAME |
| <a id="sample-g-ftree2"></a>[`g-ftree2.bas`](g-ftree2.bas) | Organic branching tree adds depth-based width and color. | simulated recursion, line width, color gradient |
| <a id="sample-g-ftree3"></a>[`g-ftree3.bas`](g-ftree3.bas) | Three-stage color gradient enriches the recursive tree. | simulated recursion, multi-stage color, line width |
| <a id="sample-g-ftree4"></a>[`g-ftree4.bas`](g-ftree4.bas) [★](#highlight-g-ftree4) | Animated swaying tree redraws recursive branches each frame. | simulated recursion, EVERY, offscreen rendering |
| <a id="sample-g-parametric"></a>[`g-parametric.bas`](g-parametric.bas) | Rainbow multi-frequency curve uses custom color functions. | DEF FN, parametric plotting, RGB |
| <a id="sample-g-parametric2"></a>[`g-parametric2.bas`](g-parametric2.bas) | Rainbow Lissajous curve traces a three-by-four ratio. | DEF FN, Lissajous curve, RGB |
| <a id="sample-g-parametric3"></a>[`g-parametric3.bas`](g-parametric3.bas) | Dense rainbow Lissajous curve uses adjacent frequencies. | DEF FN, Lissajous curve, RGB |

### Plotting, charts, and mathematical visualization (24)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-g-axis-labels"></a>[`g-axis-labels.bas`](g-axis-labels.bas) | Demonstrates automatic tick spacing, dense explicit steps, fractional crossings, and label orientation. | XAXIS and YAXIS, CROSSAT, adaptive labels |
| <a id="sample-g-axis"></a>[`g-axis.bas`](g-axis.bas) | Minimal shifted-axis example using SCALE and CROSSAT. | SCALE, CROSSAT, XAXIS and YAXIS |
| <a id="sample-g-bifurcation"></a>[`g-bifurcation.bas`](g-bifurcation.bas) [★](#highlight-g-bifurcation) | Explore chaos by clicking into a rainbow logistic-map bifurcation diagram. | logistic map, Lyapunov exponent, mouse zoom |
| <a id="sample-g-diffraction"></a>[`g-diffraction.bas`](g-diffraction.bas) | Compare double-slit fringes, circular-aperture rings, and a triangular aperture's six-pointed star on a 1024 × 1024 grid, with separate matrix and drawing times. | MAT PLOT, TRN, MAP, Hadamard product, Fourier optics |
| <a id="sample-g-function"></a>[`g-function.bas`](g-function.bas) | Plots sine from a string expression with axes. | GRAPH, string expression, axes |
| <a id="sample-g-function2"></a>[`g-function2.bas`](g-function2.bas) | Plots tangent directly across multiple discontinuities. | GRAPH, discontinuities, SCALE |
| <a id="sample-g-function2b"></a>[`g-function2b.bas`](g-function2b.bas) | Manually plots tangent while skipping discontinuity jumps. | DEF FN, error handling, discontinuity filtering |
| <a id="sample-g-function3"></a>[`g-function3.bas`](g-function3.bas) | Plots one reciprocal branch on a negative domain. | GRAPH, SCALE, axes |
| <a id="sample-g-function4"></a>[`g-function4.bas`](g-function4.bas) | Plots a complex nested expression with highlighted subrange. | GRAPH, GRAPHRANGE, MASK |
| <a id="sample-g-function5"></a>[`g-function5.bas`](g-function5.bas) | Plots sinc with sampled stems and labeled axes. | DEF FN, GRAPH, sample stems |
| <a id="sample-g-function6"></a>[`g-function6.bas`](g-function6.bas) | Plots a composite trigonometric-exponential string expression. | GRAPH, string expression, SCALE |
| <a id="sample-g-function7"></a>[`g-function7.bas`](g-function7.bas) | Plots an enormous polynomial with exponential tick labels. | DEF FN, exponential labels, axes |
| <a id="sample-g-mat-plot"></a>[`g-mat-plot.bas`](g-mat-plot.bas) | Compare waves from one source or two sources in phase or in opposition. Press P to change the palette, C to change the contrast and Space to pause. | MAT PLOT, MAP, wave interference |
| <a id="sample-g-origin-scale"></a>[`g-origin-scale.bas`](g-origin-scale.bas) | Four independent mathematical canvases share one screen: plots, data, axes and fractals. | DEF SUB, ORIGIN and SCALE, GRAPHRANGE |
| <a id="sample-g-regression"></a>[`g-regression.bas`](g-regression.bas) | Fits and plots a linear regression from DATA. | least squares, DATA, GRAPH |
| <a id="sample-g-scale"></a>[`g-scale.bas`](g-scale.bas) | Demonstrates axis-label placement on a data scale. | SCALE, CROSSAT, axis labels |
| <a id="sample-g-scale2"></a>[`g-scale2.bas`](g-scale2.bas) | Draws a labeled cardioid in polar coordinates. | polar coordinates, SCALE, DRAW |
| <a id="sample-g-scale3"></a>[`g-scale3.bas`](g-scale3.bas) | Charts historical Olympic freestyle times by sex. | DATA, SCALE, custom markers |
| <a id="sample-g-scale4"></a>[`g-scale4.bas`](g-scale4.bas) | Repeats zero-tick axes along a diagonal grid. | CROSSAT, XAXIS, YAXIS |
| <a id="sample-g-scale5"></a>[`g-scale5.bas`](g-scale5.bas) | Clips a reciprocal graph to one custom range. | GRAPHRANGE, GRAPH, SCALE |
| <a id="sample-g-scale6"></a>[`g-scale6.bas`](g-scale6.bas) | Overlays masked reciprocal plots across two ranges. | GRAPHRANGE, MASK, GRAPH |
| <a id="sample-g-scale7"></a>[`g-scale7.bas`](g-scale7.bas) | Shows aspect-ratio effects on two nominal circles. | SCALE, CIRCLE, aspect ratio |
| <a id="sample-g-scale8"></a>[`g-scale8.bas`](g-scale8.bas) | Builds a DATA-driven bar chart with scaled axes. | DATA, RECTANGLE, scaled axes |
| <a id="sample-g-tomography"></a>[`g-tomography.bas`](g-tomography.bas) | Scan a capsule from multiple angles and explore the reconstructed slices, volume and sinogram. | X-ray projections, filtered back projection, matrix products, volume rendering |

### Drawing, color, and coordinate primitives (13)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-g-antialias"></a>[`g-antialias.bas`](g-antialias.bas) | Compare circles and arcs with and without smoothing. Enlarged edges reveal individual pixels. Space swaps the two sides. | SCREEN ANTIALIAS, CIRCLE, CIRCLER, TEST |
| <a id="sample-clover"></a><a id="sample-g-clover"></a>[`g-clover.bas`](g-clover.bas) | Draws 5,000 four-leaf clovers at random positions and presents a frame after each one. | DEF SUB, FCIRCLE, CIRCLE, FRECTANGLE, SWAP, FRAME |
| <a id="sample-g-colors"></a>[`g-colors.bas`](g-colors.bas) | Documents supported color syntaxes with labeled swatches. | INK and PAPER, RGB, named colors |
| <a id="sample-g-demo2"></a>[`g-demo2.bas`](g-demo2.bas) | Tiny random circle-and-fill drawing test. | CIRCLE, FILL, RND |
| <a id="sample-g-demo3"></a>[`g-demo3.bas`](g-demo3.bas) | Random filled circles and rectangles benchmark primitives. | FCIRCLE, FRECTANGLE, FRAME |
| <a id="sample-g-demo4"></a>[`g-demo4.bas`](g-demo4.bas) | Random filled triangles benchmark rasterization. | FTRIANGLE, RND, FRAME |
| <a id="sample-g-line"></a>[`g-line.bas`](g-line.bas) | Bouncing rotating line exercises relative origin changes. | ORIGIN, DRAW, animation |
| <a id="sample-g-mask"></a>[`g-mask.bas`](g-mask.bas) | Four line patterns demonstrate binary drawing masks. | MASK, DRAW, binary patterns |
| <a id="sample-g-origin2"></a>[`g-origin2.bas`](g-origin2.bas) | Random shapes are clipped to a custom viewport. | ORIGIN, clipping, filled primitives |
| <a id="sample-g-palette"></a>[`g-palette.bas`](g-palette.bas) | Displays all 32 indexed colors in a grid. | FILL, LOCATE, indexed colors |
| <a id="sample-g-relative"></a>[`g-relative.bas`](g-relative.bas) | Short path demonstrates relative moves and draws. | DRAWR, MOVER, named colors |
| <a id="sample-g-texture-transparent"></a>[`g-texture-transparent.bas`](g-texture-transparent.bas) | Compare opaque and transparent rows of 2D rectangles, triangles, and quads over a checkerboard, including automatic and repeating UVs; ESC exits. | TRECTANGLE, TTRIANGLE, TQUAD, color-key transparency, SPRITE$, wrapped UVs |
| <a id="sample-g-width"></a>[`g-width.bas`](g-width.bas) | Compares pen widths on lines and overlapping points. | PENWIDTH, DRAW, PLOT |

### Text and typography (16)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-g-banner"></a>[`g-banner.bas`](g-banner.bas) | Rebuilds AVL BASIC as a large character banner. | LABEL, TEST, GPRINT |
| <a id="sample-g-chartest"></a>[`g-chartest.bas`](g-chartest.bas) | Exercises accented glyphs, symbols, fonts, and transparency. | Unicode text, font modes, transparency |
| <a id="sample-g-chartest2"></a>[`g-chartest2.bas`](g-chartest2.bas) | Draws 5,000 transparent labels at random positions, presenting one frame per label. | LABEL, RND, FRAME |
| <a id="sample-g-chartest3"></a>[`g-chartest3.bas`](g-chartest3.bas) | Reference benchmark for horizontal text in both fonts and background modes. Times random labels with and without clipping and a fixed text cell. | LABEL, GPRINT, RANDOMIZE, TIME |
| <a id="sample-g-font-atlas"></a>[`g-font-atlas.bas`](g-font-atlas.bas) | Browse both bitmap fonts and compare European language samples, Greek letters, arrows and mathematical symbols in a two-page English atlas. | SMALLFONT, BIGFONT, CHR$ |
| <a id="sample-g-ldir"></a>[`g-ldir.bas`](g-ldir.bas) | Places sample labels at many text directions. | LDIR, LABEL, GPRINT |
| <a id="sample-g-ldir2"></a>[`g-ldir2.bas`](g-ldir2.bas) | Arranges a copyright string around a circle. | LDIR, trigonometry, LABEL |
| <a id="sample-g-ldir3"></a>[`g-ldir3.bas`](g-ldir3.bas) | Animates one rotating ring of directional text. | LDIR, offscreen rendering, FRAME |
| <a id="sample-g-ldir4"></a>[`g-ldir4.bas`](g-ldir4.bas) | Animates two concentric rings of directional text. | LDIR, offscreen rendering, FRAME |
| <a id="sample-g-ldirt"></a>[`g-ldirt.bas`](g-ldirt.bas) | Times repeated rendering of one rotating text ring. | LDIR, timing, FRAME |
| <a id="sample-g-ldirt2"></a>[`g-ldirt2.bas`](g-ldirt2.bas) | Times repeated rendering of two rotating text rings. | LDIR, timing, FRAME |
| <a id="sample-g-locate"></a>[`g-locate.bas`](g-locate.bas) | Mixes font sizes, cursor positions, and labels. | LOCATE, font modes, LABEL |
| <a id="sample-g-strings"></a>[`g-strings.bas`](g-strings.bas) | Compares colored opaque and transparent text output. | INK and PAPER, font modes, LABEL |
| <a id="sample-g-text"></a>[`g-text.bas`](g-text.bas) | Scrolls numeric text by changing its substring offset. | GPRINT, MID$, font modes |
| <a id="sample-g-usflag"></a>[`g-usflag.bas`](g-usflag.bas) | Draws a text-cell United States flag. | LOCATE, GPRINT, PAPER |
| <a id="sample-usflag"></a>[`usflag.bas`](usflag.bas) | Draws the United States flag in the terminal with foreground and background colors. | PRINT, COLOR, TAB, USING |

### Sprites, images, and frame animation (12)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-g-balls"></a>[`g-balls.bas`](g-balls.bas) [★](#highlight-g-balls) | Fifty numbered sprites bounce and collide without full clears. | sprite collisions, dirty redraw, COLMODE |
| <a id="sample-g-png-animation"></a>[`g-png-animation.bas`](g-png-animation.bas) | A short anime dance loops from preloaded PNG frames. | BLOAD, string arrays, SCREEN, FRAME |
| <a id="sample-g-sprite"></a>[`g-sprite.bas`](g-sprite.bas) | Captures and redraws one sprite with transparency variants. | SPRITE$, SPRITE, transparency |
| <a id="sample-g-sprite-alpha"></a>[`g-sprite-alpha.bas`](g-sprite-alpha.bas) | A large, multicolored anime fairy moves and fades from 0% to 100% opacity over an anime image; translucent panels use the same ALPHA clause. | SPRITE MOVE, ALPHA, color-key transparency, BLOAD, frame restoration |
| <a id="sample-g-sprite-layers"></a>[`g-sprite-layers.bas`](g-sprite-layers.bas) | One cropped RGBA fairy sprite has an opaque body and wings at about 70% opacity. | BLOAD AS RGBA, CROP$, SPRITE MOVE, per-pixel alpha |
| <a id="sample-g-sprite2"></a>[`g-sprite2.bas`](g-sprite2.bas) | Repeats sprite transparency inside a scaled viewport. | SPRITE$, ORIGIN, transparency |
| <a id="sample-g-sprite3"></a>[`g-sprite3.bas`](g-sprite3.bas) | Benchmarks many randomly placed transparent sprites. | SPRITE$, RND, FRAME |
| <a id="sample-g-sprite4"></a>[`g-sprite4.bas`](g-sprite4.bas) | Drags a sprite while restoring its captured background. | mouse events, background capture, SPRITE |
| <a id="sample-g-sprite5"></a>[`g-sprite5.bas`](g-sprite5.bas) | Demonstrates both color and sprite collision modes. | COLMODE, HITTEST, HITID |
| <a id="sample-g-swap"></a>[`g-swap.bas`](g-swap.bas) | Benchmarks swapping two full-screen graphics buffers. | BLOAD, SCREEN, SWAP |
| <a id="sample-g-texture-rgba"></a>[`g-texture-rgba.bas`](g-texture-rgba.bas) | One textured quad rotates and scales a fairy against a starry sky. SPACE pauses, A compares RGB and RGBA, B toggles bilinear filtering and M toggles mipmapping. | TQUAD, BLOAD AS RGBA, IMGWIDTH, IMGHEIGHT, rotation, zoom, SCREEN BILINEAR, SCREEN MIPMAP |
| <a id="sample-g-texture-rotation"></a>[`g-texture-rotation.bas`](g-texture-rotation.bas) | Two textured triangles turn a translucent picture over a background. | TTRIANGLE, ALPHA, BLOAD, FRAME |

### Input, events, and timing (8)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-g-inkey"></a>[`g-inkey.bas`](g-inkey.bas) | Displays graphical key input and numeric codes. | INKEY$, ASC, graphics console |
| <a id="sample-g-input"></a>[`g-input.bas`](g-input.bas) | Collects name and age through graphical input fields. | GINPUT, GPRINT, PAUSE |
| <a id="sample-g-mouse"></a>[`g-mouse.bas`](g-mouse.bas) | Draws rectangles from mouse press-and-release events. | ON MOUSE, event callbacks, FRECTANGLE |
| <a id="sample-g-mouse2"></a>[`g-mouse2.bas`](g-mouse2.bas) | Freehand drawing follows mouse drag events. | LEFTDRAG, MASK, DRAW |
| <a id="sample-g-vsync"></a>[`g-vsync.bas`](g-vsync.bas) | Compare fast vertical bars with VSync off and on. Press V to toggle it or Esc to exit. | SCREEN SYNC, FRAME, TIME, FRECTANGLE, KEYDOWN |
| <a id="sample-g-widescreen"></a>[`g-widescreen.bas`](g-widescreen.bas) | Compare 16:9 modes, fullscreen presentation, Alt+Enter, scaled mouse coordinates and synchronization on moving bars. | MODE, SCREEN FULL, SCREEN SYNC, FRAME, TIME, WIDTH, HEIGHT, MOUSEX, MOUSEY |
| <a id="sample-inkey"></a>[`inkey.bas`](inkey.bas) | Displays console key input and numeric codes. | INKEY$, ASC, console input |
| <a id="sample-interrupts"></a>[`interrupts.bas`](interrupts.bas) | Scheduled callbacks race to guess a random letter. | EVERY, AFTER, callbacks |

### Sound and music (4)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-s-melody"></a>[`s-melody.bas`](s-melody.bas) | Releases a held three-voice chord, then plays a melody with volume and tone envelopes. | SOUND, ENV, ENT, RELEASE, SQ |
| <a id="sample-s-queue"></a>[`s-queue.bas`](s-queue.bas) | Rearms a one-shot queue event to supply notes while the main loop keeps running. | ON SQ, SOUND, asynchronous playback |
| <a id="sample-s-cpc-duet"></a>[`s-cpc-duet.bas`](s-cpc-duet.bas) | Plays a two-part score with queue callbacks, channel rendezvous, and fractional tone periods. | ON SQ, SOUND, ENV, ENT, rendezvous |
| <a id="sample-s-audio"></a>[`s-audio.bas`](s-audio.bas) | Loops an included WAV with pan and rate transitions, pause, resume, and a volume fade. | AUDIO, AUDIOSTATE, AUDIOPOS, WAV |

### Sequential data files (3)

Each example creates or replaces its own named demonstration file beside the
program, then reads it back.

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-f-scores"></a>[`f-scores.bas`](f-scores.bas) | Saves scores, appends one player, and reads every record. | OPEN, WRITE #, INPUT #, EOF, CLOSE |
| <a id="sample-f-text"></a>[`f-text.bas`](f-text.bas) | Writes a formatted report and appends to an unfinished line. | PRINT #, USING, APPEND, LINE INPUT # |
| <a id="sample-f-records"></a>[`f-records.bas`](f-records.bas) | Recovers quotes, commas, line breaks, empty strings, and numeric precision. | CSV quoting, CHR$, WRITE #, INPUT # |

### Console algorithms and language features (15)

| Sample | What it demonstrates | Techniques |
|---|---|---|
| <a id="sample-g-subsample"></a>[`g-subsample.bas`](g-subsample.bas) | Demonstrates DEF SUB locals, shared names, and scope failure. | DEF SUB, LOCAL, scope |
| <a id="sample-iif"></a>[`iif.bas`](iif.bas) | Select numeric or string results with nested IIF expressions while safely skipping unused divisions by zero. | IIF, conditional evaluation, strings, nested expressions |
| <a id="sample-loan"></a>[`loan.bas`](loan.bas) | Console loan calculator with first-year amortization table. | INPUT, DEF FN, formatted output |
| <a id="sample-matrix"></a>[`matrix.bas`](matrix.bas) | Inverts, transposes, multiplies, and prints a matrix. | MAT INV, MAT TRN, DET |
| <a id="sample-matrix-expressions"></a>[`matrix-expressions.bas`](matrix-expressions.bas) | Compare matrix and elementwise products, combine scalar operations, transposes, inverses, and statistics using BASIC expression precedence, then change colors and formats between arrays in one MAT PRINT. | MAT, @, compound expressions, TRN, INV, SUM, MAT PRINT, COLOR, USING |
| <a id="sample-matrix-slices"></a>[`matrix-slices.bas`](matrix-slices.bas) | Prints slices side by side, highlights a diagonal, and compares a slice with its transpose. | MAT PRINT, slices, COLOR, COL, custom separators |
| <a id="sample-matrix-subarrays"></a>[`matrix-subarrays.bas`](matrix-subarrays.bas) | Copy matrix blocks, rows, and columns, then demonstrate overlapping and reversed vector ranges. | MAT, subarrays, MAT BASE, overlapping copies |
| <a id="sample-nqueens"></a>[`nqueens.bas`](nqueens.bas) | Backtracking solves and prints a sixteen-queen board. | backtracking, arrays, formatted output |
| <a id="sample-nr-factorial"></a>[`nr-factorial.bas`](nr-factorial.bas) | Computes 100 factorial using nine-digit integer blocks. | arbitrary precision, arrays, PRINT USING |
| <a id="sample-palette"></a>[`palette.bas`](palette.bas) | Lists named colors and their packed RGB values. | RGB, HEX$, DATA |
| <a id="sample-pimachin"></a>[`pimachin.bas`](pimachin.bas) | GOSUB-based Machin algorithm computes 1,000 pi digits. | arbitrary precision, GOSUB, Machin formula |
| <a id="sample-pimachin-mat"></a>[`pimachin-mat.bas`](pimachin-mat.bas) | Compute 1,000 pi digits with vector addition and subtraction, retaining BASIC loops for carries and borrows. | MAT, vector arithmetic, arbitrary precision, Machin formula |
| <a id="sample-pimachin-modern"></a>[`pimachin-modern.bas`](pimachin-modern.bas) | Compute 1,000 digits of π with block arithmetic and structured, modern BASIC. | DEF SUB, LOCAL, arbitrary precision |
| <a id="sample-powermul"></a>[`powermul.bas`](powermul.bas) | Computes arbitrary-precision integer powers by block multiplication. | DEF SUB, block multiplication, PRINT USING |
| <a id="sample-rule30"></a>[`rule30.bas`](rule30.bas) | Prints 31 generations of Rule 30 with `#` and uses the imported function to evaluate the neighborhood `100`. | IMPORT, qualified functions, array references, cellular automata |

★ Featured in the 23-example gallery.

## Run from a shell

From the repository or package root:

```console
avl-basic samples/g-old-school.bas
```

On Windows, use `avl-basic.exe` and backslashes if preferred.
