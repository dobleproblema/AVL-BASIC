10 REM KayKit Furniture Bits Free 1.1 by Kay Lousberg. https://kaylousberg.itch.io
15 IMPORT "lib/furniture-bits/cabinet_medium_decorated/cabinet_medium_decorated.bas" AS Cabinet
20 MODE 640 : SCREEN : DEG : MAT BASE 0
25 DIM D(WIDTH-1,HEIGHT-1),V(0,0),F(0,0),UV(0,0,0)
30 CALL Cabinet.LoadMesh(1,V,F,UV)
35 TEX$=Cabinet.FNTexture$(1)
40 FOC=WIDTH/2 ' Try FOC=WIDTH*.645 to zoom in.
42 CAMZ=2 ' Try CAMZ=1.5 to move the camera closer.
45 LIGHTX=1 : LIGHTY=1 : LIGHTZ=1 ' Try LIGHTX=-1 to light the model from the other side.
50 MESHLIGHT LIGHTX,LIGHTY,LIGHTZ,0.49,1.18,0.38,0.9
55 MESHCAMERA 0,0,CAMZ,0,0,0,FOC
60 RY=0 ' Try RY=180 to rotate the model 180 degrees around the Y axis.
65 MESHPOSE 0,-0.61,-0.66,0,RY,0
70 TMESH TEX$,D,V,F,UV SCENE
