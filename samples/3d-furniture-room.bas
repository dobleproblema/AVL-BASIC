10 REM Furniture Bits by Kay Lousberg, CC0.
15 REM https://kaylousberg.itch.io/furniture-bits
16 REM See 3d-furniture-room-lights.bas for two lamps with independent shadow maps.
17 REM M compares per-light shadows with a global shadow on the finished image.
18 REM Q cycles the shadow map through 100%, 75%, 50% and 25%.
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
61 MOUSE ON : DIM B(1,2),CabinetBox(1,2),Bounds(6,3)
62 SyncEnabled=0 : GOSUB ToggleSync
65 MAT BASE 0 : DIM D(WIDTH-1,HEIGHT-1),Layout(8,4),RoomV(0,0),RoomF(0,0),RoomRGB(0,0)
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
124 ChairID=2 : LampID=5 : DoorID=10
125 GOSUB FitFurniture
126 LampOn=1 : Shadows=1 : LampX=Layout(4,0) : LampY=2.36 : LampZ=Layout(4,2)
128 ShadowScale=1 : GlobalMode=0
130 ShadowDirty=1 : MESHID OFF
135 GOSUB ResetCamera : LAST=TIME : FpsStart=LAST
140 REM The focal length scales with the canvas width to keep the same field of view.
145 Focal=WIDTH/2 : Limited=1 : FpsText$="-- FPS"
150 Keys$="WASD  ARROWS  L LAMP  H SHADOWS  G FOG  R RESET  ESC EXIT"
155 IF WIDTH<950 THEN Keys$="WASD  ARROWS  L LAMP  H SHADOWS  G FOG"
156 IF WIDTH<810 THEN Keys$="WASD ARROWS L H G"
190 REM Update the camera, draw every object with the same depth buffer, then present.
195 MainLoop:
200 NOW=TIME : DT=MIN(NOW-LAST,0.08) : LAST=NOW
205 IF KEYDOWN(27) THEN SCREEN CLOSE:END
210 GOSUB ReadControls
220 GOSUB MoveCamera
225 IF LampOn AND Shadows AND ShadowDirty THEN GOSUB UpdateShadows
230 GOSUB SetLights
245 MESHCAMERA CameraX,CameraY,CameraZ,CameraX+HeadingX*LookScale,CameraY+SIN(Pitch),CameraZ+HeadingZ*LookScale,Focal,0.08,14
250 CLG OFFSCREEN : MAT D=0
255 GOSUB DrawRoom
256 IF LampOn AND Shadows AND GlobalMode THEN MESHSHADOW D,.26,.05 ' GLOBAL uses a fixed bias.
260 GOSUB DrawHUD
270 GOSUB PresentFrame
280 GOTO MainLoop
399 DrawRoom:
400 REM Draw the furniture first so the walls and floor skip hidden pixels.
403 GOSUB DrawCasters
405 MESHID 0 : MESHPOSE 0,0,0,0,0,0 : FMESH D,RoomV,RoomF,RoomRGB SCENE
410 TMESH Tile$,D,TileV,TileF,TileUV SCENE
415 MESHID DoorID : GOSUB PlaceDoor : FMESH D,DoorV,DoorF,DoorRGB SCENE
420 Prop=3 : GOSUB PlaceProp : TMESH RugTex$,D,RugV,RugF,RugUV SCENE
425 Prop=6 : GOSUB PlaceProp : TMESH Atlas$,D,PictureV,PictureF,PictureUV SCENE
430 Prop=8 : GOSUB PlaceProp : TMESH Atlas$,D,PictureV,PictureF,PictureUV SCENE
440 REM Light up the lampshade itself.
445 IF LampOn THEN MESHLIGHT 0,0,0,.8,0,0:MESHLIGHT SUN 0,2,1,1.3,RGB(255,178,72)
450 Prop=4 : GOSUB PlaceProp : TMESH Atlas$,D,LampV,LampF,LampUV SCENE
455 RETURN
459 DrawCasters:
460 REM Objects that cast shadows. Draw these from the lamp and from the viewer.
470 Prop=0 : GOSUB PlaceProp : TMESH Atlas$,D,CouchV,CouchF,CouchUV SCENE
475 Prop=1 : GOSUB PlaceProp : TMESH ChairTex$,D,ChairV,ChairF,ChairUV SCENE
480 Prop=2 : GOSUB PlaceProp : TMESH Atlas$,D,TableV,TableF,TableUV SCENE
483 REM Skip the detailed cabinet when its box is completely outside the view.
485 IF MESHVISIBLE(CabinetBox) THEN Prop=5 : GOSUB PlaceProp : TMESH Atlas$,D,CabinetV,CabinetF,CabinetUV SCENE
490 Prop=7 : GOSUB PlaceProp : TMESH Atlas$,D,PlantV,PlantF,PlantUV SCENE
500 RETURN
519 PlaceProp:
520 MESHPOSE Layout(Prop,0),Layout(Prop,1),Layout(Prop,2),0,Layout(Prop,3),0,Layout(Prop,4)
523 REM Reserve ID 0 for the walls. Layout rows 0 to 8 get IDs 1 to 9.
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
600 CameraX=2.42 : CameraY=1.58 : CameraZ=3.25 : Yaw=-0.59 : Pitch=-0.15
602 REM If the chair now occupies the starting spot, put it back.
603 TryX=CameraX : TryZ=CameraZ : GOSUB CheckPosition
605 IF Blocked THEN RESTORE 3020:READ Layout(1,0),Layout(1,1),Layout(1,2):GOSUB FitFurniture:ShadowDirty=1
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
760 FOR I=0 TO 6
765   IF I=3 THEN CONTINUE
770   IF TryX>Bounds(I,0)-.18 AND TryX<Bounds(I,1)+.18 AND TryZ>Bounds(I,2)-.18 AND TryZ<Bounds(I,3)+.18 THEN Blocked=1
780 NEXT I
790 RETURN
799 SetLights:
800 REM USE shadows only the lamp. The global pass at line 256 also darkens daylight.
810 MESHLIGHT 0,0,0,.46,0,0,.85
815 MESHLIGHT SUN 2,4,3,.43,RGB(165,202,255)
820 IF LampOn=0 THEN RETURN
822 MESHLIGHT ADD LampX,LampY,LampZ,2,.22,RGB(255,209,146)
825 IF Shadows AND GlobalMode=0 THEN MESHSHADOW USE 1
830 RETURN
849 UpdateShadows:
850 REM Save the view from the lamp. Walking around reuses the same map.
852 MESHLIGHT 0,0,0,1,0,0
855 MESHSHADOW SCALE ShadowScale
860 MESHCAMERA LampX,LampY,LampZ,0,0,0,HEIGHT*.53,.08
865 CLG OFFSCREEN : MAT D=0
870 GOSUB DrawCasters
880 IF GlobalMode THEN MESHSHADOW MAP D ELSE MESHSHADOW MAP D,1
885 ShadowDirty=0
890 RETURN
900 ReadControls:
902 ModeKey=KEYDOWN(77)
905 SyncKey=KEYDOWN(86) : CapKey=KEYDOWN(70) : QualityKey=KEYDOWN(81)
910 SyncPressed=(SyncKey<>0 AND LastSyncKey=0)
912 ModePressed=(ModeKey<>0 AND LastModeKey=0)
915 CapPressed=(CapKey<>0 AND LastCapKey=0)
916 QualityPressed=(QualityKey<>0 AND LastQualityKey=0)
920 IF SyncPressed THEN GOSUB ToggleSync
925 IF CapPressed THEN Limited=1-Limited
927 IF ModePressed THEN GlobalMode=1-GlobalMode : ShadowDirty=1
930 IF SyncPressed OR CapPressed OR QualityPressed OR ModePressed THEN FpsStart=TIME:FpsCount=0:FpsText$="-- FPS"
932 LastModeKey=ModeKey
935 LastSyncKey=SyncKey : LastCapKey=CapKey : LastQualityKey=QualityKey
940 IF KEYDOWN(82) THEN GOSUB ResetCamera
945 REM Pick from the last displayed frame before clearing it.
950 Button=MOUSELEFT : LightKey=KEYDOWN(76) : ShadowKey=KEYDOWN(72) : FogKey=KEYDOWN(71)
955 IF NOT Button THEN Held=0
960 IF Button AND NOT WasDown AND MOUSEY>24 THEN Held=MESHPICK(MOUSEX,MOUSEY)
965 IF (LightKey AND NOT WasLight) OR (Held=LampID AND NOT WasDown) THEN LampOn=1-LampOn
970 IF Held=DoorID AND NOT WasDown THEN GOSUB ToggleDoor
975 IF ShadowKey AND NOT WasShadow THEN Shadows=1-Shadows
980 IF FogKey AND NOT WasFog THEN
985   Foggy=1-Foggy
990   IF Foggy THEN MESHFOG RGB(179,198,213),2,9 ELSE MESHFOG OFF
995 ENDIF
998 IF QualityPressed THEN ShadowScale=IIF(ShadowScale=.25,1,ShadowScale-.25) : ShadowDirty=1
1000 WasDown=Button : WasLight=LightKey : WasShadow=ShadowKey : WasFog=FogKey
1005 RETURN
1100 DrawHUD:
1105 GOSUB ShowHint
1110 INK RGB(29,35,39) : FRECTANGLE 0,0,WIDTH-1,24
1115 HUDColor=RGB(217,226,223)
1120 MOVE 14,18 : LABEL Keys$,HUDColor,-1
1122 MOVE WIDTH-464,18 : LABEL IIF(GlobalMode,"M GLOBAL","M PER LIGHT"),RGB(255,230,157),-1
1124 MOVE WIDTH-356,18 : LABEL "Q "+TRIM$(STR$(100*ShadowScale))+"%",RGB(255,230,157),-1
1125 SyncText$="V VSYNC OFF" : IF SyncEnabled THEN SyncText$="V VSYNC ON"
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
1450 Prop=4 : GOSUB PlaceProp : MESHBOUNDS LampV,B SCENE : GOSUB StoreBounds
1460 Prop=5 : GOSUB PlaceProp : MESHBOUNDS CabinetV,B SCENE : MAT CabinetBox=B : GOSUB StoreBounds
1465 REM Slot 6 holds the door footprint. Pictures and the rug do not block movement.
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
1840 IF Hover=LampID THEN Tip$="CLICK LAMP"
1850 IF Tip$<>"" THEN MOVE 14,HEIGHT-10:LABEL Tip$,RGB(255,248,207),-1
1860 RETURN
1899 MoveChair:
1900 REM Move the armchair only if its new footprint is clear.
1910 ChairXMin=Bounds(1,0)+DX : ChairXMax=Bounds(1,1)+DX : ChairZMin=Bounds(1,2)+DZ : ChairZMax=Bounds(1,3)+DZ
1920 IF ChairXMin<-4 OR ChairXMax>4 OR ChairZMin<-3.4 OR ChairZMax>3.74 THEN RETURN
1930 IF CameraX>ChairXMin-.18 AND CameraX<ChairXMax+.18 AND CameraZ>ChairZMin-.18 AND CameraZ<ChairZMax+.18 THEN RETURN
1940 Blocked=0
1950 FOR I=0 TO 6
1955   IF I=1 OR I=3 THEN CONTINUE
1960   IF ChairXMax>Bounds(I,0) AND ChairXMin<Bounds(I,1) AND ChairZMax>Bounds(I,2) AND ChairZMin<Bounds(I,3) THEN Blocked=1
1970 NEXT I
1980 IF Blocked THEN RETURN
1990 Layout(1,0)=Layout(1,0)+DX : Layout(1,2)=Layout(1,2)+DZ
1995 Prop=1 : GOSUB PlaceProp : MESHBOUNDS ChairV,B SCENE : GOSUB StoreBounds
2000 ShadowDirty=1 : RETURN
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
3050 DATA -3.20,0,-2.50,0,1
3060 DATA 2.37,0,-2.84,0,1
3070 DATA -.99,2.02,-3.39,0,.92
3080 DATA -.80,0,-.63,0,1
3090 DATA 3.99,1.92,-.42,-1.57079632679,.84
