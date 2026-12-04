100 REM AXIAL X-RAY TOMOGRAPHY - Scan a capsule at many heights.
110 REM Each column of Projection is one axial slice. The sinogram shows the selected slice.
120 REM The same scan supplies the axial pictures and the reconstructed 3D volume.
130 SCREEN : MODE 960,540 : MAT BASE 0 : RAD
140 Grid=65 : Last=Grid-1 : Pixels=Grid*Grid : Views=112 : Bins=99 : Parts=10
150 Span=1.45 : Ds=2*Span/(Bins-1) : Half=Grid/2 : Raster=176
160 LeftX=44 : VolX=300 : SliceX=692 : Side=224 : SliceY=198 : VolY=62 : VolSide=360
165 ScanX=LeftX+Side/2 : ScanY=SliceY+Side/2 : Radius=Side/2-9
170 DIM Shape(Parts-1,5),TiltCos(Parts-1),TiltSin(Parts-1),Coord(Last)
180 DIM Centre(Parts-1),Extent(Parts-1),Strength(Parts-1),AxialTerm(Parts-1,Last)
190 DIM Ramp(Bins-1,Bins-1),Kernel(Bins-1),Projection(Bins-1,Last)
200 DIM BackProject(Pixels-1,Bins-1),Voxel(Pixels-1,Last),PlainVoxel(Pixels-1,Last)
205 DIM Surface(Pixels-1,Last),SinoData(Views*Bins-1,Last)
206 DIM SliceColor(255),RayColor(255),Stack$(2)
207 DEF FNRadius2(E,DX,DY)=((DX*TiltCos(E)+DY*TiltSin(E))/Shape(E,2))^2+((DY*TiltCos(E)-DX*TiltSin(E))/Shape(E,3))^2
210 PaperColor=RGB(13,22,32) : Panel=RGB(9,17,26) : LineColor=RGB(51,74,89)
220 TextColor=RGB(228,237,241) : Muted=RGB(150,176,189)
230 Aqua=RGB(118,228,218) : Gold=RGB(255,195,114) : FilterOn=-1
240 GOSUB Prepare : GOSUB PaintBackdrop : GOSUB ResetScan

250 WHILE 1
260   Key$=UPPER$(INKEY$)
270   IF Key$=CHR$(27) THEN SCREEN CLOSE:END
280   IF Key$="R" THEN GOSUB ResetScan
290   IF Key$=" " AND Seen<Views THEN Running=NOT Running : Dirty=-1
300   IF Key$=CHR$(30) AND Layer<Last THEN Layer=Layer+1 : VolumeDirty=Cutaway : Dirty=-1
310   IF Key$=CHR$(31) AND Layer>0 THEN Layer=Layer-1 : VolumeDirty=Cutaway : Dirty=-1
320   IF Key$=CHR$(28) AND Seen=Views AND NOT ShowSinogram THEN Yaw=Yaw-PI/18 : VolumeDirty=-1 : Dirty=-1
330   IF Key$=CHR$(29) AND Seen=Views AND NOT ShowSinogram THEN Yaw=Yaw+PI/18 : VolumeDirty=-1 : Dirty=-1
340   IF Key$="C" AND Seen=Views AND NOT ShowSinogram THEN Cutaway=NOT Cutaway : VolumeDirty=-1 : Dirty=-1
342   IF Key$="O" THEN LeftView=IIF(LeftView=1,0,1) : Dirty=-1
344   IF Key$="X" THEN LeftView=IIF(LeftView=2,0,2) : Dirty=-1
346   IF Key$="F" THEN FilterOn=NOT FilterOn : Dirty=-1
348   IF Key$="S" AND Seen=Views THEN ShowSinogram=NOT ShowSinogram : Dirty=-1
350   IF Running THEN GOSUB TakeView
360   IF Dirty THEN GOSUB DrawScene : Dirty=0
370   FRAME 30
380 WEND

