100 REM ELASTIC SHEET - Drag nine pins, or press W to animate the sheet.
110 REM A thin-plate spline moves the mesh smoothly between the pins.
120 SCREEN : MODE 960,540 : MAT BASE 0 : RAD
130 TexW=336 : TexH=280 : LeftX=84 : RightX=540 : Bottom=116
140 Pins=9 : Terms=Pins+3 : Cells=14 : Stride=Cells+1 : Reach=0.16
150 DIM Pin(Pins-1,1),A(Terms-1,Terms-1),B(Terms-1,1)
160 DIM Basis(Stride*Stride-1,Terms-1),Candidate(Stride*Stride-1,1)
165 DIM WindX(Cells,Cells),WindY(Cells,Cells),GustS(Cells,Cells),GustC(Cells,Cells)
166 DIM Cloth(Cells,Cells),Prior(Cells,Cells),InvDepth(Stride*Stride-1),ToneAt(Stride*Stride-1)
167 DIM Depth(WIDTH-1,HEIGHT-1)
170 DEF FNPlate(R2)=R2*LOG(MAX(1E-16,R2))/2
180 DEF FNTurn(P,Q,R)=(Candidate(Q,0)-Candidate(P,0))*(Candidate(R,1)-Candidate(P,1))-(Candidate(Q,1)-Candidate(P,1))*(Candidate(R,0)-Candidate(P,0))
190 DEF FNBend(T,A,B,C,D)=(1-T)^3*A+3*T*(1-T)^2*B+3*T*T*(1-T)*C+T^3*D
200 Gold=RGB(250,198,116) : TextColor=RGB(232,240,234) : Muted=RGB(158,181,183)
210 GOSUB PaintMoth : GOSUB MakeBasis : GOSUB MakeWind : GOSUB ResetPins
220 B(1,1)=0.08 : B(3,0)=0.10 : B(5,1)=0.62 : B(7,0)=0.59
230 GridOn=-1 : GOSUB WarpMesh

240 WHILE 1
250   Key$=INKEY$
260   IF Key$=CHR$(27) THEN SCREEN CLOSE:END
270   IF Key$=" " THEN Waving=0 : GOSUB ResetPins : GOSUB WarpMesh
280   IF Key$="g" OR Key$="G" THEN GridOn=NOT GridOn : Dirty=-1
285   IF Key$="w" OR Key$="W" THEN GOSUB ToggleWind
290   Down=MOUSELEFT : MX=MOUSEX : MY=MOUSEY
300   IF Waving THEN GOSUB WaveFlag ELSE GOSUB DragPins
330   WasDown=Down
340   IF Dirty THEN GOSUB DrawSheet : Dirty=0
350   FRAME 60
360 WEND

400 MakeBasis:
410 REM A gives each pin's influence on every other pin, plus a plane (1, x, y).
420 FOR I=0 TO Pins-1 : Pin(I,0)=(I MOD 3)/2 : Pin(I,1)=(I\3)/2 : NEXT I
430 FOR I=0 TO Pins-1
440   FOR J=0 TO Pins-1
450     A(I,J)=FNPlate((Pin(I,0)-Pin(J,0))^2+(Pin(I,1)-Pin(J,1))^2)
460   NEXT J
470   A(I,Pins)=1 : A(I,Pins+1)=Pin(I,0) : A(I,Pins+2)=Pin(I,1)
480   A(Pins,I)=1 : A(Pins+1,I)=Pin(I,0) : A(Pins+2,I)=Pin(I,1)
490 NEXT I
500 REM Evaluate the same functions once at every vertex of the drawing mesh.
510 FOR J=0 TO Cells : FOR I=0 TO Cells
520   P=J*Stride+I : X=I/Cells : Y=J/Cells
530   FOR K=0 TO Pins-1 : Basis(P,K)=FNPlate((X-Pin(K,0))^2+(Y-Pin(K,1))^2) : NEXT K
540   Basis(P,Pins)=1 : Basis(P,Pins+1)=X : Basis(P,Pins+2)=Y
550 NEXT I : NEXT J
560 RETURN

600 ResetPins:
610 FOR I=0 TO Pins-1 : B(I,0)=Pin(I,0) : B(I,1)=Pin(I,1) : NEXT I
620 Held=-1 : RETURN

