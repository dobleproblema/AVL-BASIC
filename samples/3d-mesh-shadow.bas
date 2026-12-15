10 REM KayKit Furniture Bits Free 1.1 by Kay Lousberg. https://kaylousberg.itch.io
15 IMPORT "lib/furniture-bits/cactus_small_A/cactus_small_A.bas" AS Cactus
20 MODE 640 : SCREEN : MAT BASE 0
25 DIM D(WIDTH-1,HEIGHT-1),V(0,0),F(0,0),UV(0,0,0)
30 CALL Cactus.LoadMesh(1,V,F,UV)
35 TEX$=Cactus.FNTexture$(1)
40 DIM GroundV(3,2),GroundF(0,3),GroundRGB(0,2)
45 MAT READ GroundV,GroundF,GroundRGB
50 LX=-2 : LY=2 : LZ=.85 ' Try LZ=-.5 to cast the shadow toward you.
55 MESHLIGHT LX,LY,LZ,.4,1.75,.06,.9
60 MESHPOSE 0,0,0,0,0,0
65 REM Save the depth map seen from the light.
70 MESHCAMERA LX,LY,LZ,0,.25,0,2100
75 CLG OFFSCREEN : TMESH TEX$,D,V,F,UV SCENE
80 MESHSHADOW MAP D,1
85 REM Switch to the viewer. Only the ground receives the shadow.
90 MESHCAMERA .25,1.35,1.65,.25,.24,0,960
95 CLG OFFSCREEN : MAT D=0
100 TMESH TEX$,D,V,F,UV SCENE
105 MESHSHADOW USE 1
110 FMESH D,GroundV,GroundF,GroundRGB SCENE
115 FRAME
120 DATA -4,0,-4,-4,0,4,4,0,4,4,0,-4, 0,1,2,3, 249,227,191
