10 ' AVL Dungeon. Up to four torches cast independent shadows with smooth transitions.
20 ' Find the key, open the gate and reach the escape portal.
30 ' W/S or UP/DOWN walks; LEFT/RIGHT turns; A/D strafes; SPACE runs; E opens the gate.
40 ' L cycles flat, colour, shadows and moving shadows. Q changes the shadow map size.
42 ' 1 toggles bilinear filtering and 2 toggles mipmapping. Both start off.
45 ' F VSYNC; M map; V resolution; U fullscreen; J window; R restart; B music; N mute; ESC exit.
50 ScreenMode=960 : MODE ScreenMode : SCREEN : SCREEN FULL OFF : MOUSE OFF : RAD : PAPER 0 : CLG : MAT BASE 0
60 N=19 : SyncEnabled=1 : SCREEN SYNC ON : MapOn=0 : Radius=0.18
65 Lighting=3 : MapScale=.25 : MaxMaps=4
67 BilinearOn=0 : MipmapOn=0
70 Nt=12 : No=14 : Detail=2 : LampY=.77
80 DIM W(N-1,N-1),Seen(N-1,N-1),Rows$(N-1)
90 DIM Ox(No-1),Oy(No-1),Wnx(Nt-1),Wny(Nt-1),Kind(No-1),Art(2,31,15),Pal(10)
100 DIM LampX(Nt-1),LampZ(Nt-1),Tint(Nt-1),Fade(Nt-1),MapLamp(MaxMaps),Flame(Nt-1),LightY(Nt-1)
105 DIM ShadowStrength(MaxMaps),RankLamp(MaxMaps+1),RankScore(MaxMaps+1)
106 DIM Wanted(MaxMaps),LightSlot(Nt-1),EmptyMap(0,0)
110 DIM WallV(0,0),WallF(0,0),WallUV(0,0,0),IronV(Nt*28-1,2),IronF(Nt*7-1,3),IronC(Nt*7-1,2)
115 DIM CasterF(0,0),CasterRGB(0,0),CasterV(0,0)
120 DIM FloorV(0,0),CeilV(0,0),PlaneF(0,0),PlaneUV(0,0,0)
130 DIM ObjV(No*4-1,2),ObjF(No-1,3),ObjUV(No-1,3,1) : CALL configureDisplay
150 SMALLFONT TRANSPARENT : INK RGB(224,201,144)
160 LOCATE 3,2 : GPRINT "AVL DUNGEON - CARVING STONE AND LIGHT..." : FRAME
170 T=0 : CALL loadMaze : CALL buildWallTextures : CALL buildObjectArt(Art,Pal)
175 CALL buildPlanes : CALL buildSconces : CALL initObjects : CALL loadAudio : CALL resetPlay
180 Last=TIME : TLast=TIME : Fps=0 : Count=0 : Frames=0 : T=0
190 ' Main loop; elapsed-time motion and bounded collision substeps.
200 WHILE 1
210   Now=TIME : Dt=MAX(0.001,MIN(0.05,Now-Last)) : Last=Now : T=T+Dt
220   K$=UPPER$(INKEY$)
230   IF K$=CHR$(27) OR KEYDOWN(27) THEN EXIT WHILE
240   IF K$="M" THEN MapOn=1-MapOn
250   IF K$="V" THEN CALL nextResolution
260   IF K$="F" THEN
261     IF SyncEnabled THEN SCREEN SYNC OFF ELSE SCREEN SYNC ON
262     SyncEnabled=1-SyncEnabled
263   ENDIF
265   CALL displayInput
270   IF K$="L" THEN Lighting=(Lighting+1) MOD 4 : MAT MapLamp=-1
272   IF K$="Q" THEN MapScale=IIF(MapScale=.25,1,MapScale-.25) : MAT MapLamp=-1 : CALL shadowRect
274   IF K$="L" OR K$="F" OR K$="Q" THEN Count=0 : TLast=TIME
280   IF K$="R" THEN
290     CALL resetPlay : Last=TIME
300   ELSE
310     CALL handleAudioKeys
330     Turn=ABS(KEYDOWN(29))-ABS(KEYDOWN(28))
340     Walk=MAX(ABS(KEYDOWN(87)),ABS(KEYDOWN(30)))-MAX(ABS(KEYDOWN(83)),ABS(KEYDOWN(31)))
350     Strafe=ABS(KEYDOWN(68))-ABS(KEYDOWN(65)) : Running=ABS(KEYDOWN(32))
360     IF Won THEN Turn=0:Walk=0:Strafe=0
370     Ang=Ang+Turn*Dt*1.9 : Ang=Ang-2*PI*INT(Ang/(2*PI))
380     Dx=COS(Ang) : Dy=SIN(Ang) : Plx=-Dy*Plane : Ply=Dx*Plane
390     CALL movePlayer : CALL tryGate
399     ' Draw the maze, then the lantern and HUD in screen coordinates.
400     Hor=CanvasH/2+SIN(Pace)*2*UiScale
410     CALL drawWorld : CALL drawLantern
420     IF MapOn THEN CALL drawMinimap
440     CALL drawHud
450     FRAME
460     Count=Count+1 : Frames=Frames+1
470     IF TIME-TLast>=0.5 THEN Fps=Count/(TIME-TLast):Count=0:TLast=TIME
480   ENDIF
490 WEND
500 AUDIO STOP : SCREEN CLOSE
510 END
520 ' Circle movement, normalized diagonals, separate-axis sliding
530 DEF SUB movePlayer
540   LOCAL Speed, Mx, My, Steps, Mstep, OldX, OldY, Nx
550   LOCAL Ny
560   Speed=2.2+Running*1.3 : Mx=(Dx*Walk-Dy*Strafe)*Speed*Dt : My=(Dy*Walk+Dx*Strafe)*Speed*Dt
570   IF Walk<>0 AND Strafe<>0 THEN Mx=Mx*0.70710678118655:My=My*0.70710678118655
580   Steps=MAX(1,INT(MAX(ABS(Mx),ABS(My))/0.08)+1) : Mx=Mx/Steps : My=My/Steps
590   OldX=Px : OldY=Py
600   FOR Mstep=1 TO Steps
610     Nx=Px+Mx : IF FNCanOccupy(W,Nx,Py) THEN Px=Nx
620     Ny=Py+My : IF FNCanOccupy(W,Px,Ny) THEN Py=Ny
630   NEXT Mstep
640   Moved=SQR((Px-OldX)^2+(Py-OldY)^2) : Pace=Pace+Moved*7
650   CALL updateFootsteps
660   Seen(INT(Py),INT(Px))=1
670   IF Have=0 AND (Px-Ox(12))^2+(Py-Oy(12))^2<0.3 THEN
680     Have=1:Msg$="GOLD KEY FOUND - FIND THE LOCKED GATE":MsgT=T+4:CALL playKey
690   ENDIF
700   IF Won=0 AND Opened AND (Px-Ox(13))^2+(Py-Oy(13))^2<0.28 THEN
710     Won=1:Msg$="YOU ESCAPED AVL DUNGEON!  PRESS R TO EXPLORE AGAIN":MsgT=T+99999:CALL playVictory
720   ENDIF
730 SUBEND
740 ' Exact circle-to-solid-tile test; whole World array is passed by reference.
750 DEF FNCanOccupy(World,PosX,PosY)
760   LOCAL Cx,Cy,Qx,Qy
770   FNCanOccupy=0
780   IF PosX<Radius OR PosY<Radius OR PosX>N-Radius OR PosY>N-Radius THEN EXIT FN
790   FOR Cy=INT(PosY-Radius) TO INT(PosY+Radius)
800     FOR Cx=INT(PosX-Radius) TO INT(PosX+Radius)
810       IF World(Cy,Cx)<>0 THEN
820         Qx=MAX(Cx,MIN(Cx+1,PosX)) : Qy=MAX(Cy,MIN(Cy+1,PosY))
830         IF (PosX-Qx)^2+(PosY-Qy)^2<Radius*Radius THEN EXIT FN
840       ENDIF
850     NEXT Cx
860   NEXT Cy
870   FNCanOccupy=1
880 FNEND
890 ' The key is collected by proximity; E opens only the nearby gate
900 DEF SUB tryGate
910   LOCAL Dd, Facing
920   IF K$<>"E" OR Opened OR Won THEN EXIT SUB
930   Dd=(Px-14.5)^2+(Py-15.5)^2 : Facing=(14.5-Px)*Dx+(15.5-Py)*Dy
940   IF Dd>2.25 OR Facing<0.15 THEN Msg$="MOVE CLOSER AND FACE THE LOCKED GATE":MsgT=T+2:EXIT SUB
950   IF Have=0 THEN Msg$="THE GATE NEEDS THE GOLD KEY":MsgT=T+3:CALL playLatch:EXIT SUB
960   W(15,14)=0 : Opened=1 : Msg$="GATE UNLOCKED - REACH THE BLUE PORTAL" : MsgT=T+4 : CALL playGate : CALL buildWalls
970 SUBEND
980 ' Reset play state; generated textures and display settings are retained
990 DEF SUB resetPlay
1000   Px=1.65 : Py=3.12 : Ang=-.36 : Pace=0 : Have=0 : Opened=0 : Won=0
1010   MAT Seen=0 : W(15,14)=3 : CALL buildWalls
1020   Msg$="FIND THE GOLD KEY, UNLOCK THE GATE, REACH THE PORTAL" : MsgT=T+4
1030   AUDIO STOP : FootDist=0 : Foot=0 : LockUntil=0 : CALL syncMusic
1040 SUBEND
1050 ' Maze layout: nine rooms, loops, pillars and a sealed exit room
1060 DEF SUB loadMaze
1070   LOCAL Y, X, I, A$
1080   RESTORE 1260
1090   FOR Y=0 TO N-1
1100     READ Rows$(Y)
1110     FOR X=0 TO N-1
1120       A$=MID$(Rows$(Y),X+1,1) : W(Y,X)=0
1130       IF A$="#" THEN
1140         W(Y,X)=1 : IF (X*7+Y*3) MOD 11<3 THEN W(Y,X)=2
1150       ENDIF
1160       IF A$="D" THEN W(Y,X)=3
1170       IF A$="K" THEN Ox(12)=X+0.5:Oy(12)=Y+0.5
1180     NEXT X
1190   NEXT Y
1200   RESTORE 1340
1210   FOR I=0 TO Nt-1 : READ Ox(I),Oy(I),Wnx(I),Wny(I) : Kind(I)=0 : NEXT I
1220   Kind(12)=1 : Ox(13)=17.5 : Oy(13)=16.5 : Kind(13)=2
1240 SUBEND
1250 ' Move the single K in this map to reposition the gold key.
1260 DATA "###################","#.....##.....##...#","#.................#"
1270 DATA "#.....##.....##...#","#.....###.#####...#","##.######.######.##"
1280 DATA "##.###.....#####.##","#...##..#..##.....#","#..............#..#"
1290 DATA "#...##.....##..#.K#","#...#####.###..#..#","#...#####.###.....#"
1300 DATA "##.######.#...#####","##.#####....#######","#.....##....###...#"
1310 DATA "#.............D...#","#.....##....###..E#","#.....##....###...#"
1320 DATA "###################"
1330 ' Positions of wall brackets and inward normals on the maze grid.
1340 DATA 3.5,1.04,0,1,5.96,3.5,-1,0,10.5,1.04,0,1,11.5,3.96,0,-1
1350 DATA 17.96,2.5,-1,0,1.04,9.5,1,0,7.5,6.04,0,1,17.96,8.5,-1,0
1360 DATA 16.5,11.96,0,-1,3.5,17.96,0,-1,9.5,17.96,0,-1,16.5,14.04,0,1
1370 ' Stone/moss/iron-bound oak base texels; gentle detail limits shimmer
1380 DEF SUB buildWallTextures
1390   LOCAL M,Y,X,By,Bx,Grain,Var,R,G,B
1420   FOR M=0 TO 2
1430     FOR Y=0 TO 31
1440       FOR X=0 TO 31
1450         By=Y\8 : Bx=(X+(By MOD 2)*8) MOD 16
1460         Grain=3*SIN(X*0.8+Y*0.6)+2*COS(Y*0.9-X*0.4)
1470         Var=((X+(By MOD 2)*8)\16*7+By*11) MOD 13-6
1480         R=105+Var+Grain : G=116+Var+Grain : B=124+Var+Grain
1490         IF Bx<1 OR Y MOD 8<1 THEN R=39:G=44:B=51
1500         IF Bx=1 OR Y MOD 8=1 THEN R=R+15:G=G+15:B=B+15
1510         IF M=1 THEN R=R*0.83:G=G*0.94:B=B*0.82
1520         IF M=2 THEN
1530           R=97+10*SIN(X*0.8)+Grain : G=60+5*SIN(X*0.8)+Grain : B=32+Grain
1540           IF X MOD 8=0 THEN R=44:G=29:B=20
1550           IF Y=6 OR Y=7 OR Y=24 OR Y=25 THEN R=65:G=73:B=79
1560           IF (X=3 OR X=27) AND (Y=7 OR Y=24) THEN R=190:G=156:B=88
1570         ENDIF
1580         PLOT M*32+X,Y,RGB(MIN(255,INT(R*1.72)),MIN(255,INT(G*1.54)),MIN(255,INT(B*1.48)))
1590       NEXT X
1600     NEXT Y
1610   NEXT M
1750   Atlas$=SPRITE$(0,0,95,31)
1760   CALL buildPlaneTextures
1770 SUBEND
1780 ' Tiny pixel masks: wall-mounted torch, gold key, cyan escape portal
1790 DEF SUB buildObjectArt(Masks,Palette)
1800   LOCAL Y, X, D2
1810   MAT Masks=-1
1820   Palette(0)=RGB(42,44,48) : Palette(1)=RGB(108,94,65) : Palette(2)=RGB(188,118,44)
1830   Palette(3)=RGB(248,87,19) : Palette(4)=RGB(255,161,27) : Palette(5)=RGB(255,234,127)
1840   Palette(6)=RGB(236,179,57) : Palette(7)=RGB(255,231,123) : Palette(8)=RGB(20,99,141)
1850   Palette(9)=RGB(49,205,226) : Palette(10)=RGB(191,250,236)
1860   FOR Y=1 TO 10 : FOR X=5 TO 10 : Masks(0,Y,X)=0 : IF X=5 OR Y=10 THEN Masks(0,Y,X)=1
1870   NEXT X : NEXT Y
1880   FOR Y=7 TO 16 : FOR X=7 TO 8 : Masks(0,Y,X)=1
1890   NEXT X : NEXT Y
1900   FOR Y=14 TO 17 : FOR X=3 TO 12 : Masks(0,Y,X)=2 : NEXT X : NEXT Y
1910   FOR Y=17 TO 30
1920     FOR X=1 TO 14
1930       D2=((X-7.5)/6)^2+((Y-23)/8)^2
1940       IF D2<=1 THEN
1950         Masks(0,Y,X)=3 : IF D2<0.55 THEN Masks(0,Y,X)=4:IF D2<0.2 THEN Masks(0,Y,X)=5
1960       ENDIF
1970     NEXT X
1980   NEXT Y
1990   FOR Y=10 TO 25 : FOR X=0 TO 15
2000       D2=(X-4.5)^2+(Y-20)^2 : IF D2>=8 AND D2<21 THEN Masks(1,Y,X)=7
2010       IF (Y=19 OR Y=20) AND X>=8 THEN Masks(1,Y,X)=6
2020       IF (X=11 OR X=14) AND Y>=15 AND Y<=19 THEN Masks(1,Y,X)=7
2030   NEXT X : NEXT Y : CALL buildPortalArt(Masks)
2040 SUBEND
2050 ' Repeating textures. TMESH supplies coloured light and distance fog.
2060 DEF SUB buildPlaneTextures
2070   LOCAL Y, X, Grain, Luma
2080   FOR Y=0 TO 31 : FOR X=0 TO 31
2090       Grain=3*SIN(X*0.6+Y*0.9) : Luma=93+Grain+((X\16+Y\16) MOD 2)*8
2100       IF X MOD 16=0 OR Y MOD 16=0 THEN Luma=56
2105       Luma=Luma*1.72
2110       PLOT X,Y,RGB(INT(Luma),INT(Luma*1.02),INT(Luma*1.03))
2120       Luma=65+Grain : IF (X+(Y\8 MOD 2)*8) MOD 16=0 OR Y MOD 8=0 THEN Luma=39
2125       Luma=Luma*1.87
2130       PLOT X+40,Y,RGB(INT(Luma*0.75),INT(Luma*0.84),INT(Luma))
2140   NEXT X : NEXT Y
2150   Floor$=SPRITE$(0,0,31,31) : Ceil$=SPRITE$(40,0,71,31)
2160 SUBEND
2170 DEF SUB buildPortalArt(Masks)
2180   LOCAL Y, X, D2
2190   FOR Y=1 TO 30 : FOR X=0 TO 15
2200       D2=((X-7.5)/7)^2+((Y-16)/14)^2
2210       IF D2>0.75 AND D2<=1 THEN Masks(2,Y,X)=9
2220       IF D2>0.86 AND D2<0.95 THEN Masks(2,Y,X)=10
2230       IF D2<=0.75 THEN Masks(2,Y,X)=8
2240       IF Y<12 AND D2<0.75 AND Y MOD 3=0 THEN Masks(2,Y,X)=10
2250   NEXT X : NEXT Y
2260 SUBEND
2860 ' Reveal the same grid cells as the original rays. Skip adjacent columns
2862 ' until a ray meets the rightmost corner of an edge we just crossed.
2870 DEF SUB markSeen
2880   LOCAL C, Camera, Rx, Ry, Gx, Gy, DelX, DelY
2890   LOCAL Sx, Sy, Sdx, Sdy, Dstep, NextEdge, CornerX, CornerY, Depth, RayLimit
2900   C=0
2920   WHILE C<Cols
2930     Camera=2*(C+0.5)/Cols-1 : Rx=Dx+Plx*Camera : Ry=Dy+Ply*Camera
2940     Gx=INT(Px) : Gy=INT(Py) : DelX=1E+30 : DelY=1E+30
2950     IF ABS(Rx)>1E-12 THEN DelX=ABS(1/Rx)
2960     IF ABS(Ry)>1E-12 THEN DelY=ABS(1/Ry)
2970     Sx=1 : Sy=1 : Sdx=(Gx+1-Px)*DelX : Sdy=(Gy+1-Py)*DelY
2980     IF Rx<0 THEN Sx=-1:Sdx=(Px-Gx)*DelX
2990     IF Ry<0 THEN Sy=-1:Sdy=(Py-Gy)*DelY
3000     RayLimit=Plane
3001     IF ABS(Plx)>1E-12 THEN NextEdge=-Dx/Plx : IF NextEdge>=Camera THEN RayLimit=MIN(RayLimit,NextEdge*Plane)
3002     IF ABS(Ply)>1E-12 THEN NextEdge=-Dy/Ply : IF NextEdge>=Camera THEN RayLimit=MIN(RayLimit,NextEdge*Plane)
3010     FOR Dstep=1 TO N*2
3020       IF Sdx<Sdy THEN
3021         CornerX=Gx+.5+.5*Sx-Px : CornerY=Gy+.5+.5*Sx-Py
3022         Sdx=Sdx+DelX : Gx=Gx+Sx
3023       ELSE
3024         CornerX=Gx+.5-.5*Sy-Px : CornerY=Gy+.5+.5*Sy-Py
3025         Sdy=Sdy+DelY : Gy=Gy+Sy
3026       ENDIF
3030       Depth=CornerX*Dx+CornerY*Dy
3035       IF Depth>0 THEN RayLimit=MIN(RayLimit,(CornerY*Dx-CornerX*Dy)/Depth)
3040       Seen(Gy,Gx)=1
3050       IF W(Gy,Gx)>0 THEN EXIT FOR
3060     NEXT Dstep
3210     C=MAX(C+1,INT((1+RayLimit/Plane)*Cols*.5+.4999999))
3230   WEND
3240 SUBEND
3250 ' Trace the segment from the player to a flame through the current maze.
3260 ' Ranks are seven cells apart: each light reaches six, plus .9 for BLEND.
3270 DEF FNShadowRank(World,Rx,Ry,Dist)
3280   LOCAL Gx,Gy,Sx,Sy,StepX,StepY,ToX,ToY,Depth
3290   FNShadowRank=Dist+14
3300   Gx=INT(Px) : Gy=INT(Py) : Sx=SGN(Rx) : Sy=SGN(Ry)
3310   StepX=1E30 : StepY=1E30
3320   IF Rx<>0 THEN StepX=ABS(1/Rx)
3330   IF Ry<>0 THEN StepY=ABS(1/Ry)
3340   ToX=(.5+Sx*(Gx+.5-Px))*StepX : ToY=(.5+Sy*(Gy+.5-Py))*StepY
3350   WHILE MIN(ToX,ToY)<1
3360     IF ToX<ToY THEN Gx=Gx+Sx : ToX=ToX+StepX ELSE Gy=Gy+Sy : ToY=ToY+StepY
3370     IF World(Gy,Gx)<>0 THEN EXIT FN
3380   WEND
3390   ' An unobstructed torch outside the view may still cast a shadow in it.
3400   FNShadowRank=Dist+7
3410   Depth=Rx*Dx+Ry*Dy
3420   IF Depth<.1 OR ABS(Ry*Dx-Rx*Dy)>Depth*Plane THEN EXIT FN
3430   IF Depth*(ViewTop-Hor)<Proj*(LampY-.5) THEN EXIT FN
3440   FNShadowRank=Dist
3450 FNEND
4060 ' Explored minimap; unseen rooms stay hidden until rays visit them
4070 DEF SUB drawMinimap
4080   LOCAL Y, X, Mc, Ax, Ay, MapX, MapY, Cell
4090   Cell=6*UiScale : MapX=CanvasW-125*UiScale : MapY=ViewTop-8*UiScale
4100   FRECTANGLE MapX-7*UiScale,MapY-122*UiScale,CanvasW-5*UiScale,ViewTop-3*UiScale,RGB(7,14,20) : RECTANGLE MapX-7*UiScale,MapY-122*UiScale,CanvasW-5*UiScale,ViewTop-3*UiScale,RGB(105,127,120)
4110   FOR Y=0 TO N-1 : FOR X=0 TO N-1
4120       IF Seen(Y,X) THEN
4130         Mc=RGB(46,56,57) : IF W(Y,X)>0 THEN Mc=RGB(116,126,124)
4140         IF W(Y,X)=3 THEN Mc=RGB(155,101,42)
4150       FRECTANGLE MapX+X*Cell,MapY-Y*Cell,MapX+X*Cell+4*UiScale,MapY-Y*Cell-4*UiScale,Mc
4160       ENDIF
4170   NEXT X : NEXT Y
4180   IF Have=0 AND Seen(INT(Oy(12)),INT(Ox(12))) THEN FCIRCLE MapX+Ox(12)*Cell,MapY+UiScale-Oy(12)*Cell,2*UiScale,Pal(7)
4190   IF Seen(16,17) THEN FCIRCLE MapX+3*UiScale+17*Cell,MapY-2*UiScale-16*Cell,2*UiScale,Pal(9)
4200   Ax=MapX+Px*Cell : Ay=MapY+UiScale-Py*Cell : FCIRCLE Ax,Ay,2*UiScale,RGB(244,225,155)
4210   DRAW Ax,Ay,Ax+Dx*Cell,Ay-Dy*Cell,RGB(244,225,155)
4220 SUBEND
4230 ' Opaque brass, alpha glass and flame glow; the handle stays open
4240 DEF SUB drawLantern
4250   LOCAL Lx, Ly, Fh
4255   ' Scale the brass and glow uniformly; this never stretches the 3D world.
4256   SCALE 0,(CanvasW-1)/UiScale,0,(CanvasH-1)/UiScale
4260   Lx=CanvasW/UiScale-92+SIN(Pace)*2 : Ly=ViewBottom/UiScale+2+COS(Pace)*3
4270   FRECTANGLE Lx+5,Ly+10,Lx+38,Ly+60,RGB(85,139,144) ALPHA 0.18
4280   CIRCLE Lx+22,Ly+81,11,RGB(152,112,51) : CIRCLE Lx+22,Ly+81,10,RGB(213,163,75)
4290   FRECTANGLE Lx,Ly,Lx+43,Ly+9,RGB(182,134,60) : FRECTANGLE Lx,Ly+60,Lx+43,Ly+68,RGB(182,134,60)
4300   FRECTANGLE Lx,Ly+10,Lx+4,Ly+59,RGB(182,134,60) : FRECTANGLE Lx+39,Ly+10,Lx+43,Ly+59,RGB(182,134,60)
4310   FCIRCLE Lx+22,Ly+27,10,RGB(255,161,46),1.7 ALPHA 0.2
4320   Fh=45+SIN(T*11)*1.3 : FTRIANGLE Lx+13,Ly+23,Lx+31,Ly+23,Lx+22+SIN(T*7)*2,Ly+Fh,RGB(248,145,33) ALPHA 0.9
4330   FTRIANGLE Lx+18,Ly+23,Lx+26,Ly+23,Lx+22,Ly+36,RGB(255,234,150)
4340   FRECTANGLE Lx+20,Ly+9,Lx+24,Ly+18,RGB(198,158,89)
4350   FRECTANGLE Lx+3,Ly+4,Lx+40,Ly+8,RGB(240,190,103)
4360   FRECTANGLE Lx-4,Ly+61,Lx+47,Ly+67,RGB(213,163,75)
4370   FRECTANGLE Lx+18,Ly+10,Lx+20,Ly+59,RGB(181,138,61)
4375   SCALE 0,CanvasW-1,0,CanvasH-1
4380 SUBEND
4390 ' HUD and the win overlay are deliberately drawn after the world
4400 DEF SUB drawHud
4410   LOCAL Ks$, SyncText$, As$, Info$, LightText$
4420   FRECTANGLE 0,0,CanvasW-1,35,RGB(10,17,23) : FRECTANGLE 0,CanvasH-40,CanvasW-1,CanvasH-1,RGB(10,17,23)
4430   DRAW 0,35,CanvasW-1,35,RGB(124,105,63) : DRAW 0,CanvasH-40,CanvasW-1,CanvasH-40,RGB(124,105,63)
4450   SMALLFONT TRANSPARENT : INK RGB(233,214,173)
4460   Ks$="--" : IF Have THEN Ks$="GOLD"
4470   SyncText$="OFF" : IF SyncEnabled THEN SyncText$="ON"
4480   As$="OFF" : IF Music AND Won=0 THEN As$="ON"
4490   IF Muted THEN As$="MUTE"
4500   LOCATE 2,0 : GPRINT "AVL DUNGEON  ";CanvasW;"x";CanvasH;"  KEY:";Ks$
4502   LOCATE CanvasW\8-22,0 : GPRINT "1 BILINEAR  2 MIPMAP"
4505   LightText$="FLAT" : IF Lighting=1 THEN LightText$="COLOR"
4506   IF Lighting=2 THEN LightText$="SHADOWS"
4507   IF Lighting=3 THEN LightText$="LIVE"
4508   IF Lighting>=2 THEN LightText$=LightText$+" "+TRIM$(STR$(MapScale*100))+"%"
4509   Info$="--" : IF Fps>0 THEN Info$=TRIM$(STR$(INT(Fps+.5)))
4510   Info$=Info$+" FPS  VSYNC:"+SyncText$+"  L:"+LightText$+"  AUDIO:"+As$ : INK RGB(143,174,182) : LOCATE 2,1 : GPRINT Info$
4512   CALL filterStatus(CanvasW-136,BilinearOn)
4514   CALL filterStatus(CanvasW-48,MipmapOn)
4520   IF T<MsgT THEN MOVE 16,55:LABEL LEFT$(Msg$,CanvasW\8-4)
4530   MOVE 16,31 : LABEL "W/S WALK  ARROWS TURN/WALK  A/D STRAFE  SPACE RUN  E GATE  B MUSIC"
4540   MOVE 16,15 : LABEL "M MAP  L LIGHT  Q SIZE  F VSYNC  R RESET  V RES  U FULL  J WIN  N MUTE  ESC"
4550   IF Won=0 THEN EXIT SUB
4560   FRECTANGLE CanvasW/2-205,CanvasH/2-55,CanvasW/2+205,CanvasH/2+55,RGB(10,22,29) : RECTANGLE CanvasW/2-205,CanvasH/2-55,CanvasW/2+205,CanvasH/2+55,Pal(9)
4570   BIGFONT TRANSPARENT : INK Pal(10) : LOCATE CanvasW/32-6,CanvasH/32-1 : GPRINT "YOU ESCAPED!"
4580   SMALLFONT TRANSPARENT : INK RGB(232,208,147) : LOCATE CanvasW/16-13,CanvasH/32+1 : GPRINT "R - RETURN TO THE DUNGEON"
4590 SUBEND
4592 DEF SUB filterStatus(CenterX,Enabled)
4593   IF Enabled THEN
4594     MOVE CenterX-8,CanvasH-17 : LABEL "ON",RGB(255,201,101)
4595   ELSE
4596     MOVE CenterX-12,CanvasH-17 : LABEL "OFF"
4597   ENDIF
4598 SUBEND
4600 ' Original PCM assets, loaded once; channel 1 music, 2 steps, 3-5 events
4610 DEF SUB loadAudio
4620   AUDIO ON : Music=1 : Muted=0
4630   AUDIO LOAD 1,"assets/audio/dungeon/lantern-path-loop.wav"
4640   AUDIO LOAD 2,"assets/audio/dungeon/step-stone-a.wav"
4650   AUDIO LOAD 3,"assets/audio/dungeon/step-stone-b.wav"
4660   AUDIO LOAD 4,"assets/audio/dungeon/key-chime.wav"
4670   AUDIO LOAD 5,"assets/audio/dungeon/gate-open.wav"
4680   AUDIO LOAD 6,"assets/audio/dungeon/victory-fanfare.wav"
4690   AUDIO LOAD 7,"assets/audio/dungeon/gate-locked.wav"
4700 SUBEND
4710 ' Distance-driven alternating footsteps; pressing against a wall is silent
4720 DEF SUB updateFootsteps
4730   IF Won OR Moved<0.000001 THEN EXIT SUB
4740   FootDist=FootDist+Moved
4750   IF FootDist<0.62 THEN EXIT SUB
4760   FootDist=FootDist-0.62 : Foot=1-Foot
4770   IF Muted THEN EXIT SUB
4780   AUDIO PLAY 2,2+Foot,0,0.4,(Foot*2-1)*0.1,1+Running*0.08
4790 SUBEND
4800 ' Audio preferences survive R; re-enabling output starts a fresh music loop
4810 DEF SUB handleAudioKeys
4820   IF K$="B" THEN Music=1-Music:CALL syncMusic
4830   IF K$="N" THEN Muted=1-Muted:CALL syncOutput
4840 SUBEND
4850 DEF SUB syncMusic
4860   IF Music=0 THEN AUDIO STOP 1:EXIT SUB
4870   IF Muted=0 AND Won=0 THEN AUDIO PLAY 1,1,1,0.7
4880 SUBEND
4890 DEF SUB syncOutput
4900   IF Muted THEN AUDIO OFF:EXIT SUB
4910   AUDIO ON : CALL syncMusic
4920 SUBEND
4930 DEF SUB playKey
4940   IF Muted=0 THEN AUDIO PLAY 3,4,0,0.85
4950 SUBEND
4960 DEF SUB playGate
4970   IF Muted=0 THEN AUDIO PLAY 4,5,0,0.85
4980 SUBEND
4990 DEF SUB playVictory
5000   AUDIO STOP 1 : AUDIO STOP 2
5010   IF Muted=0 THEN AUDIO PLAY 5,6,0,0.85
5020 SUBEND
5030 ' The stuck latch shares the gate channel; key repeat cannot stutter it.
5040 DEF SUB playLatch
5050   IF Muted OR T<LockUntil THEN EXIT SUB
5060   AUDIO PLAY 4,7,0,0.85 : LockUntil=T+0.5
5070 SUBEND
5300 ' X and Z on the map, Y up. Share vertices between adjacent floor tiles.
5310 DEF SUB buildPlanes
5320   LOCAL X,Y,I,J,K,Stride,Count,U,V
5330   Stride=N*Detail+1
5340   REDIM FloorV(Stride*Stride-1,5),CeilV(Stride*Stride-1,5)
5350   FOR Y=0 TO Stride-1 : FOR X=0 TO Stride-1
5360     I=Y*Stride+X
5370     FloorV(I,0)=X/Detail : FloorV(I,2)=Y/Detail : FloorV(I,4)=1
5380     CeilV(I,0)=X/Detail : CeilV(I,1)=1 : CeilV(I,2)=Y/Detail : CeilV(I,4)=-1
5390   NEXT X : NEXT Y
5400   ' Include the ground under the gate, ready for when it opens.
5410   Count=0
5420   FOR Y=0 TO N-1 : FOR X=0 TO N-1
5430     IF W(Y,X)=0 OR W(Y,X)=3 THEN Count=Count+Detail*Detail
5440   NEXT X : NEXT Y
5450   REDIM PlaneF(Count-1,3),PlaneUV(Count-1,3,1)
5460   J=0
5470   FOR Y=0 TO Stride-2 : FOR X=0 TO Stride-2
5480     I=W(Y\Detail,X\Detail)
5490     IF I=0 OR I=3 THEN
5500       I=Y*Stride+X
5510       PlaneF(J,0)=I : PlaneF(J,1)=I+1 : PlaneF(J,2)=I+Stride+1 : PlaneF(J,3)=I+Stride
5520       FOR K=0 TO 3
5530         U=X+ABS(K=1 OR K=2) : V=Y+ABS(K>=2)
5540         PlaneUV(J,K,0)=U*32/Detail : PlaneUV(J,K,1)=V*32/Detail
5550       NEXT K
5560       J=J+1
5570     ENDIF
5580   NEXT X : NEXT Y
5590 SUBEND
5600 ' Only wall faces bordering an open cell can be seen. Split each into a
5610 ' small grid so the torch light varies smoothly across the stone.
5620 DEF SUB buildWalls
5630   LOCAL X,Y,S,Nx,Ny,I,J,K,A,B,U,V,Tile,Count,Stride,First,Face
5640   Count=0 : Stride=Detail+1
5650   FOR Y=1 TO N-2 : FOR X=1 TO N-2
5660     IF W(Y,X)=0 THEN Count=Count+ABS(W(Y-1,X)>0)+ABS(W(Y+1,X)>0)+ABS(W(Y,X-1)>0)+ABS(W(Y,X+1)>0)
5670   NEXT X : NEXT Y
5680   REDIM WallV(Count*Stride^2-1,5),WallF(Count*Detail^2-1,3),WallUV(Count*Detail^2-1,3,1)
5685   REDIM CasterF(Count-1,3),CasterRGB(Count-1,2),CasterV(Count*4-1,2)
5690   I=0 : J=0 : Face=0
5700   FOR Y=1 TO N-2 : FOR X=1 TO N-2
5710     IF W(Y,X)<>0 THEN CONTINUE
5720     FOR S=0 TO 3
5730       Nx=ABS(S=0)-ABS(S=1) : Ny=ABS(S=2)-ABS(S=3)
5740       Tile=W(Y-Ny,X-Nx)-1 : IF Tile<0 THEN CONTINUE
5750       First=I
5760       FOR B=0 TO Detail : FOR A=0 TO Detail
5770         U=A/Detail-.5
5780         WallV(I,0)=X+.5-.5*Nx-U*Ny : WallV(I,1)=B/Detail : WallV(I,2)=Y+.5-.5*Ny+U*Nx
5790         WallV(I,3)=Nx : WallV(I,5)=Ny : I=I+1
5800       NEXT A : NEXT B
5801       ' Shadow maps only need the four corners of each wall.
5802       FOR K=0 TO 3
5803         U=First+Detail*(ABS(K>=2)+Stride*ABS(K=1 OR K=2))
5804         V=Face*4+K : CasterF(Face,K)=V
5805         CasterV(V,0)=WallV(U,0) : CasterV(V,1)=WallV(U,1) : CasterV(V,2)=WallV(U,2)
5806       NEXT K : Face=Face+1
5810       FOR B=0 TO Detail-1 : FOR A=0 TO Detail-1
5820         FOR K=0 TO 3
5830           U=A+ABS(K>=2) : V=B+ABS(K=1 OR K=2)
5840           WallF(J,K)=First+V*Stride+U
5850           WallUV(J,K,0)=Tile*32+U*31.9999/Detail : WallUV(J,K,1)=V*31.9999/Detail
5860         NEXT K
5870         J=J+1
5880       NEXT A : NEXT B
5890     NEXT S
5900   NEXT X : NEXT Y
5910   MAT MapLamp=-1
5920 SUBEND
6000 ' A curved iron band and three uprights in front of each flame.
6010 DEF SUB buildSconces
6020   LOCAL I,J,K,Side,A,Elevation,H,U,Angle,Cx,Cy,R,Shade
6030   J=0
6040   FOR I=0 TO Nt-1
6050     LampX(I)=Ox(I)+.08*Wnx(I) : LampZ(I)=Oy(I)+.08*Wny(I)
6060     Tint(I)=RGB(255,85,11) : IF I MOD 2=0 THEN Tint(I)=RGB(12,82,255)
6070     FOR Side=0 TO 6
6080       FOR K=0 TO 3
6090         U=ABS(K=1 OR K=2) : H=ABS(K>=2)
6100         IF Side<4 THEN
6110           Angle=(Side+U-2)*PI/4 : Elevation=.563+.065*H
6120         ELSE
6130           Angle=(Side-5)*PI/4+(U-.5)*.084 : Elevation=.614+(.18-.095*ABS(Side=5))*H
6140         ENDIF
6145         R=.118 : IF Side<4 AND H=0 THEN R=.047
6150         Cx=R*COS(Angle) : Cy=R*SIN(Angle) : A=4*J+K
6160         IronV(A,0)=LampX(I)+Cx*Wnx(I)-Cy*Wny(I) : IronV(A,1)=Elevation
6170         IronV(A,2)=LampZ(I)+Cx*Wny(I)+Cy*Wnx(I) : IronF(J,K)=A
6180       NEXT K
6185       Shade=0 : IF Side=0 OR Side=3 THEN Shade=17
6190       IronC(J,0)=58+Shade : IronC(J,1)=44+Shade : IronC(J,2)=35+Shade : J=J+1
6200     NEXT Side
6210   NEXT I
6220 SUBEND
6250 ' 0 = uniform light, 1 = coloured lights, 2 = cached shadows, 3 = moving shadows.
6260 ' Fade to zero as a torch ties with the first candidate without a map.
6270 DEF FNShadowBlend(Gap)
6280   LOCAL U
6285   U=MIN(1,Gap/.9) : FNShadowBlend=.88*U*U*(3-2*U)
6290 FNEND
6300 ' Keep the four best torches. The next one sets the fade for BLEND.
6310 DEF SUB chooseLights
6320   LOCAL I,J,Rx,Ry,D2,Score,Slot,FreeSlot
6330   MAT RankScore=1E6 : MAT RankLamp=-1
6331   ' Fade distant lamps out gradually, reaching zero six cells away.
6335   ' In LIVE mode the light source rises and falls with the flame.
6340   FOR I=0 TO Nt-1
6342     Flame(I)=.088*SIN(T*10+I*2.7)+.05*SIN(T*17+I)
6344     LightY(I)=LampY : IF Lighting=3 THEN LightY(I)=LampY+.062*Flame(I)
6350     Rx=LampX(I)-Px : Ry=LampZ(I)-Py : D2=Rx*Rx+Ry*Ry
6360     Fade(I)=MAX(0,MIN(1,(36-D2)/15))
6362     IF Lighting<2 OR Fade(I)=0 THEN CONTINUE
6366     Score=FNShadowRank(W,Rx,Ry,SQR(D2))
6370     IF Score>=RankScore(MaxMaps+1) THEN CONTINUE
6372     J=MaxMaps+1
6374     WHILE J>1 AND Score<RankScore(J-1)
6376       RankScore(J)=RankScore(J-1) : RankLamp(J)=RankLamp(J-1) : J=J-1
6378     WEND
6380     RankLamp(J)=I : RankScore(J)=Score
6385   NEXT I
6390   IF Lighting<2 THEN EXIT SUB
6392   ' Keep the same map for each torch while its priority changes.
6394   MAT Wanted=0 : MAT LightSlot=0
6396   FOR Slot=1 TO MaxMaps
6398     I=MapLamp(Slot) : IF I>=0 THEN LightSlot(I)=Slot
6400   NEXT Slot
6402   FOR J=1 TO MaxMaps
6404     I=RankLamp(J) : IF I<0 THEN EXIT FOR
6406     Slot=LightSlot(I) : IF Slot THEN Wanted(Slot)=J
6408   NEXT J
6409   ' Assign newcomers to the remaining slots.
6410   FreeSlot=1
6412   FOR J=1 TO MaxMaps
6414     I=RankLamp(J) : IF I<0 THEN EXIT FOR
6416     IF LightSlot(I) THEN CONTINUE
6418     WHILE Wanted(FreeSlot)>0 : FreeSlot=FreeSlot+1 : WEND
6420     Wanted(FreeSlot)=J
6422   NEXT J
6423   ' RankLamp(0) is -1 for unused slots. A fading torch keeps its slot until dark.
6424   MAT LightSlot=0
6430   FOR Slot=1 TO MaxMaps
6432     J=Wanted(Slot)
6434     CALL updateShadow(RankLamp(J),Slot,FNShadowBlend(RankScore(MaxMaps+1)-RankScore(J)))
6436     I=MapLamp(Slot) : IF I>=0 THEN LightSlot(I)=Slot
6440   NEXT Slot
6460 SUBEND
6470 ' The walls, gate and ironwork can block a flame. Its sprite cannot.
6480 DEF SUB bakeMap(I,Slot)
6490   MESHLIGHT 0,0,0,1,0,0
6500   MESHCAMERA LampX(I),LightY(I),LampZ(I),LampX(I)+Wnx(I),LightY(I)-.15,LampZ(I)+Wny(I),CanvasW*.15,.024,12
6510   MESHSHADOW SCALE MapScale
6520   IF MapScale<=.5 THEN MAT D(MapX0:MapX1,MapY0:MapY1)=EmptyMap ELSE MAT D=0
6530   FMESH D,CasterV,CasterF,CasterRGB SCENE
6540   FMESH D,IronV,IronF,IronC SCENE
6550   MESHSHADOW MAP D,Slot : MapLamp(Slot)=I
6560 SUBEND
6570 ' The lantern follows the player. A change in the power of a fixed light
6580 ' needs no new map. A change in its position does.
6590 DEF SUB lightRoom
6600   LOCAL I,Power,Slot
6610   IF Lighting=0 THEN MESHLIGHT 0,0,0,.42,0,0 : EXIT SUB
6620   CALL chooseLights
6630   MESHLIGHT Px,.41+.018*SIN(Pace),Py,.19,.98,2.4,.74,RGB(255,190,103)
6640   FOR I=0 TO Nt-1
6650     IF Fade(I)<=0 THEN CONTINUE
6670     Power=3.72*(1+Flame(I))*Fade(I)
6680     MESHLIGHT ADD LampX(I),LightY(I),LampZ(I),Power,1.38,Tint(I)
6690     Slot=LightSlot(I)
6700     IF Lighting>=2 AND Slot>0 AND ShadowStrength(Slot)>0 THEN MESHSHADOW USE Slot,ShadowStrength(Slot)
6710   NEXT I
6720   Power=MAX(0,MIN(1,(25-(Px-Ox(13))^2-(Py-Oy(13))^2)/9))
6725   IF Power>0 THEN MESHLIGHT ADD Ox(13),.5,Oy(13),Power*(2.6+.3*SIN(T*4)),3,RGB(12,173,255)
6730 SUBEND
6770 ' Camera Y is height. The maze coordinates Px,Py become world X,Z.
6800 DEF SUB drawWorld
6810   LOCAL DeltaH
6820   MESHPOSE 0,0,0,0,0,0
6830   CALL lightRoom
6840   DeltaH=Hor-CanvasH/2 : SCALE 0,CanvasW-1,-DeltaH,CanvasH-1-DeltaH
6850   MESHCAMERA Px,.5,Py,Px+Dx,.5,Py+Dy,Proj,.1
6860   CLG OFFSCREEN : MAT D=0
6870   MESHFOG RGB(7,11,22),1.85,15
6880   TMESH Atlas$,D,WallV,WallF,WallUV SCENE
6890   TMESH Floor$,D,FloorV,PlaneF,PlaneUV SCENE
6900   TMESH Ceil$,D,CeilV,PlaneF,PlaneUV SCENE
6910   ' Keep the flame, key and portal visible even in the dark.
6915   MESHLIGHT 0,0,0,1,0,0
6920   FMESH D,IronV,IronF,IronC SCENE
6930   CALL meshObjects
6940   MESHFOG OFF : SCALE 0,CanvasW-1,0,CanvasH-1
6950   CALL markSeen
6960 SUBEND
6990 ' One RGBA texture holds the amber flame, key, portal and blue flame.
7000 DEF SUB initObjects
7010   LOCAL Sk,I,J,X,Y,K,BaseU,C
7020   Props$="64x32@RGBA:"
7025   ' The fourth panel reuses the torch silhouette with a blue palette.
7030   FOR Y=31 TO 0 STEP -1 : FOR Sk=0 TO 3 : FOR X=0 TO 15
7040     K=Art(Sk MOD 3,Y,X)
7050     IF K<0 THEN
7051       Props$=Props$+"00000000"
7052     ELSE
7053       C=Pal(K)
7054       IF Sk=3 AND K=3 THEN C=RGB(32,78,246)
7055       IF Sk=3 AND K=4 THEN C=RGB(67,196,255)
7056       IF Sk=3 AND K=5 THEN C=RGB(218,248,255)
7057       Props$=Props$+HEX$(C,6)+"FF"
7058     ENDIF
7060   NEXT X : NEXT Sk : NEXT Y
7070   FOR I=0 TO No-1
7080     BaseU=Kind(I)*16
7085     IF I<Nt AND I MOD 2=0 THEN BaseU=48
7090     FOR J=0 TO 3
7100       ObjF(I,J)=I*4+J : ObjUV(I,J,0)=BaseU+ABS(J=1 OR J=2)*15.99999 : ObjUV(I,J,1)=ABS(J>=2)*31.99999
7110     NEXT J
7120   NEXT I
7130 SUBEND
7140 DEF SUB meshObjects
7150   LOCAL I,J,Sk,Bottom,H,Wu,Vx,Vy,Cx,Cy
7160   FOR I=0 TO No-1
7170     Sk=Kind(I) : J=4*I : Cx=Ox(I) : Cy=Oy(I)
7180     IF Sk=0 THEN
7190       Vx=-Wny(I)*.12 : Vy=Wnx(I)*.12 : Bottom=.4 : H=.52*(1+.30*Flame(I))
7192       IF Lighting=0 THEN H=.52
7200     ELSE
7210       IF Sk=1 THEN Wu=.23*(1-Have) : H=.46 : Bottom=.25+.035*SIN(T*3) ELSE Wu=.375 : H=.91 : Bottom=.02
7220       Vx=-Dy*Wu : Vy=Dx*Wu
7230     ENDIF
7240     ObjV(J,0)=Cx-Vx : ObjV(J,1)=Bottom : ObjV(J,2)=Cy-Vy
7250     ObjV(J+1,0)=Cx+Vx : ObjV(J+1,1)=Bottom : ObjV(J+1,2)=Cy+Vy
7255     IF Sk=0 THEN Cx=Ox(I)+.11*Wnx(I) : Cy=Oy(I)+.11*Wny(I)
7260     ObjV(J+2,0)=Cx+Vx : ObjV(J+2,1)=Bottom+H : ObjV(J+2,2)=Cy+Vy
7270     ObjV(J+3,0)=Cx-Vx : ObjV(J+3,1)=Bottom+H : ObjV(J+3,2)=Cy-Vy
7280   NEXT I
7290   TMESH Props$,D,ObjV,ObjF,ObjUV SCENE
7300 SUBEND
7310 ' At a corner or screen edge, fade out the old shadow before reusing its map.
7320 DEF SUB updateShadow(I,Slot,Strength)
7330   LOCAL Previous,Change
7340   Previous=MapLamp(Slot)
7350   IF I<0 THEN MapLamp(Slot)=-1 : ShadowStrength(Slot)=0 : EXIT SUB
7360   IF Previous>=0 THEN
7370     IF I<>Previous AND ShadowStrength(Slot)>0 THEN I=Previous : Strength=0
7380     Change=8.8*Dt
7390     Strength=MAX(ShadowStrength(Slot)-Change,MIN(ShadowStrength(Slot)+Change,Strength))
7400   ENDIF
7410   ShadowStrength(Slot)=Strength
7420   IF I<>Previous OR Lighting=3 THEN CALL bakeMap(I,Slot)
7430 SUBEND
7440 ' For small maps, clear only the central rectangle used by MESHSHADOW SCALE.
7450 DEF SUB shadowRect
7460   LOCAL Mw,Mh
7465   IF MapScale>.5 THEN EXIT SUB
7470   Mw=ROUND(CanvasW*MapScale) : Mh=ROUND(CanvasH*MapScale)
7480   MapX0=INT((CanvasW-Mw)/2) : MapY0=INT((CanvasH-Mh)/2)
7490   MapX1=MapX0+Mw-1 : MapY1=MapY0+Mh-1 : REDIM EmptyMap(Mw-1,Mh-1)
7500 SUBEND
21000 ' MODE replaces only display state; maze, player, textures and audio survive.
21010 DEF SUB configureDisplay
21020   CanvasW=WIDTH : CanvasH=HEIGHT : UiScale=(CanvasH-1)/479
21030   Proj=(320/0.66)*(CanvasH/480) : Plane=CanvasW/(2*Proj) : ViewBottom=36 : ViewTop=CanvasH-40
21040   Cols=CanvasW : DIM D(CanvasW-1,CanvasH-1) : MAT D=0
21045   MESHSHADOW OFF : MAT MapLamp=-1
21046   CALL shadowRect
21050   RAD : PAPER 0 : SMALLFONT TRANSPARENT : MOUSE OFF : SCALE 0,CanvasW-1,0,CanvasH-1
21055   IF SyncEnabled THEN SCREEN SYNC ON ELSE SCREEN SYNC OFF
21060   Last=TIME : TLast=Last : Count=0 : Dt=0
21070 SUBEND
21080 DEF SUB nextResolution
21090   IF ScreenMode=640 THEN ScreenMode=960 ELSE IF ScreenMode=960 THEN ScreenMode=1280 ELSE ScreenMode=640
21100   MODE ScreenMode,ScreenMode*9/16 : CALL configureDisplay
21110 SUBEND
21120 ' Explicit presentation keys remain correct after Alt+Enter changes state.
21130 DEF SUB displayInput
21140   IF K$="U" THEN SCREEN FULL ON
21150   IF K$="J" THEN SCREEN FULL OFF
21160   IF K$<>"1" AND K$<>"2" THEN EXIT SUB
21165   IF K$="1" THEN
21170     BilinearOn=1-BilinearOn
21175     IF BilinearOn THEN SCREEN BILINEAR ON ELSE SCREEN BILINEAR OFF
21180   ELSE
21185     MipmapOn=1-MipmapOn
21190     IF MipmapOn THEN SCREEN MIPMAP ON ELSE SCREEN MIPMAP OFF
21195   ENDIF
21200   Fps=0 : Count=0 : TLast=TIME
21210 SUBEND