400 Prepare:
410 REM The same ellipsoids as the radiograph, now measured at distinct heights.
420 FOR E=0 TO Parts-1
430   FOR I=0 TO 3 : READ Shape(E,I) : NEXT I
440   READ Tilt,Shape(E,4),Shape(E,5) : Tilt=Tilt*PI/180
450   TiltCos(E)=COS(Tilt) : TiltSin(E)=SIN(Tilt)
460 NEXT E
470 FOR I=0 TO Last : Coord(I)=(2*I+1)/Grid-1 : NEXT I
480 FOR K=0 TO Last : FOR E=0 TO Parts-1
490   AxialTerm(E,K)=1-(Coord(K)/Shape(E,5))^2
500 NEXT E : NEXT K
510 REM Sample the ramp filter at the spacing of the detector bins.
520 Kernel(0)=1/(4*Ds)
530 FOR I=1 TO Bins-1 STEP 2 : Kernel(I)=-1/(PI^2*Ds*I*I) : NEXT I
540 FOR J=0 TO Bins-1 : FOR I=0 TO Bins-1
550   Ramp(I,J)=Kernel(ABS(I-J))
560 NEXT I : NEXT J
570 SliceColor(0)=Panel : RayColor(0)=Panel
580 FOR I=1 TO 255
590   T=(I/255)^0.72 : SliceColor(I)=RGB(7+234*T,12+235*T,19+233*T)
595   RayColor(I)=RGB(9+140*T*T,17+214*T,26+199*T)
600 NEXT I
610 GOSUB PaintTopView : RETURN

650 ResetScan:
660 Seen=0 : Running=-1 : Dirty=-1 : Layer=Last\2 : Yaw=0.45 : Cutaway=-1
665 Co=1 : Si=0 : ShowSinogram=0
670 MAT Voxel=0 : MAT PlainVoxel=0
680 RETURN

700 TakeView:
710 REM One angle measures every height with the same set of parallel rays.
720 Theta=PI*Seen/Views : Co=COS(Theta) : Si=SIN(Theta)
730 FOR E=0 TO Parts-1
740   CA=Co*TiltCos(E)+Si*TiltSin(E) : SA=Si*TiltCos(E)-Co*TiltSin(E)
750   A=Shape(E,2) : B=Shape(E,3) : Extent(E)=SQR((A*CA)^2+(B*SA)^2)
760   Centre(E)=Co*Shape(E,0)+Si*Shape(E,1) : Strength(E)=2*Shape(E,4)*A*B/Extent(E)
770 NEXT E
780 FOR I=0 TO Bins-1
790   S=I*Ds-Span
800   FOR K=0 TO Last
810     Att=0
820     FOR E=0 TO Parts-1
830       T=(S-Centre(E))/Extent(E) : ChordTerm=AxialTerm(E,K)-T*T
840       IF ChordTerm>0 THEN Att=Att+Strength(E)*SQR(ChordTerm)
850     NEXT E
860     Projection(I,K)=Att : SinoData(Seen*Bins+I,K)=Att
870   NEXT K
880 NEXT I
890 MAT Filtered=Ramp*Projection
900 REM Two weights per pixel interpolate between adjacent detector bins.
910 MAT BackProject=0 : Weight=PI/Views
920 FOR Y=0 TO Last
930   Offset=(Coord(Y)*Si+Span)/Ds
940   FOR X=0 TO Last
950     P=Y*Grid+X : S=Offset+Coord(X)*Co/Ds : I=INT(S) : Mix=S-I
960     BackProject(P,I)=Weight*(1-Mix) : BackProject(P,I+1)=Weight*Mix
970   NEXT X
980 NEXT Y
990 MAT Voxel=Voxel+BackProject*Filtered
995 MAT PlainVoxel=PlainVoxel+BackProject*Projection
1000 Seen=Seen+1 : IF Seen=Views THEN Running=0 : GOSUB SmoothSurface : VolumeDirty=-1
1010 Dirty=-1 : RETURN

