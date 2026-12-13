10 REM Furniture Bits by Kay Lousberg, CC0.
15 REM https://kaylousberg.itch.io/furniture-bits
16 REM Click either lamp or press 1 / 2. H cycles both shadow maps, none, red only.
17 REM Hold the chair and use WASD to move it. Click the door to open it.
18 REM Q cycles both shadow maps through 100%, 75%, 50% and 25%.
20 IMPORT "lib/furniture-bits/couch_pillows/couch_pillows.bas" AS Couch
25 IMPORT "lib/furniture-room/armchair-teal.bas" AS Armchair
30 IMPORT "lib/furniture-bits/table_low/table_low.bas" AS LowTable
35 IMPORT "lib/furniture-room/rug-woven.bas" AS Rug
40 IMPORT "lib/furniture-bits/lamp_standing/lamp_standing.bas" AS Lamp
45 IMPORT "lib/furniture-bits/cabinet_medium_decorated/cabinet_medium_decorated.bas" AS Cabinet
50 IMPORT "lib/furniture-bits/pictureframe_large_A/pictureframe_large_A.bas" AS Picture
55 IMPORT "lib/furniture-bits/cactus_small_A/cactus_small_A.bas" AS Cactus
57 IMPORT "lib/furniture-room/interior.bas" AS Interior
60 MODE 960 : SCREEN : RAD : PAPER RGB(28,32,36) : CLG : SMALLFONT TRANSPARENT
61 MOUSE ON : DIM B(1,2),CabinetBox(1,2),Bounds(7,3)
62 SyncEnabled=0 : GOSUB ToggleSync
65 MAT BASE 0 : DIM D(WIDTH-1,HEIGHT-1),Layout(9,4),RoomV(0,0),RoomF(0,0),RoomRGB(0,0)
66 DIM RedDepth(WIDTH-1,HEIGHT-1),BlueDepth(WIDTH-1,HEIGHT-1)
68 DIM DoorV(0,0),DoorF(0,0),DoorRGB(0,0),TileV(0,0),TileF(0,0),TileUV(0,0,0)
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
121 CALL Interior.MakeRoom(RoomV,RoomF,RoomRGB)
122 CALL Interior.LoadDoor(DoorV,DoorF,DoorRGB)
123 CALL Interior.LoadTile(TileV,TileF,TileUV) : Tile$=Interior.FNTile$()
124 RedLamp=4 : BlueLamp=9 : RedID=RedLamp+1 : BlueID=BlueLamp+1
125 ChairID=2 : DoorID=11 : GOSUB FitFurniture
126 RedOn=1 : BlueOn=1 : Shadows=2
127 RedX=Layout(RedLamp,0) : RedZ=Layout(RedLamp,2) : BlueX=Layout(BlueLamp,0) : BlueZ=Layout(BlueLamp,2)
128 LampY=2.34 : RedColor=RGB(255,28,21) : BlueColor=RGB(18,35,255)
129 Ambient=0.255 : RedPower=3.25 : BluePower=4.25 : Falloff=0.185
130 RedDirty=1 : BlueDirty=1 : MESHID OFF
131 REM A neutral finish makes each shadow easier to see. T restores the original wood.
132 TopTex$="1x1:f3efe8"
133 ShadowScale=1
135 GOSUB ResetCamera : LAST=TIME : FpsStart=LAST
140 REM The focal length scales with the canvas width to keep the same field of view.
145 Focal=WIDTH/2 : Limited=1 : FpsText$="-- FPS"
150 Keys$="C CLOSE  T WOOD  G FOG  WASD  R  ESC"
155 IF WIDTH<940 THEN Keys$=""
190 REM Update the camera, draw every object with the same depth buffer, then present.
195 MainLoop:
200 NOW=TIME : DT=MIN(NOW-LAST,0.08) : LAST=NOW
205 IF KEYDOWN(27) THEN SCREEN CLOSE:END
210 GOSUB ReadControls
220 GOSUB MoveCamera
225 GOSUB UpdateShadows
230 GOSUB SetLights
245 MESHCAMERA CameraX,CameraY,CameraZ,CameraX+HeadingX*LookScale,CameraY+SIN(Pitch),CameraZ+HeadingZ*LookScale,Focal,0.08,14
250 CLG OFFSCREEN : MAT D=0
255 GOSUB DrawRoom
260 GOSUB DrawHUD
270 GOSUB PresentFrame
280 GOTO MainLoop
399 DrawRoom:
400 REM Draw nearer furniture before the walls to skip hidden shadow samples.
405 GOSUB DrawCasters
410 Prop=3 : GOSUB PlaceProp : TMESH RugTex$,D,RugV,RugF,RugUV SCENE
415 MESHID DoorID : GOSUB PlaceDoor : FMESH D,DoorV,DoorF,DoorRGB SCENE
420 Prop=6 : GOSUB PlaceProp : TMESH Atlas$,D,PictureV,PictureF,PictureUV SCENE
425 Prop=8 : GOSUB PlaceProp : TMESH Atlas$,D,PictureV,PictureF,PictureUV SCENE
430 MESHID 0 : MESHPOSE 0,0,0,0,0,0 : FMESH D,RoomV,RoomF,RoomRGB SCENE
435 TMESH Tile$,D,TileV,TileF,TileUV SCENE
440 Prop=RedLamp : Lit=RedOn : Glow=RedColor : GOSUB DrawLamp
445 Prop=BlueLamp : Lit=BlueOn : Glow=BlueColor : GOSUB DrawLamp
450 RETURN
459 DrawCasters:
460 GOSUB DrawFixed : GOSUB DrawChair : RETURN
465 DrawChair:
470 Prop=1 : GOSUB PlaceProp : TMESH ChairTex$,D,ChairV,ChairF,ChairUV SCENE
472 RETURN
474 DrawFixed:
475 Prop=0 : GOSUB PlaceProp : TMESH Atlas$,D,CouchV,CouchF,CouchUV SCENE
480 Prop=2 : GOSUB PlaceProp : TMESH TopTex$,D,TableV,TableF,TableUV SCENE
483 REM Skip the detailed cabinet when its box is completely outside the view.
485 IF MESHVISIBLE(CabinetBox) THEN Prop=5 : GOSUB PlaceProp : TMESH Atlas$,D,CabinetV,CabinetF,CabinetUV SCENE
490 Prop=7 : GOSUB PlaceProp : TMESH Atlas$,D,PlantV,PlantF,PlantUV SCENE
500 RETURN
501 DrawLamp:
502 REM An unlit lamp receives the room lighting just like the other furniture.
503 IF Lit THEN
504   MESHLIGHT 0,0,0,.28,0,0,.95 : MESHLIGHT SUN 0,1,0,3,Glow
505 ELSE
506   GOSUB SetLights
507 ENDIF
508 DrawLampMesh:
509 GOSUB PlaceProp : TMESH Atlas$,D,LampV,LampF,LampUV SCENE
510 RETURN
519 PlaceProp:
520 MESHPOSE Layout(Prop,0),Layout(Prop,1),Layout(Prop,2),0,Layout(Prop,3),0,Layout(Prop,4)
523 REM Reserve ID 0 for the walls. Layout rows 0 to 9 get IDs 1 to 10.
525 MESHID Prop+1
530 RETURN
549 ToggleSync:
550 REM Toggle display synchronization.
555 IF SyncEnabled THEN SCREEN SYNC OFF:SyncEnabled=0:RETURN
560 ON ERROR RESUME NEXT
565 SCREEN SYNC ON
570 SyncEnabled=(ERR=0)
575 ON ERROR GOTO 0
580 RETURN
599 ResetCamera:
600 CameraX=-1.42 : CameraY=1.98 : CameraZ=3.605 : Yaw=0.244 : Pitch=-0.206
601 IF CloseView THEN CameraX=-.70:CameraY=2.1:CameraZ=1.64:Yaw=-.14:Pitch=-.585
602 REM If the chair now occupies the starting spot, put it back.
603 TryX=CameraX : TryZ=CameraZ : GOSUB CheckPosition
605 IF Blocked THEN RESTORE 3020:READ Layout(1,0),Layout(1,1),Layout(1,2):GOSUB FitFurniture:RedDirty=1:BlueDirty=1
607 RETURN
610 MoveCamera:
615 Yaw=Yaw+(KEYDOWN(28)-KEYDOWN(29))*1.65*DT
620 Pitch=MAX(-0.7,MIN(0.7,Pitch+(KEYDOWN(31)-KEYDOWN(30))*1.25*DT))
625 Walk=KEYDOWN(83)-KEYDOWN(87) : Strafe=KEYDOWN(65)-KEYDOWN(68)
630 HeadingX=SIN(Yaw) : HeadingZ=-COS(Yaw)
635 IF Walk<>0 OR Strafe<>0 THEN GOSUB WalkRoom
640 LookScale=COS(Pitch)
645 RETURN
649 WalkRoom:
650 REM Move along each axis separately so the camera slides along obstacles.
660 StepLength=2*DT/SQR(Walk*Walk+Strafe*Strafe)
670 DX=(Walk*HeadingX-Strafe*HeadingZ)*StepLength
680 DZ=(Walk*HeadingZ+Strafe*HeadingX)*StepLength
685 IF Held=ChairID THEN GOSUB MoveChair:RETURN
690 TryX=MAX(-3.82,MIN(3.82,CameraX+DX)) : TryZ=CameraZ : GOSUB CheckPosition
700 IF Blocked=0 THEN CameraX=TryX
710 TryX=CameraX : TryZ=MAX(-3.22,MIN(3.62,CameraZ+DZ)) : GOSUB CheckPosition
720 IF Blocked=0 THEN CameraZ=TryZ
730 RETURN
749 CheckPosition:
750 Blocked=0
760 FOR I=0 TO 7
765   IF I=3 THEN CONTINUE
770   IF TryX>Bounds(I,0)-.18 AND TryX<Bounds(I,1)+.18 AND TryZ>Bounds(I,2)-.18 AND TryZ<Bounds(I,3)+.18 THEN Blocked=1
780 NEXT I
790 RETURN
799 SetLights:
800 REM Each shadow map affects only the point light immediately before USE.
805 MESHLIGHT 0,0,0,Ambient,0,0,.85
810 IF RedOn THEN
812   MESHLIGHT ADD RedX,LampY,RedZ,RedPower,Falloff,RedColor
814   IF Shadows>=1 THEN MESHSHADOW USE 1,1,.06
816 ENDIF
820 IF BlueOn THEN
822   MESHLIGHT ADD BlueX,LampY,BlueZ,BluePower,Falloff,BlueColor
824   IF Shadows=2 THEN MESHSHADOW USE 2,1,.06
826 ENDIF
830 RETURN
849 UpdateShadows:
850 REM Walking reuses both shadow maps. Only the chair moves in the lamps' views.
852 IF RedDirty=0 AND BlueDirty=0 THEN RETURN
854 MESHLIGHT 0,0,0,1,0,0
855 REM MAP restores full resolution, so set the scale for each lamp.
860 IF RedDirty AND RedOn AND Shadows>=1 THEN
861   MESHSHADOW SCALE ShadowScale
862   MESHCAMERA RedX,LampY,RedZ,-1,0,-.5,HEIGHT*0.55,.08
863   IF RedCached THEN
864     MAT D=RedDepth
865   ELSE
866     OtherLamp=BlueLamp : GOSUB DrawFixedMap
867     MAT RedDepth=D : RedCached=1
868   ENDIF
869   GOSUB DrawChair : MESHSHADOW MAP D,1 : RedDirty=0
870 ENDIF
871 IF BlueDirty AND BlueOn AND Shadows=2 THEN
872   MESHSHADOW SCALE ShadowScale
873   MESHCAMERA BlueX,LampY,BlueZ,-1,0,-.5,HEIGHT*0.55,.08
874   IF BlueCached THEN
875     MAT D=BlueDepth
876   ELSE
877     OtherLamp=RedLamp : GOSUB DrawFixedMap
878     MAT BlueDepth=D : BlueCached=1
879   ENDIF
880   GOSUB DrawChair : MESHSHADOW MAP D,2 : BlueDirty=0
881 ENDIF
885 RETURN
890 DrawFixedMap:
891 REM Each light sees the other lamp, even when it is off. Skip its own shade.
892 CLG OFFSCREEN : MAT D=0
894 GOSUB DrawFixed
895 Prop=OtherLamp : GOSUB DrawLampMesh
896 RETURN
900 ReadControls:
905 SyncKey=KEYDOWN(86) : CapKey=KEYDOWN(70) : QualityKey=KEYDOWN(81)
910 SyncPressed=(SyncKey<>0 AND LastSyncKey=0)
915 CapPressed=(CapKey<>0 AND LastCapKey=0)
916 QualityPressed=(QualityKey<>0 AND LastQualityKey=0)
920 IF SyncPressed THEN GOSUB ToggleSync
925 IF CapPressed THEN Limited=1-Limited
926 IF QualityPressed THEN
927   ShadowScale=IIF(ShadowScale=.25,1,ShadowScale-.25)
928   RedCached=0 : BlueCached=0 : RedDirty=1 : BlueDirty=1
929 ENDIF
930 IF SyncPressed OR CapPressed OR QualityPressed THEN FpsStart=TIME:FpsCount=0:FpsText$="-- FPS"
935 LastSyncKey=SyncKey : LastCapKey=CapKey : LastQualityKey=QualityKey
936 ViewKey=KEYDOWN(67) : WoodKey=KEYDOWN(84)
937 IF ViewKey AND NOT WasView THEN CloseView=1-CloseView:GOSUB ResetCamera
938 IF WoodKey AND NOT WasWood THEN Wood=1-Wood:IF Wood THEN TopTex$=Atlas$ ELSE TopTex$="1x1:f3efe8"
939 WasView=ViewKey : WasWood=WoodKey
940 IF KEYDOWN(82) THEN CloseView=0:GOSUB ResetCamera
945 REM Pick from the last displayed frame before clearing it.
950 Button=MOUSELEFT : RedKey=KEYDOWN(49) : BlueKey=KEYDOWN(50)
952 ShadowKey=KEYDOWN(72) : FogKey=KEYDOWN(71)
955 IF NOT Button THEN Held=0
960 IF Button AND NOT WasDown AND MOUSEY>24 THEN Held=MESHPICK(MOUSEX,MOUSEY)
965 IF (RedKey AND NOT WasRed) OR (Held=RedID AND NOT WasDown) THEN RedOn=1-RedOn
967 IF (BlueKey AND NOT WasBlue) OR (Held=BlueID AND NOT WasDown) THEN BlueOn=1-BlueOn
970 IF Held=DoorID AND NOT WasDown THEN GOSUB ToggleDoor
975 IF ShadowKey AND NOT WasShadow THEN Shadows=(Shadows+1) MOD 3
980 IF FogKey AND NOT WasFog THEN
985   Foggy=1-Foggy
990   IF Foggy THEN MESHFOG RGB(179,198,213),2,9 ELSE MESHFOG OFF
995 ENDIF
1000 WasDown=Button : WasRed=RedKey : WasBlue=BlueKey : WasShadow=ShadowKey : WasFog=FogKey
1005 RETURN
1100 DrawHUD:
1105 GOSUB ShowHint
1110 INK RGB(29,35,39) : FRECTANGLE 0,0,WIDTH-1,24
1115 HUDColor=RGB(217,226,223)
1116 RedText$="1 RED OFF" : IF RedOn THEN RedText$="1 RED ON"
1117 BlueText$="2 BLUE OFF" : IF BlueOn THEN BlueText$="2 BLUE ON"
1118 Maps$="H SHADOWS OFF"
1119 IF Shadows=1 THEN Maps$="H SHADOWS RED"
1120 IF Shadows=2 THEN Maps$="H SHADOWS BOTH"
1121 MOVE 12,18 : LABEL RedText$,RGB(255,120,105),-1
1122 MOVE 96,18 : LABEL BlueText$,RGB(120,176,255),-1
1123 MOVE 184,18 : LABEL Maps$,HUDColor,-1
1124 MOVE 304,18 : LABEL "Q "+TRIM$(STR$(100*ShadowScale))+"%",RGB(255,230,157),-1
1125 MOVE 374,18 : LABEL Keys$,HUDColor,-1
1126 SyncText$="V VSYNC OFF" : IF SyncEnabled THEN SyncText$="V VSYNC ON"
1130 CapText$="F CAP OFF" : IF Limited THEN CapText$="F CAP 60"
1135 MOVE WIDTH-280,18 : LABEL SyncText$,HUDColor,-1
1140 MOVE WIDTH-184,18 : LABEL CapText$,HUDColor,-1
1145 MOVE WIDTH-14-8*LEN(FpsText$),18 : LABEL FpsText$,HUDColor,-1
1155 RETURN
1200 PresentFrame:
1205 IF Limited THEN FRAME 60 ELSE FRAME
1210 PresentedAt=TIME : FpsCount=FpsCount+1
1215 IF PresentedAt-FpsStart>=0.5 THEN
1220   Fps=FpsCount/(PresentedAt-FpsStart)
1225   FpsText$=TRIM$(DEC$(Fps,"####.#"))+" FPS"
1230   FpsStart=PresentedAt : FpsCount=0
1235 ENDIF
1240 RETURN
1399 FitFurniture:
1400 REM Fit collision boxes to the posed furniture. The rug supports the table, the table supports the cactus.
1410 Prop=3 : GOSUB PlaceProp : MESHBOUNDS RugV,B SCENE : Layout(2,1)=B(1,1)
1420 Prop=2 : GOSUB PlaceProp : MESHBOUNDS TableV,B SCENE : GOSUB StoreBounds : Layout(7,1)=B(1,1)
1430 Prop=0 : GOSUB PlaceProp : MESHBOUNDS CouchV,B SCENE : GOSUB StoreBounds
1440 Prop=1 : GOSUB PlaceProp : MESHBOUNDS ChairV,B SCENE : GOSUB StoreBounds
1450 Prop=RedLamp : GOSUB PlaceProp : MESHBOUNDS LampV,B SCENE : GOSUB StoreBounds
1455 Prop=BlueLamp : GOSUB PlaceProp : MESHBOUNDS LampV,B SCENE : Prop=7 : GOSUB StoreBounds
1460 Prop=5 : GOSUB PlaceProp : MESHBOUNDS CabinetV,B SCENE : MAT CabinetBox=B : GOSUB StoreBounds
1465 REM Slots 6 and 7 hold the door and blue lamp. Pictures and the rug do not block movement.
1470 GOSUB DoorBounds : RETURN
1499 StoreBounds:
1500 Bounds(Prop,0)=B(0,0) : Bounds(Prop,1)=B(1,0)
1510 Bounds(Prop,2)=B(0,2) : Bounds(Prop,3)=B(1,2)
1520 RETURN
1549 PlaceDoor:
1550 MESHPOSE 1.50,0,3.78,0,DoorAngle,0 : RETURN
1559 DoorBounds:
1560 Prop=6 : GOSUB PlaceDoor : MESHBOUNDS DoorV,B SCENE : GOSUB StoreBounds : RETURN
1799 ShowHint:
1800 REM Hover over an interactive object for a hint.
1810 Hover=0 : Tip$="" : IF MOUSEY>24 THEN Hover=MESHPICK(MOUSEX,MOUSEY)
1820 IF Hover=ChairID OR Held=ChairID THEN Tip$="HOLD + WASD TO MOVE CHAIR"
1830 IF Hover=DoorID THEN Tip$="CLICK DOOR"
1840 IF Hover=RedID THEN Tip$="CLICK RED LAMP"
1845 IF Hover=BlueID THEN Tip$="CLICK BLUE LAMP"
1850 IF Tip$<>"" THEN MOVE 14,HEIGHT-10:LABEL Tip$,RGB(255,248,207),-1
1860 RETURN
1899 MoveChair:
1900 REM Move the armchair only if its new footprint is clear.
1910 ChairXMin=Bounds(1,0)+DX : ChairXMax=Bounds(1,1)+DX : ChairZMin=Bounds(1,2)+DZ : ChairZMax=Bounds(1,3)+DZ
1920 IF ChairXMin<-4 OR ChairXMax>4 OR ChairZMin<-3.4 OR ChairZMax>3.74 THEN RETURN
1930 IF CameraX>ChairXMin-.18 AND CameraX<ChairXMax+.18 AND CameraZ>ChairZMin-.18 AND CameraZ<ChairZMax+.18 THEN RETURN
1940 Blocked=0
1950 FOR I=0 TO 7
1955   IF I=1 OR I=3 THEN CONTINUE
1960   IF ChairXMax>Bounds(I,0) AND ChairXMin<Bounds(I,1) AND ChairZMax>Bounds(I,2) AND ChairZMin<Bounds(I,3) THEN Blocked=1
1970 NEXT I
1980 IF Blocked THEN RETURN
1990 Layout(1,0)=Layout(1,0)+DX : Layout(1,2)=Layout(1,2)+DZ
1995 Prop=1 : GOSUB PlaceProp : MESHBOUNDS ChairV,B SCENE : GOSUB StoreBounds
2000 RedDirty=1 : BlueDirty=1 : RETURN
2099 ToggleDoor:
2100 REM Keep the door clear of the viewer and the chair.
2110 DoorAngle=-1.38-DoorAngle : GOSUB DoorBounds
2120 TryX=CameraX : TryZ=CameraZ : GOSUB CheckPosition
2130 IF Bounds(1,1)>Bounds(6,0) AND Bounds(1,0)<Bounds(6,1) AND Bounds(1,3)>Bounds(6,2) THEN Blocked=1
2140 IF Blocked THEN DoorAngle=-1.38-DoorAngle:GOSUB DoorBounds
2150 RETURN
3000 REM Furniture layout: X, Y, Z, yaw, scale.
3010 DATA -1.05,0,-2.57,0,1
3020 DATA -2.80,0,1.02,1.5707963267948966,1
3030 DATA -1.10,0,-.63,0,1
3040 DATA -1.10,0,-.63,0,1.15
3050 DATA -3.22,0,-1.47,0,1
3060 DATA 2.37,0,-2.84,0,1
3070 DATA -.99,2.02,-3.39,0,.92
3080 DATA -1.05,0,-.75,0,1
3090 DATA 3.99,1.92,-.42,-1.57079632679,.84
3100 DATA 1.10,0,-1.23,0,1
