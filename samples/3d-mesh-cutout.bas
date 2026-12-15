10 REM KayKit Furniture Bits Free 1.1 by Kay Lousberg. https://kaylousberg.itch.io
15 IMPORT "lib/furniture-bits/cabinet_medium_decorated/cabinet_medium_decorated.bas" AS Cabinet
20 MODE 640 : SCREEN : DEG : MAT BASE 0 : PAPER RGB(28,48,65) : CLG
25 DIM D(WIDTH-1,HEIGHT-1),V(0,0),F(0,0),UV(0,0,0)
30 DIM Panel(3,2),Face(0,3),Corners(0,3,1)
32 MAT READ Panel,Face
35 FOR I=0 TO 3 : READ Corners(0,I,0),Corners(0,I,1) : NEXT I
40 BLOAD "assets/porthole.png",Window$ AS RGBA ' Remove AS RGBA to close the hole.
45 MESHCAMERA 0,0,2,0,0,0,WIDTH/2
50 MESHLIGHT 0,0,0,1,0,0 : MESHPOSE 0,0,0,0,0,0
55 TMESH Window$,D,Panel,Face,Corners SCENE
60 REM Transparent pixels leave D clear for the cabinet behind the panel.
65 CALL Cabinet.LoadMesh(1,V,F,UV)
70 MESHLIGHT 1,1,1,.49,1.18,.38,.9
75 MESHPOSE 0,-.8,-.35,12,-20,0
80 TMESH Cabinet.FNTexture$(1),D,V,F,UV SCENE
85 DATA -1,-1,1, 1,-1,1, 1,1,1, -1,1,1
90 DATA 0,1,2,3, 0,0, 321,0, 321,321, 0,321
