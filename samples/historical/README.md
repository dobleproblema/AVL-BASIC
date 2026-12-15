# Historical AVL BASIC examples

These listings show how the current samples were built before the newer graphics commands were available.

| Historical listing | Earlier technique | Current sample |
|---|---|---|
| [`g-cube3-original.bas`](g-cube3-original.bas) | Outlines with `DRAW` and face filling with `FILL`. | [`3d-cube3.bas`](../3d-cube3.bas) |
| [`g-cube.bas`](g-cube.bas) | Manual projection and face culling, followed by two `FTRIANGLE` calls per face. | [`3d-cube3.bas`](../3d-cube3.bas) |
| [`g-cube2-original.bas`](g-cube2-original.bas) | Manual projection and drawing the farther orbiting cube first. | [`3d-cube2.bas`](../3d-cube2.bas) |
| [`g-cube-light-original.bas`](g-cube-light-original.bas) | Mouse-controlled lighting and projection calculated in BASIC. | [`3d-cube-light.bas`](../3d-cube-light.bas) |
| [`g-knot-light-original.bas`](g-knot-light-original.bas) | Projection and lighting calculated in BASIC. Press **T** to compare `GMESH` with the `GTRIANGLE` loop. | [`3d-knot-light.bas`](../3d-knot-light.bas) |
| [`g-shadow.bas`](g-shadow.bas) · [Screenshot](g-shadow.png) | Calculates shadows in BASIC on a uniform 96 × 96 floor grid and draws it with `GTRIANGLE`. | [`3d-shadow.bas`](../3d-shadow.bas) |
| [`g-shadow-adaptive.bas`](g-shadow-adaptive.bas) · [Screenshot](g-shadow-adaptive.png) | Shares calculations between rows and columns and draws larger triangles where the shadow cannot fall. | [`3d-shadow.bas`](../3d-shadow.bas) |
| [`game-dungeon.bas`](game-dungeon.bas) · [Screenshot](game-dungeon.png) | Draws walls by raycasting and handles projection and clipping of floor and ceiling tiles in BASIC. | [`game-dungeon.bas`](../game-dungeon.bas) |

Dungeon shares its [sound files](../assets/audio/dungeon/) with the current game. Start AVL BASIC in the package folder and enter `RUN "samples/historical/game-dungeon.bas"`.

[Back to the sample gallery](../README.md)
