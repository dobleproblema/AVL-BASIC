# Historical AVL BASIC examples

These listings show how the current samples were built before the newer graphics commands were available.

| Historical listing | Earlier technique | Current sample |
|---|---|---|
| [`g-cube3-original.bas`](g-cube3-original.bas) | Outlines with `DRAW` and face filling with `FILL`. | [`g-cube3.bas`](../g-cube3.bas) |
| [`g-cube.bas`](g-cube.bas) | Manual projection and face culling, followed by two `FTRIANGLE` calls per face. | [`g-cube3.bas`](../g-cube3.bas) |
| [`g-cube2-original.bas`](g-cube2-original.bas) | Manual projection and drawing the farther orbiting cube first. | [`g-cube2.bas`](../g-cube2.bas) |
| [`g-cube-light-original.bas`](g-cube-light-original.bas) | Mouse-controlled lighting and projection calculated in BASIC. | [`g-cube-light.bas`](../g-cube-light.bas) |
| [`g-knot-light-original.bas`](g-knot-light-original.bas) | Projection and lighting calculated in BASIC. Press **T** to compare `GMESH` with the `GTRIANGLE` loop. | [`g-knot-light.bas`](../g-knot-light.bas) |
| [`g-shadow.bas`](g-shadow.bas) · [Screenshot](g-shadow.png) | Calculates shadows in BASIC on a uniform 96 × 96 floor grid and draws it with `GTRIANGLE`. | [`g-shadow.bas`](../g-shadow.bas) |
| [`g-shadow-adaptive.bas`](g-shadow-adaptive.bas) · [Screenshot](g-shadow-adaptive.png) | Shares calculations between rows and columns and draws larger triangles where the shadow cannot fall. | [`g-shadow.bas`](../g-shadow.bas) |

[Back to the sample gallery](../README.md)
