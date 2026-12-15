10 REM KayKit Furniture Bits Free 1.1 by Kay Lousberg. https://kaylousberg.itch.io
15 IMPORT "lib/furniture-bits/cabinet_medium_decorated/cabinet_medium_decorated.bas" AS Cabinet
20 MODE 640 : SCREEN : DEG : MAT BASE 0 : PAPER RGB(25,34,48) : CLG
25 DIM D(WIDTH-1,HEIGHT-1),V(0,0),F(0,0),UV(0,0,0),B(1,2)
30 CALL Cabinet.LoadMesh(1,V,F,UV)
35 MESHCAMERA .27,.92,4,.27,.92,0,730
40 MESHLIGHT -2,3,3,.43,1.2,.045
45 Size=1 ' Try Size=.7 to see the height change.
50 MESHPOSE 0,0,0,0,-18,0,Size
55 TMESH Cabinet.FNTexture$(1),D,V,F,UV SCENE
60 MESHBOUNDS V,B SCENE
65 X=B(1,0)+.16 : Low=B(0,1) : High=B(1,1)
70 MESHPOSE 0,0,0,0,0,0 ' Draw the ruler in world coordinates.
75 GLINE D,X,Low,0,64,205,255,X,High,0,255,214,105 SCENE
80 GLINE D,X-.05,Low,0,64,205,255,X+.05,Low,0,64,205,255 SCENE
85 GLINE D,X-.05,High,0,255,214,105,X+.05,High,0,255,214,105 SCENE
90 MESHPROJECT X,(Low+High)/2,0,SX,SY,Q
95 MOVE SX+12,SY+8 : LABEL DEC$(High-Low,"#.##")+" units",RGB(255,225,171),-1
