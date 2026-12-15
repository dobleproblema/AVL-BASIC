10 REM KayKit Furniture Bits Free 1.1 by Kay Lousberg. https://kaylousberg.itch.io
15 IMPORT "lib/furniture-bits/couch_pillows/couch_pillows.bas" AS Couch
20 MODE 640 : SCREEN : MAT BASE 0 : PAPER RGB(22,25,40) : CLG
25 DIM D(WIDTH-1,HEIGHT-1),V(0,0),F(0,0),UV(0,0,0)
30 CALL Couch.LoadMesh(1,V,F,UV)
35 MESHCAMERA 0,1.9,4,0,.6,0,640
40 MESHPOSE 0,0,0,0,0,0
45 MESHLIGHT 0,0,0,.12,0,0 ' Start with ambient light only.
50 MESHLIGHT SUN 0,1,0,.35 ' Try a power of 0 to turn off the daylight.
55 MESHLIGHT ADD -1.6,1.1,1.4,1.5,.65,RGB(255,77,32) ' Try RGB(0,255,90).
60 MESHLIGHT ADD 1.6,1.1,1.4,1.5,.65,RGB(38,135,255)
65 GMESH D,V,F SCENE ' Use a white model to see the light colors.
