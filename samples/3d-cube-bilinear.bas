10 REM Both cubes start at 64 x 64. Press T to switch between 64 x 64 and 32 x 32.
20 MODE 960 : SCREEN : RAD : PAPER RGB(12,21,34) : CLG OFFSCREEN
30 BLOAD "assets/macaw.png",Macaw64$
32 REM Average each 2 x 2 block once. Leave mipmapping off when drawing the cubes.
34 SCREEN MIPMAP ON : TRECTANGLE Macaw64$,0,0,32,32
35 REM TRECTANGLE fills columns 0..31 and rows 1..32.
36 Macaw32$=SPRITE$(0,1,31,32) : SCREEN MIPMAP OFF
40 MAT BASE 0 : DIM Model(7,2),Projected(7,2),Faces(5,3),UV(5,3,1),Depth(959,539)
50 MAT READ Model,Faces
60 WhiteInk=RGB(226,237,251) : GrayInk=RGB(166,191,218)
70 Amber=RGB(255,191,96) : Mint=RGB(111,245,207)
80 UseSmall=0 : PreEnlarge=0 : GOSUB 900
90 Yaw=.58 : Paused=0 : Swapped=0 : LastTime=TIME
100 Redraw:
110 Now=TIME : IF Paused=0 THEN Yaw=Yaw+.46*MIN(Now-LastTime,.1)
120 LastTime=Now : Pitch=-.46*SIN(2*Yaw)^2
130 CosYaw=COS(Yaw) : SinYaw=SIN(Yaw) : CosPitch=COS(Pitch) : SinPitch=SIN(Pitch)
140 CLG OFFSCREEN : MAT Depth=0
150 REM Viewed head-on, each side of the front face spans 2*768/(7-1) = 256 pixels.
160 CenterX=240+480*Swapped : ShiftX=480*(1-2*Swapped) : CenterY=270-48*SinPitch
170 FOR I=0 TO 7
180   X=Model(I,0)*CosYaw+Model(I,2)*SinYaw : Z=Model(I,2)*CosYaw-Model(I,0)*SinYaw
190   Y=Model(I,1)*CosPitch-Z*SinPitch : Q=1/(7+Model(I,1)*SinPitch+Z*CosPitch)
200   Projected(I,0)=CenterX+768*X*Q : Projected(I,1)=CenterY+768*Y*Q : Projected(I,2)=Q
210 NEXT I
215 REM Reuse the projected vertices for the second cube by shifting them along X.
220 SCREEN BILINEAR OFF
230 TMESH Tex$,Depth,Projected,Faces,UV
240 FOR I=0 TO 7 : Projected(I,0)=Projected(I,0)+ShiftX : NEXT I
250 SCREEN BILINEAR ON
260 TMESH Tex$,Depth,Projected,Faces,UV
270 SCREEN BILINEAR OFF
280 BIGFONT TRANSPARENT
290 MOVE CenterX-96,506 : LABEL "BILINEAR ",WhiteInk : LABEL "OFF",Amber
300 MOVE CenterX+ShiftX-88,506 : LABEL "BILINEAR ",WhiteInk : LABEL "ON",Mint
310 SMALLFONT TRANSPARENT
311 REM Show the selected texture at its native resolution between the cubes.
312 DRAW 480,80,480,193,RGB(49,70,94) : DRAW 480,347,480,460,RGB(49,70,94)
314 MOVE 456,329 : LABEL "SOURCE",GrayInk
316 TRECTANGLE Source$,PreviewX,PreviewY,PreviewX+SourceSize,PreviewY+SourceSize
318 MOVE 480-4*LEN(SizeLabel$),222 : LABEL SizeLabel$,WhiteInk
330 MOVE 480-4*LEN(Info$),55 : LABEL Info$,GrayInk
340 Controls$="SPACE  "+IIF(Paused,"Resume","Pause")+"     0  Front view     T  64/32     R  Pre-enlarge     F  Swap sides     ESC  Exit"
350 MOVE 480-4*LEN(Controls$),24 : LABEL Controls$,WhiteInk
360 WaitForKey:
370 FRAME 60 : KeyPressed$=UPPER$(INKEY$)
380 IF KeyPressed$=CHR$(27) THEN SCREEN CLOSE : END
390 IF KeyPressed$=" " THEN Paused=1-Paused : LastTime=TIME
400 IF KeyPressed$="0" THEN Yaw=0 : Paused=1
410 IF KeyPressed$="F" THEN Swapped=1-Swapped
415 IF KeyPressed$="T" THEN UseSmall=1-UseSmall : GOSUB 900
420 IF KeyPressed$="R" THEN PreEnlarge=1-PreEnlarge : GOSUB 1000
430 IF Paused AND KeyPressed$="" THEN GOTO WaitForKey
440 GOTO Redraw
900 REM T switches the source without changing the view or the R setting.
910 IF UseSmall THEN Source$=Macaw32$ ELSE Source$=Macaw64$
920 SourceSize=IMGWIDTH(Source$)
930 SizeLabel$=DEC$(SourceSize,"0")+" x "+DEC$(SourceSize,"0")
940 PreviewX=480-SourceSize/2 : PreviewY=270-SourceSize/2
1000 REM R toggles between the selected texture and a copy enlarged without filtering.
1002 TexSize=IIF(PreEnlarge,256,SourceSize)
1004 Block$=DEC$(256/SourceSize,"0")
1005 IF PreEnlarge=0 THEN Info$="Viewed head-on, the "+SizeLabel$+" texture fills a 256 x 256 square."
1006 IF PreEnlarge THEN Info$="In the 256 x 256 copy, each source pixel fills a "+Block$+" x "+Block$+" block."
1010 SCREEN BILINEAR OFF : TRECTANGLE Source$,1,0,TexSize+1,TexSize
1020 REM Repeat the edge pixels so bilinear filtering does not blend opposite edges.
1030 FOR J=1 TO TexSize
1040   PLOT 0,J,TEST(1,J) : PLOT TexSize+1,J,TEST(TexSize,J)
1050 NEXT J
1060 FOR I=0 TO TexSize+1
1070   PLOT I,0,TEST(I,1) : PLOT I,TexSize+1,TEST(I,TexSize)
1080 NEXT I
1090 Tex$=SPRITE$(0,0,TexSize+1,TexSize+1)
1100 FOR Face=0 TO 5
1110   UV(Face,0,0)=1   : UV(Face,0,1)=1
1120   UV(Face,1,0)=TexSize+1 : UV(Face,1,1)=1
1130   UV(Face,2,0)=TexSize+1 : UV(Face,2,1)=TexSize+1
1140   UV(Face,3,0)=1   : UV(Face,3,1)=TexSize+1
1150 NEXT Face : RETURN
2000 REM Eight cube vertices followed by four vertex indices per face.
2010 DATA -1,-1,-1, 1,-1,-1, 1,1,-1, -1,1,-1
2020 DATA -1,-1,1, 1,-1,1, 1,1,1, -1,1,1
2030 DATA 0,1,2,3, 1,5,6,2, 5,4,7,6, 4,0,3,7
2040 DATA 3,2,6,7, 4,5,1,0