1100 DrawScene:
1110 SliceAt=Layer : SliceFilter=FilterOn : GOSUB CaptureSlice : Selected$=Layer$
1115 IF LeftView=1 THEN GOSUB PaintTruth
1118 ShowVolume=0 : IF Seen=Views AND NOT ShowSinogram THEN ShowVolume=-1
1120 IF NOT ShowVolume THEN GOSUB CaptureSinogram
1122 IF Seen<Views THEN GOSUB CaptureStack
1125 IF ShowVolume AND VolumeDirty THEN GOSUB RenderVolume : VolumeDirty=0
1130 SCREEN Backdrop$
1135 IF LeftView=0 THEN GOSUB DrawGantry ELSE TRECTANGLE IIF(LeftView=1,Truth$,TopRay$),LeftX,SliceY,LeftX+Side,SliceY+Side
1140 TRECTANGLE IIF(ShowVolume,Render$,Sino$),VolX,VolY,VolX+VolSide,VolY+VolSide
1150 TRECTANGLE Selected$,SliceX,SliceY,SliceX+Side,SliceY+Side
1152 RECTANGLE LeftX-1,SliceY-1,LeftX+Side,SliceY+Side,LineColor
1154 RECTANGLE VolX-1,VolY-1,VolX+VolSide,VolY+VolSide,LineColor
1156 RECTANGLE SliceX-1,SliceY-1,SliceX+Side,SliceY+Side,LineColor
1160 MOVE LeftX,448 : LABEL IIF(LeftView=0,"Parallel-ray scanner",IIF(LeftView=1,"Original axial slice","Radiograph / top view")),Aqua
1165 MOVE VolX,448 : LABEL IIF(ShowVolume,"Reconstructed volume","Sinogram / selected slice"),Aqua
1170 MOVE SliceX,448 : LABEL "Selected axial slice",Aqua
1180 MOVE SliceX,171 : LABEL "Slice "+DEC$(Layer+1,"00")+" / "+DEC$(Grid,"00")+"   z "+DEC$(Coord(Layer),"0.00"),Gold
1190 State$="Scanning" : IF NOT Running THEN State$="Paused"
1200 IF Seen=Views THEN State$=IIF(ShowVolume,IIF(Cutaway,"Cutaway","Outer surface"),"Complete")
1205 MOVE SliceX,142 : LABEL IIF(FilterOn,"Filtered backprojection","Without ramp filter"),Muted
1210 MOVE SliceX,114 : LABEL State$+"   "+DEC$(Seen,"000")+"/"+DEC$(Views,"000"),Muted
1220 IF Seen>0 THEN FRECTANGLE SliceX,88,SliceX+Side*Seen/Views,91,Aqua
1225 IF Seen<Views THEN GOSUB DrawStack
1230 RETURN

1300 CaptureSlice:
1310 FOR Y=0 TO Last : FOR X=0 TO Last
1320   P=Y*Grid+X
1325   Value=IIF(SliceFilter,Voxel(P,SliceAt),0.30*PlainVoxel(P,SliceAt))
1330   Level=INT(255*MAX(0,MIN(1,Value/0.88)))
1335   PLOT X,Y,SliceColor(Level)
1340 NEXT X : NEXT Y
1350 Layer$=SPRITE$(0,0,Last,Last) : RETURN

1400 CaptureStack:
1405 SliceFilter=-1
1410 FOR Tile=0 TO 2
1420   SliceAt=Last\2+(Tile-1)*(Grid\5) : GOSUB CaptureSlice
1430   Stack$(Tile)=Layer$
1440 NEXT Tile : RETURN

1500 DrawStack:
1505 MOVE LeftX,173 : LABEL "3 of "+DEC$(Grid,"0")+" live slices",Muted
1510 FOR Tile=0 TO 2
1520   PX=LeftX+82*Tile
1530   TRECTANGLE Stack$(Tile),PX,94,PX+60,154
1540   RECTANGLE PX-1,93,PX+60,154,LineColor
1550   MOVE PX+4,84 : LABEL DEC$(Coord(Last\2+(Tile-1)*(Grid\5)),"0.00"),Muted
1560 NEXT Tile
1570 RETURN

1600 RenderVolume:
1610 REM Orthographic rays through the voxel grid. Stop at the first occupied voxel.
1620 CYaw=COS(Yaw) : SYaw=SIN(Yaw) : CE=COS(0.61) : SE=SIN(0.61)
1630 NX=SYaw*CE : NY=-CYaw*CE : NZ=SE
1640 UX=-SYaw*SE : UY=CYaw*SE : UZ=CE
1650 LX=0.82*NX+0.47*UX-0.28*CYaw : LY=0.82*NY+0.47*UY-0.28*SYaw : LZ=0.82*NZ+0.47*UZ
1660 Radius2=(Half-0.25)^2
1670 FOR ImgY=0 TO Raster-1
1680   V=(2*ImgY+1-Raster)*Half*1.04/Raster
1690   FOR ImgX=0 TO Raster-1
1700     U=(2*ImgX+1-Raster)*Half*1.04/Raster : PixelInk=Panel
1710     Span2=Radius2-U*U-V*V
1720     IF Span2>0 THEN GOSUB TraceRay
1730     PLOT ImgX,ImgY,PixelInk
1740   NEXT ImgX
1750 NEXT ImgY
1760 Render$=SPRITE$(0,0,Raster-1,Raster-1) : RETURN

