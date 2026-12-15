10 REM KayKit Furniture Bits Free 1.1 by Kay Lousberg. https://kaylousberg.itch.io
15 IMPORT "lib/furniture-bits/lamp_standing/lamp_standing.bas" AS Lamp
20 MODE 640 : SCREEN : MAT BASE 0
25 DIM D(WIDTH-1,HEIGHT-1),V(0,0),F(0,0),UV(0,0,0)
30 CALL Lamp.LoadMesh(1,V,F,UV)
35 TEX$=Lamp.FNTexture$(1)
40 Mist=RGB(195,215,230) : PAPER Mist : CLG
45 FarZ=24 ' Try FarZ=8 to clip the distant lamps.
50 MESHCAMERA 0,1.25,3,0,1.25,0,390,.1,FarZ
55 MESHLIGHT 0,0,0,.3,0,0
60 MESHLIGHT SUN -1,1,1,.95
65 MESHFOG Mist,3,22 ' Try MESHFOG OFF to remove the mist.
70 FOR Z=0 TO -18 STEP -3
75   FOR X=-1.5 TO 1.5 STEP 3
80     MESHPOSE X,0,Z,0,0,0
85     TMESH TEX$,D,V,F,UV SCENE
90   NEXT X
95 NEXT Z
