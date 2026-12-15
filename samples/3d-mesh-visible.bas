10 REM KayKit Furniture Bits Free 1.1 by Kay Lousberg. https://kaylousberg.itch.io
15 IMPORT "lib/furniture-bits/cactus_small_A/cactus_small_A.bas" AS Cactus
20 MODE 640 : SCREEN : MAT BASE 0 : PAPER RGB(247,228,190) : CLG
25 DIM D(WIDTH-1,HEIGHT-1),V(0,0),F(0,0),UV(0,0,0),B(1,2)
30 CALL Cactus.LoadMesh(1,V,F,UV)
35 TEX$=Cactus.FNTexture$(1)
40 Focal=800 ' Try Focal=450 to see more pots.
45 MESHCAMERA 0,.95,3,0,.27,0,Focal
50 MESHLIGHT -2,2,2,.4,1.7,.1
55 Drawn=0
60 FOR I=-20 TO 20
65   MESHPOSE I*.68,0,0,0,0,0
70   MESHBOUNDS V,B SCENE
75   IF MESHVISIBLE(B) THEN ' Try IF 1 THEN to make 41 TMESH calls.
80     TMESH TEX$,D,V,F,UV SCENE
85     Drawn=Drawn+1
90   ENDIF
95 NEXT I
100 INK RGB(85,55,33) : LOCATE 2,2 : GPRINT "TMESH calls";Drawn;"out of 41"
