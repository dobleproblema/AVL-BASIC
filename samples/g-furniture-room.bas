10 REM Furniture Bits by Kay Lousberg, CC0.
15 REM https://kaylousberg.itch.io/furniture-bits
20 IMPORT "lib/furniture-bits/couch_pillows/couch_pillows.bas" AS Couch
25 IMPORT "lib/furniture-room/armchair-teal.bas" AS Armchair
30 IMPORT "lib/furniture-bits/table_low/table_low.bas" AS LowTable
35 IMPORT "lib/furniture-room/rug-woven.bas" AS Rug
40 IMPORT "lib/furniture-bits/lamp_standing/lamp_standing.bas" AS Lamp
45 IMPORT "lib/furniture-bits/cabinet_medium_decorated/cabinet_medium_decorated.bas" AS Cabinet
50 IMPORT "lib/furniture-bits/pictureframe_large_A/pictureframe_large_A.bas" AS Picture
55 IMPORT "lib/furniture-bits/cactus_small_A/cactus_small_A.bas" AS Cactus
60 MODE 960 : SCREEN : RAD : PAPER RGB(28,32,36) : CLG : SMALLFONT TRANSPARENT
62 SyncEnabled=0 : GOSUB 550
65 MAT BASE 0 : DIM D(WIDTH-1,HEIGHT-1),Layout(8,6),RoomV(311,2),RoomF(77,3),RoomRGB(77,2)
70 DIM CouchV(0,0),CouchF(0,0),CouchUV(0,0,0),ChairV(0,0),ChairF(0,0),ChairUV(0,0,0)
75 DIM TableV(0,0),TableF(0,0),TableUV(0,0,0),RugV(0,0),RugF(0,0),RugUV(0,0,0)
80 DIM LampV(0,0),LampF(0,0),LampUV(0,0,0),CabinetV(0,0),CabinetF(0,0),CabinetUV(0,0,0)
85 DIM PictureV(0,0),PictureF(0,0),PictureUV(0,0,0),PlantV(0,0),PlantF(0,0),PlantUV(0,0,0)
90 CALL Couch.LoadMesh(1,CouchV,CouchF,CouchUV) : CALL Armchair.LoadMesh(1,ChairV,ChairF,ChairUV)
95 CALL LowTable.LoadMesh(1,TableV,TableF,TableUV) : CALL Rug.LoadMesh(1,RugV,RugF,RugUV)
100 CALL Lamp.LoadMesh(1,LampV,LampF,LampUV) : CALL Cabinet.LoadMesh(1,CabinetV,CabinetF,CabinetUV)
105 CALL Picture.LoadMesh(1,PictureV,PictureF,PictureUV) : CALL Cactus.LoadMesh(1,PlantV,PlantF,PlantUV)
110 REM Share the Furniture Bits atlas. The edited chair and rug have their own PNGs.
115 Atlas$=Couch.FNTexture$(1) : ChairTex$=Armchair.FNTexture$(1) : RugTex$=Rug.FNTexture$(1)
120 RESTORE 3010 : MAT READ Layout
125 GOSUB 1000
130 MESHLIGHT -3.2,2.36,-2.5,0.61,1.5,0.22,0.85
135 GOSUB 600 : LAST=TIME : FpsStart=LAST
140 REM The focal length scales with the canvas width to keep the same field of view.
145 Focal=WIDTH/2 : Limited=1 : FpsText$="-- FPS"
190 REM Update the camera, draw every object with the same depth buffer, then present.
200 NOW=TIME : DT=MIN(NOW-LAST,0.08) : LAST=NOW
205 IF KEYDOWN(27) THEN SCREEN CLOSE:END
206 SyncKey=KEYDOWN(86) : CapKey=KEYDOWN(70)
207 SyncPressed=(SyncKey<>0 AND LastSyncKey=0)
208 CapPressed=(CapKey<>0 AND LastCapKey=0)
209 IF SyncPressed THEN GOSUB 550
210 IF CapPressed THEN Limited=1-Limited
211 IF SyncPressed OR CapPressed THEN FpsStart=TIME:FpsCount=0:FpsText$="-- FPS"
212 LastSyncKey=SyncKey : LastCapKey=CapKey
213 IF KEYDOWN(82) THEN GOSUB 600
215 Yaw=Yaw+(KEYDOWN(28)-KEYDOWN(29))*1.65*DT
220 Pitch=MAX(-0.7,MIN(0.7,Pitch+(KEYDOWN(31)-KEYDOWN(30))*1.25*DT))
225 Walk=KEYDOWN(83)-KEYDOWN(87) : Strafe=KEYDOWN(65)-KEYDOWN(68)
230 HeadingX=SIN(Yaw) : HeadingZ=-COS(Yaw)
235 IF Walk<>0 OR Strafe<>0 THEN GOSUB 650
240 LookScale=COS(Pitch)
245 MESHCAMERA CameraX,CameraY,CameraZ,CameraX+HeadingX*LookScale,CameraY+SIN(Pitch),CameraZ+HeadingZ*LookScale,Focal,0.08
250 CLG OFFSCREEN : MAT D=0
255 GOSUB 400
260 INK RGB(29,35,39) : FRECTANGLE 0,0,WIDTH-1,24
265 HUDColor=RGB(217,226,223)
270 MOVE 14,18 : LABEL "WASD MOVE  ARROWS LOOK  R RESET  ESC EXIT",HUDColor,-1
275 SyncText$="V VSYNC OFF" : IF SyncEnabled THEN SyncText$="V VSYNC ON"
277 CapText$="F CAP OFF" : IF Limited THEN CapText$="F CAP 60"
280 MOVE WIDTH-280,18 : LABEL SyncText$,HUDColor,-1
282 MOVE WIDTH-184,18 : LABEL CapText$,HUDColor,-1
285 MOVE WIDTH-14-8*LEN(FpsText$),18 : LABEL FpsText$,HUDColor,-1
330 IF Limited THEN FRAME 60 ELSE FRAME
332 PresentedAt=TIME : FpsCount=FpsCount+1
334 IF PresentedAt-FpsStart>=0.5 THEN
335   Fps=FpsCount/(PresentedAt-FpsStart)
336   FpsText$=TRIM$(DEC$(Fps,"####.#"))+" FPS"
337   FpsStart=PresentedAt : FpsCount=0
338 ENDIF
340 GOTO 200
400 REM Walls and floor use flat colors. The furnishings share the same depth buffer.
410 MESHPOSE 0,0,0,0,0,0 : FMESH D,RoomV,RoomF,RoomRGB SCENE
420 Prop=0 : GOSUB 520 : TMESH Atlas$,D,CouchV,CouchF,CouchUV SCENE
430 Prop=1 : GOSUB 520 : TMESH ChairTex$,D,ChairV,ChairF,ChairUV SCENE
440 Prop=2 : GOSUB 520 : TMESH Atlas$,D,TableV,TableF,TableUV SCENE
450 Prop=3 : GOSUB 520 : TMESH RugTex$,D,RugV,RugF,RugUV SCENE
460 Prop=4 : GOSUB 520 : TMESH Atlas$,D,LampV,LampF,LampUV SCENE
470 Prop=5 : GOSUB 520 : TMESH Atlas$,D,CabinetV,CabinetF,CabinetUV SCENE
480 Prop=6 : GOSUB 520 : TMESH Atlas$,D,PictureV,PictureF,PictureUV SCENE
490 Prop=7 : GOSUB 520 : TMESH Atlas$,D,PlantV,PlantF,PlantUV SCENE
495 Prop=8 : GOSUB 520 : TMESH Atlas$,D,PictureV,PictureF,PictureUV SCENE
500 RETURN
520 MESHPOSE Layout(Prop,0),Layout(Prop,1),Layout(Prop,2),0,Layout(Prop,3),0,Layout(Prop,4)
530 RETURN
550 REM Toggle display synchronization.
555 IF SyncEnabled THEN SCREEN SYNC OFF:SyncEnabled=0:RETURN
560 ON ERROR RESUME NEXT
565 SCREEN SYNC ON
570 SyncEnabled=(ERR=0)
575 ON ERROR GOTO 0
580 RETURN
600 CameraX=2.42 : CameraY=1.58 : CameraZ=3.25 : Yaw=-0.59 : Pitch=-0.15 : RETURN
650 REM Move along each axis separately so the camera slides along obstacles.
660 StepLength=2*DT/SQR(Walk*Walk+Strafe*Strafe)
670 DX=(Walk*HeadingX-Strafe*HeadingZ)*StepLength
680 DZ=(Walk*HeadingZ+Strafe*HeadingX)*StepLength
690 TryX=MAX(-3.82,MIN(3.82,CameraX+DX)) : TryZ=CameraZ : GOSUB 750
700 IF Blocked=0 THEN CameraX=TryX
710 TryX=CameraX : TryZ=MAX(-3.22,MIN(3.62,CameraZ+DZ)) : GOSUB 750
720 IF Blocked=0 THEN CameraZ=TryZ
730 RETURN
750 Blocked=0
760 FOR I=0 TO UBOUND(Layout,1)
770 IF Layout(I,5)>0 AND ABS(TryX-Layout(I,0))<Layout(I,5)+0.18 AND ABS(TryZ-Layout(I,2))<Layout(I,6)+0.18 THEN Blocked=1
780 NEXT I
790 RETURN
1000 REM Floorboards and wall panels are built once as one mesh of quads.
1010 Panel=0
1020 FOR BoardRow=0 TO 15
1030   PZ=-3.4+BoardRow*0.45 : OffsetX=0.65*((BoardRow MOD 3)-1)
1040   FOR BoardCol=0 TO 3
1050     PX=-4+BoardCol*2 : EndX=PX+2 : PY=0
1060     IF BoardCol>0 THEN PX=PX+OffsetX
1070     IF BoardCol<3 THEN EndX=EndX+OffsetX
1080     UX=0 : UY=0 : UZ=0.45 : VX=EndX-PX : VY=0 : VZ=0
1090     Tone=(BoardRow*13+BoardCol*23) MOD 21
1100     Red=160+Tone : Green=116+Tone : Blue=82+Tone
1110     GOSUB 1300
1120   NEXT BoardCol
1130 NEXT BoardRow
1140 RESTORE 4010
1150 FOR WallPanel=1 TO 14
1160   READ PX,PY,PZ,UX,UY,UZ,VX,VY,VZ,Red,Green,Blue
1170   GOSUB 1300
1180 NEXT WallPanel
1190 RETURN
1300 REM Store a panel given one corner and two edges.
1310 First=4*Panel
1320 RoomV(First,0)=PX : RoomV(First,1)=PY : RoomV(First,2)=PZ
1330 RoomV(First+1,0)=PX+UX : RoomV(First+1,1)=PY+UY : RoomV(First+1,2)=PZ+UZ
1340 RoomV(First+2,0)=PX+UX+VX : RoomV(First+2,1)=PY+UY+VY : RoomV(First+2,2)=PZ+UZ+VZ
1350 RoomV(First+3,0)=PX+VX : RoomV(First+3,1)=PY+VY : RoomV(First+3,2)=PZ+VZ
1360 FOR Corner=0 TO 3 : RoomF(Panel,Corner)=First+Corner : NEXT Corner
1370 RoomRGB(Panel,0)=Red : RoomRGB(Panel,1)=Green : RoomRGB(Panel,2)=Blue
1380 Panel=Panel+1 : RETURN
3000 REM Furniture layout: X, Y, Z, yaw, scale, collision half-width and half-depth.
3010 DATA -1.05,0,-2.57,0,1,1.50,.80
3020 DATA -2.80,0,1.02,1.57079632679,1,.90,.90
3025 REM The table stands .0184 units above the floor on the rug.
3030 DATA -1.10,.0184,-.63,0,1,1.20,.75
3040 DATA -1.10,0,-.63,0,1.15,0,0
3050 DATA -3.20,0,-2.50,0,1,.50,.50
3060 DATA 2.37,0,-2.84,0,1,1.05,.50
3070 DATA -.99,2.02,-3.39,0,.92,0,0
3080 DATA -.80,.5184,-.63,0,1,0,0
3090 DATA 3.99,1.92,-.42,-1.57079632679,.84,0,0
4000 REM Walls, ceiling, skirting and door: corner, two edges, RGB.
4010 DATA -4,0,-3.4, 8,0,0, 0,2.8,0, 127,161,152
4020 DATA 4,0,3.8, -8,0,0, 0,2.8,0, 217,202,176
4030 DATA -4,0,3.8, 0,0,-7.2, 0,2.8,0, 217,202,176
4040 DATA 4,0,-3.4, 0,0,7.2, 0,2.8,0, 217,202,176
4050 DATA -4,2.8,-3.4, 8,0,0, 0,0,7.2, 231,226,213
4060 DATA -4,0,-3.39, 8,0,0, 0,.13,0, 205,194,176
4070 DATA 4,0,3.79, -8,0,0, 0,.13,0, 205,194,176
4080 DATA -3.99,0,3.8, 0,0,-7.2, 0,.13,0, 205,194,176
4090 DATA 3.99,0,-3.4, 0,0,7.2, 0,.13,0, 205,194,176
4100 DATA 1.50,0,3.78, -1.16,0,0, 0,2.18,0, 112,150,144
4110 DATA 1.56,0,3.77, -.06,0,0, 0,2.18,0, 202,189,164
4120 DATA .34,0,3.77, -.06,0,0, 0,2.18,0, 202,189,164
4130 DATA 1.56,2.18,3.77, -1.28,0,0, 0,.06,0, 202,189,164
4140 DATA .59,1.02,3.76, -.11,0,0, 0,.06,0, 228,172,78