650 WarpMesh:
660 REM The two columns of B hold the target X and Y coordinates.
670 MAT C=SOLVE(A,B)
680 MAT Candidate=Basis*C
690 REM Keep the previous mesh if a drag would turn a triangle inside out.
700 Valid=-1
710 FOR J=0 TO Cells-1 : FOR I=0 TO Cells-1
720   P=J*Stride+I : Q=P+1 : S=P+Stride : R=S+1
730   IF FNTurn(P,Q,R)<0.00005 OR FNTurn(P,R,S)<0.00005 THEN Valid=0
740 NEXT I : NEXT J
750 IF Valid THEN MAT Mesh=Candidate : Dirty=-1
760 RETURN

770 DragPins:
775 IF Down AND NOT WasDown THEN GOSUB PickPin
780 IF Down AND Held>=0 THEN GOSUB PullPin
785 IF NOT Down AND Held>=0 THEN Held=-1 : Dirty=-1
790 RETURN

800 PickPin:
810 Best=12^2
820 FOR I=0 TO Pins-1
830   Sq=(MX-RightX-TexW*B(I,0))^2+(MY-Bottom-TexH*B(I,1))^2
840   IF Sq<=Best THEN Best=Sq : Held=I
850 NEXT I
860 IF Held>=0 THEN GrabX=MX-TexW*B(Held,0) : GrabY=MY-TexH*B(Held,1) : LastMX=MX : LastMY=MY : Dirty=-1
870 RETURN

900 PullPin:
910 IF MX=LastMX AND MY=LastMY THEN RETURN
920 LastMX=MX : LastMY=MY : X=Pin(Held,0) : Y=Pin(Held,1)
930 OldX=B(Held,0) : OldY=B(Held,1)
940 B(Held,0)=X+MAX(-Reach,MIN(Reach,(MX-GrabX)/TexW-X))
950 B(Held,1)=Y+MAX(-Reach,MIN(Reach,(MY-GrabY)/TexH-Y))
960 IF B(Held,0)=OldX AND B(Held,1)=OldY THEN RETURN
970 GOSUB WarpMesh
980 IF NOT Valid THEN B(Held,0)=OldX : B(Held,1)=OldY
990 RETURN

1000 DrawSheet:
1010 SCREEN Backdrop$
1012 MOVE RightX,474 : LABEL IIF(Waving,"Flag in the wind","Drag the pins"),Gold
1014 MOVE 534,24 : LABEL IIF(Waving,"Cloth*WindY    SOLVE(WindX,Rhs)","MAT C=SOLVE(A,B)   MAT Mesh=Basis*C"),TextColor
1016 IF Waving THEN MAT Depth=0
1020 FOR J=0 TO Cells-1 : FOR I=0 TO Cells-1
1030   P=J*Stride+I : Q=P+1 : S=P+Stride : R=S+1
1040   X0=RightX+TexW*Mesh(P,0) : Y0=Bottom+TexH*Mesh(P,1)
1050   X1=RightX+TexW*Mesh(Q,0) : Y1=Bottom+TexH*Mesh(Q,1)
1060   X2=RightX+TexW*Mesh(R,0) : Y2=Bottom+TexH*Mesh(R,1)
1070   X3=RightX+TexW*Mesh(S,0) : Y3=Bottom+TexH*Mesh(S,1)
1080   U0=I*TexW/Cells : U1=(I+1)*TexW/Cells : V0=J*TexH/Cells : V1=(J+1)*TexH/Cells
1090   IF Waving THEN GOSUB LitTile ELSE TQUAD Artwork$,X0,Y0,U0,V0,X1,Y1,U1,V0,X2,Y2,U1,V1,X3,Y3,U0,V1
1100 NEXT I : NEXT J
1110 IF GridOn THEN GOSUB DrawGrid
1115 IF Waving THEN FRECTANGLE RightX-4,Bottom-16,RightX-1,Bottom+TexH+10,Muted : FCIRCLE RightX-2,Bottom+TexH+10,4,Gold : RETURN
1120 FOR I=0 TO Pins-1
1130   X=RightX+TexW*B(I,0) : Y=Bottom+TexH*B(I,1)
1140   FCIRCLE X,Y,7,RGB(14,24,29) : CIRCLE X,Y,6,Gold
1150   FCIRCLE X,Y,IIF(I=Held,4,2),Gold
1160 NEXT I
1170 RETURN