1800 TraceRay:
1810 REM Limit the ray to the scanned sphere and optionally remove layers above the cut.
1820 Chord=SQR(Span2) : Near=Chord
1830 SX=Half+U*CYaw+V*UX : SY=Half+U*SYaw+V*UY : SZ=Half+V*UZ
1840 IF Cutaway THEN Near=MIN(Near,(Layer+0.99999-SZ)/NZ)
1850 FOR Depth=Near TO -Chord STEP -0.65
1860   IX=INT(SX+NX*Depth) : IY=INT(SY+NY*Depth) : IZ=INT(SZ+NZ*Depth)
1870   P=IY*Grid+IX : Density=Surface(P,IZ)
1875   IF Cutaway AND IZ=Layer THEN Density=Voxel(P,IZ)
1880   IF Density>=0.075 THEN GOSUB ShadeHit : EXIT FOR
1890 NEXT Depth
1900 RETURN

1950 ShadeHit:
1960 IF Cutaway AND IZ=Layer THEN PixelInk=SliceColor(INT(255*MIN(1,Density/0.88))) : RETURN
1980 GOSUB SurfaceNormal
2010 Light=0.32+0.68*MAX(0,(GX*LX+GY*LY+GZ*LZ)/MAX(1E-9,SQR(GX*GX+GY*GY+GZ*GZ)))
2020 T=MIN(1,Density/0.55)
2030 PixelInk=RGB((64+116*T)*Light,(118+92*T)*Light,(141+84*T)*Light)
2040 RETURN

2100 PaintBackdrop:
2110 PAPER PaperColor : CLG OFFSCREEN
2120 BIGFONT TRANSPARENT : MOVE 44,517 : LABEL "Inside the capsule",TextColor
2130 SMALLFONT TRANSPARENT : MOVE 44,491 : LABEL "Axial X-ray tomography / "+DEC$(Grid,"0")+" simultaneous slices",Muted
2140 DRAW 44,468,916,468,LineColor : DRAW 44,54,916,54,LineColor
2180 FRECTANGLE SliceX,88,SliceX+Side,91,LineColor
2190 MOVE 44,40 : LABEL "SPACE pause   R rescan   O original   X top radiograph   F filter   ESC exit",TextColor
2195 MOVE 44,21 : LABEL "LEFT/RIGHT orbit   UP/DOWN slice   C cutaway   S sinogram / 3D",Muted
2200 Backdrop$=SCREEN$ : RETURN

2300 DATA 0,0,0.79,0.71,0,0.39,0.92
2310 DATA 0,0,0.70,0.62,0,-0.24,0.83
2320 DATA -0.31,0.22,0.155,0.166,14,-0.15,0.43
2330 DATA 0.29,0.18,0.173,0.104,26,0.62,0.45
2340 DATA 0.29,0.18,0.09,0.045,26,-0.52,0.32
2350 DATA 0.23,-0.27,0.13,0.165,-23,-0.15,0.38
2360 DATA -0.05,0.04,0.055,0.27,-34,0.42,0.56
2370 DATA -0.29,-0.27,0.14,0.095,-20,0.50,0.27
2380 DATA 0.33,-0.27,0.052,0.044,0,0.57,0.20
2390 DATA 0,-0.52,0.092,0.030,0,0.33,0.14

2700 SmoothSurface:
2710 REM Soften voxel-scale noise for lighting. Axial pictures still use the raw reconstruction.
2720 FOR K=0 TO Last : FOR Y=0 TO Last : FOR X=0 TO Last
2730   P=Y*Grid+X
2740   Horiz=Voxel(Y*Grid+MAX(0,X-1),K)+Voxel(Y*Grid+MIN(Last,X+1),K)
2750   Vert=Voxel(MAX(0,Y-1)*Grid+X,K)+Voxel(MIN(Last,Y+1)*Grid+X,K)
2760   Axial=Voxel(P,MAX(0,K-1))+Voxel(P,MIN(Last,K+1))
2770   Surface(P,K)=0.1*(4*Voxel(P,K)+Horiz+Vert+Axial)
2780 NEXT X : NEXT Y : NEXT K
2790 RETURN