1200 DrawGrid:
1210 REM Draw every second mesh line so the illustration stays legible.
1220 GridInk=RGB(97,140,146)
1230 FOR I=0 TO Cells STEP 2
1240   X=I*TexW/Cells : Y=I*TexH/Cells
1250   DRAW LeftX+X,Bottom,LeftX+X,Bottom+TexH,GridInk
1260   DRAW LeftX,Bottom+Y,LeftX+TexW,Bottom+Y,GridInk
1270   FOR J=0 TO Cells-1
1280     P=I*Stride+J : Q=P+1
1290     DRAW RightX+TexW*Mesh(P,0),Bottom+TexH*Mesh(P,1),RightX+TexW*Mesh(Q,0),Bottom+TexH*Mesh(Q,1),GridInk
1300     P=J*Stride+I : Q=P+Stride
1310     DRAW RightX+TexW*Mesh(P,0),Bottom+TexH*Mesh(P,1),RightX+TexW*Mesh(Q,0),Bottom+TexH*Mesh(Q,1),GridInk
1320   NEXT J
1330 NEXT I
1340 RETURN

1350 LitTile:
1360 D0=InvDepth(P) : D1=InvDepth(Q) : D2=InvDepth(R) : D3=InvDepth(S)
1370 L0=ToneAt(P) : L1=ToneAt(Q) : L2=ToneAt(R) : L3=ToneAt(S)
1380 TQUAD Artwork$,Depth,X0,Y0,D0,U0,V0,L0,L0,L0,X1,Y1,D1,U1,V0,L1,L1,L1,X2,Y2,D2,U1,V1,L2,L2,L2,X3,Y3,D3,U0,V1,L3,L3,L3
1390 RETURN

1400 PaintMoth:
1410 REM Draw the texture once in the offscreen buffer.
1420 CLG OFFSCREEN : CX=TexW/2 : CY=TexH/2
1430 FOR Y=0 TO TexH-1 : T=Y/TexH : DRAW 0,Y,TexW-1,Y,RGB(19+16*T,39+23*T,46+23*T) : NEXT Y
1440 FOR Radius=74 TO 118 STEP 22 : CIRCLE CX,CY,Radius,RGB(63,101,104) : NEXT Radius
1450 FOR Dir=-1 TO 1 STEP 2
1460   RESTORE 1810
1470   FOR Wing=1 TO 4
1480     READ AX,AY,BX,BY,CX1,CY1,DX,DY,RootY,Tone
1490     X0=CX+Dir*AX : Y0=CY+AY
1500     FOR I=1 TO 24
1510       T=I/24 : X1=CX+Dir*FNBend(T,AX,BX,CX1,DX) : Y1=CY+FNBend(T,AY,BY,CY1,DY)
1520       Light=0.72+0.20*SIN(T*PI)+0.08*T : WingInk=RGB((164+74*Tone)*Light,(107+38*Tone)*Light,(83-6*Tone)*Light)
1530       FTRIANGLE CX,CY+RootY,X0,Y0,X1,Y1,WingInk : DRAW X0,Y0,X1,Y1,Gold
1540       X0=X1 : Y0=Y1
1550     NEXT I
1560   NEXT Wing
1570   FOREX=CX+Dir*84 : BACKX=CX+Dir*52
1580   FCIRCLE FOREX,CY+43,18,Gold : FCIRCLE FOREX,CY+43,14,RGB(48,58,68)
1590   FCIRCLE FOREX,CY+43,8,RGB(101,188,171) : FCIRCLE FOREX-Dir*2,CY+46,3,TextColor
1600   FCIRCLE BACKX,CY-38,10,Gold : FCIRCLE BACKX,CY-38,7,RGB(60,85,91)
1610   DRAW CX,CY,FOREX-Dir*19,CY+32,Gold : DRAW CX,CY-7,BACKX-Dir*12,CY-32,Gold
1620   DRAW CX,CY+29,CX+Dir*22,CY+58,Gold : DRAW CX+Dir*22,CY+58,CX+Dir*31,CY+62,Gold
1630   FOR I=0 TO 2 : FCIRCLE CX+Dir*(111-I*13),CY+56+I*8,2,Gold : NEXT I
1640 NEXT Dir
1650 FCIRCLE CX,CY-8,9,RGB(49,60,62),3.7
1660 FCIRCLE CX,CY+17,10,Gold,1.3 : FCIRCLE CX,CY+29,6,RGB(57,63,61)
1670 FOR Y=CY-34 TO CY-5 STEP 7 : DRAW CX-6,Y,CX+6,Y,Gold : NEXT Y
1680 Artwork$=SPRITE$(0,0,TexW-1,TexH-1)
1690 PAPER RGB(15,24,31) : CLG OFFSCREEN
1700 BIGFONT TRANSPARENT : MOVE 40,508 : LABEL "Elastic sheet",TextColor
1710 SMALLFONT TRANSPARENT : MOVE LeftX,474 : LABEL "Original",Muted
1730 DRAW 40,492,920,492,RGB(50,72,80) : DRAW 40,44,920,44,RGB(50,72,80)
1740 TRECTANGLE Artwork$,LeftX,Bottom,LeftX+TexW,Bottom+TexH
1750 MOVE 40,24 : LABEL "W  wave    G  grid    SPACE  reset    ESC  exit",Muted
1770 Backdrop$=SCREEN$ : RETURN