2800 SurfaceNormal:
2810 REM Differentiate the trilinear field around the ray hit for smooth lighting.
2820 VX=MAX(0,MIN(Last-1E-6,SX+NX*Depth-0.5))
2830 VY=MAX(0,MIN(Last-1E-6,SY+NY*Depth-0.5))
2840 VZ=MAX(0,MIN(Last-1E-6,SZ+NZ*Depth-0.5))
2850 IX0=INT(VX) : IY0=INT(VY) : IZ0=INT(VZ)
2860 FX=VX-IX0 : FY=VY-IY0 : FZ=VZ-IZ0 : CellBase=IY0*Grid+IX0
2870 A00=Surface(CellBase,IZ0) : A10=Surface(CellBase+1,IZ0)
2880 A01=Surface(CellBase+Grid,IZ0) : A11=Surface(CellBase+Grid+1,IZ0)
2890 B00=Surface(CellBase,IZ0+1) : B10=Surface(CellBase+1,IZ0+1)
2900 B01=Surface(CellBase+Grid,IZ0+1) : B11=Surface(CellBase+Grid+1,IZ0+1)
2910 GX=(1-FZ)*((1-FY)*(A00-A10)+FY*(A01-A11))+FZ*((1-FY)*(B00-B10)+FY*(B01-B11))
2920 GY=(1-FZ)*((1-FX)*(A00-A01)+FX*(A10-A11))+FZ*((1-FX)*(B00-B01)+FX*(B10-B11))
2930 GZ=(1-FY)*((1-FX)*(A00-B00)+FX*(A10-B10))+FY*((1-FX)*(A01-B01)+FX*(A11-B11))
2940 RETURN

3000 CaptureSinogram:
3010 FRECTANGLE 0,0,Views-1,Bins-1,Panel
3020 FOR AngleIndex=0 TO Seen-1 : FOR I=0 TO Bins-1
3030   Att=SinoData(AngleIndex*Bins+I,Layer)
3040   PLOT AngleIndex,I,RayColor(INT(255*MIN(1,MAX(0,Att/1.25))))
3050 NEXT I : NEXT AngleIndex
3060 Sino$=SPRITE$(0,0,Views-1,Bins-1) : RETURN

3100 DrawGantry:
3110 FRECTANGLE LeftX,SliceY,LeftX+Side-1,SliceY+Side-1,Panel
3120 CIRCLE ScanX,ScanY,Radius+5,LineColor
3130 CIRCLE ScanX,ScanY,Radius,RGB(69,100,114)
3140 ShellRadius=0.79*Side/2*SQR(MAX(0,AxialTerm(0,Layer)))
3150 IF ShellRadius>0 THEN FCIRCLE ScanX,ScanY,ShellRadius,RGB(27,48,59),0.71/0.79
3160 IF ShellRadius>0 THEN CIRCLE ScanX,ScanY,ShellRadius,RGB(70,111,125),0.71/0.79
3170 FOR Beam=-4 TO 4
3180   Offset=Beam*Side/13 : Chord=SQR(Radius*Radius-Offset*Offset)
3190   X0=ScanX+Offset*Co+Chord*Si : Y0=ScanY+Offset*Si-Chord*Co
3200   X1=ScanX+Offset*Co-Chord*Si : Y1=ScanY+Offset*Si+Chord*Co
3210   DRAW X0,Y0,X1,Y1,RGB(33,106,108)
3220   FCIRCLE X0,Y0,3,Aqua : FCIRCLE X1,Y1,3,Gold
3230 NEXT Beam
3240 RETURN

3300 PaintTruth:
3310 REM Point samples from the model, for comparison with the reconstructed slice.
3320 FOR Y=0 TO Last : FOR X=0 TO Last
3330   Att=0
3340   FOR E=0 TO Parts-1
3350     IF FNRadius2(E,Coord(X)-Shape(E,0),Coord(Y)-Shape(E,1))<AxialTerm(E,Layer) THEN Att=Att+Shape(E,4)
3360   NEXT E
3370   PLOT X,Y,SliceColor(INT(255*MAX(0,MIN(1,Att/0.88))))
3380 NEXT X : NEXT Y
3390 Truth$=SPRITE$(0,0,Last,Last) : RETURN

3400 PaintTopView:
3410 REM A single exposure along Z through the full capsule.
3420 TopExposure=1/(1-EXP(-0.81))
3430 FOR Y=0 TO Last : FOR X=0 TO Last
3440   Att=0
3450   FOR E=0 TO Parts-1
3460     ChordTerm=1-FNRadius2(E,Coord(X)-Shape(E,0),Coord(Y)-Shape(E,1))
3470     IF ChordTerm>0 THEN Att=Att+2*Shape(E,4)*Shape(E,5)*SQR(ChordTerm)
3480   NEXT E
3490   T=MIN(1,MAX(0,(1-EXP(-Att))*TopExposure))
3500   PLOT X,Y,SliceColor(INT(255*T))
3510 NEXT X : NEXT Y
3520 TopRay$=SPRITE$(0,0,Last,Last) : RETURN