1810 DATA 0,-4,17,-37,42,-113,89,-70,-4,0
1820 DATA 89,-70,127,-8,36,17,0,-4,-4,0
1830 DATA 0,-6,32,45,81,105,132,100,-6,1
1840 DATA 132,100,152,22,77,-34,0,-6,-6,1

1900 MakeWind:
1910 REM A damped membrane. WindX couples neighboring columns, WindY couples rows.
1920 WindDt=1/120 : Loss=1.6*WindDt : Rx=(0.78*WindDt*Cells)^2 : Ry=(0.38*WindDt*Cells)^2
1930 WindX(0,0)=1
1940 FOR I=1 TO Cells
1950   WindX(I,I)=1+2*Rx : WindX(I,I-1)=-Rx
1960   IF I<Cells THEN WindX(I,I+1)=-Rx
1970 NEXT I
1980 WindX(Cells,Cells-1)=-2*Rx
1990 FOR J=0 TO Cells
2000   WindY(J,J)=-2*Ry
2010   IF J>0 THEN WindY(J-1,J)=Ry
2020   IF J<Cells THEN WindY(J+1,J)=Ry
2030 NEXT J
2040 WindY(1,0)=2*Ry : WindY(Cells-1,Cells)=2*Ry
2050 REM The left edge is fixed. Oscillating pressure pushes harder toward the free edge.
2060 FOR I=1 TO Cells : FOR J=0 TO Cells
2070   U=I/Cells : Phase=8*U+0.9*(J/Cells-0.5) : Push=1.65*WindDt^2*U
2080   GustS(I,J)=Push*COS(Phase) : GustC(I,J)=-Push*SIN(Phase)
2090 NEXT J : NEXT I
2100 RETURN

2200 ToggleWind:
2210 Waving=NOT Waving : Held=-1
2220 IF Waving THEN MAT Cloth=0 : MAT Prior=0 : WindTime=0 ELSE GOSUB WarpMesh
2230 RETURN

2300 WaveFlag:
2310 REM Solve two 1/120 s steps per frame, with all rows as simultaneous right-hand sides.
2320 FOR WindStep=1 TO 2
2330   WindTime=WindTime+WindDt : Phase=5.4*WindTime
2335   PushS=SIN(Phase) : PushC=COS(Phase)
2340   MAT Rhs=(2-Loss)*Cloth-(1-Loss)*Prior+Cloth*WindY+PushS*GustS+PushC*GustC
2350   MAT Prior=Cloth
2360   MAT Cloth=SOLVE(WindX,Rhs)
2370 NEXT WindStep
2380 REM Project the surface and light it from the slopes around each vertex.
2390 FOR J=0 TO Cells : FOR I=0 TO Cells
2400   P=J*Stride+I : Z=Cloth(I,J) : InvDepth(P)=1/(1-0.22*Z)
2410   Mesh(P,0)=(I/Cells-0.08*Z)*InvDepth(P)
2420   Mesh(P,1)=0.5+(J/Cells-0.5+0.86*Z)*InvDepth(P)
2430   PrevI=MAX(0,I-1) : NextI=MIN(Cells,I+1) : PrevJ=MAX(0,J-1) : NextJ=MIN(Cells,J+1)
2440   NX=(Cloth(PrevI,J)-Cloth(NextI,J))*Cells/(NextI-PrevI)
2450   NY=(Cloth(I,PrevJ)-Cloth(I,NextJ))*Cells*TexW/(TexH*(NextJ-PrevJ))
2460   Light=MAX(0,(0.70*NX+0.30*NY+0.64)/SQR(1+NX*NX+NY*NY))
2470   ToneAt(P)=255*(0.39+0.61*Light)
2480 NEXT I : NEXT J
2490 Dirty=-1 : RETURN
