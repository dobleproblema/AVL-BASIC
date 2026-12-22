10 REM Ripple tank. Two circular waves, one matrix of heights and a palette.
20 REM 1 one source, 2 in phase, 3 opposite. P palette, C contrast, Space pause.
30 MODE 960 : SCREEN : MAT BASE 0 : RAD : PAPER RGB(9,17,29) : CLG : SMALLFONT TRANSPARENT
40 W=480 : H=222 : Ax=164 : Bx=315 : Cy=110.5 : Wavelength=37
50 DIM DistX(W-1,0),DistY(0,H-1),UnitX(W-1,0),UnitY(0,H-1)
60 DIM Shade(256),Ramp(256,0)
70 MAT UnitX=1 : MAT UnitY=1
80 FOR Y=0 TO H-1 : DistY(0,Y)=(Y-Cy)^2 : NEXT Y
90 FOR I=0 TO 256 : Ramp(I,0)=I : NEXT I
100 Scheme=1 : Limit=1 : Pair=1 : GOSUB MakePalette
110 SourceX=Ax : GOSUB WavePhase : MAT Sa=MAP(SIN,Phase) : MAT Ca=MAP(COS,Phase)
120 SourceX=Bx : GOSUB WavePhase : MAT Sb=MAP(SIN,Phase) : MAT Cb=MAP(COS,Phase)
130 GOSUB MixWaves
140 Angle=0 : Frozen=0 : LastTime=TIME
150 LoopTop:
160 Now=TIME : Dt=MIN(.1,Now-LastTime) : LastTime=Now
170 IF Frozen=0 THEN Angle=Angle+Dt*3.2
180 REM sin(phase-angle) gives the height at every point at time t.
190 MAT Field=SinePart*COS(Angle)-CosinePart*SIN(Angle)
200 MAT PLOT Field,Shade,0,48,WIDTH,HEIGHT-96,-Limit,Limit
210 INK RGB(255,255,255) : CIRCLE 2*Ax+1,48+2*Cy+1,6
220 IF Pair<>0 THEN CIRCLE 2*Bx+1,48+2*Cy+1,6
230 FRAME 60 : Key$=UPPER$(INKEY$)
240 IF Key$=CHR$(27) THEN SCREEN CLOSE : END
250 IF Key$="1" THEN Pair=0 : GOSUB MixWaves
260 IF Key$="2" THEN Pair=1 : GOSUB MixWaves
270 IF Key$="3" THEN Pair=-1 : GOSUB MixWaves
280 IF Key$="P" THEN Scheme=3-Scheme : GOSUB MakePalette : GOSUB Legend
290 IF Key$="C" THEN Limit=IIF(Limit=1,.5,1) : GOSUB Legend
300 IF Key$=" " THEN Frozen=1-Frozen : GOSUB Legend
310 GOTO LoopTop
400 WavePhase:
410 REM Outer products broadcast squared distances along the two axes.
420 FOR X=0 TO W-1 : DistX(X,0)=(X-SourceX)^2 : NEXT X
430 MAT Phase=MAP(SQR,DistX*UnitY+UnitX*DistY)*(2*PI/Wavelength)
440 RETURN
500 MixWaves:
510 MAT SinePart=(Sa+Pair*Sb)/(1+ABS(Pair))
520 MAT CosinePart=(Ca+Pair*Cb)/(1+ABS(Pair))
530 GOSUB Legend : RETURN
600 MakePalette:
610 FOR I=0 TO 256
620   T=I/256
630   IF Scheme=1 THEN Shade(I)=RGB(7+242*T^4,21+221*T,52+163*SIN(2.15*T))
640   IF Scheme=2 THEN Shade(I)=RGB(19+234*T,14+216*T^3,63+ROUND(100*SIN(PI*T)^2))
650 NEXT I
660 RETURN
700 Legend:
710 FRECTANGLE 0,492,959,539,RGB(9,17,29)
720 BigInk=RGB(230,245,251) : DimInk=RGB(162,186,211)
730 Title$="IN PHASE" : IF Pair=0 THEN Title$="ONE SOURCE"
740 IF Pair=-1 THEN Title$="OPPOSITE PHASE"
750 IF Frozen THEN Title$=Title$+"   PAUSED"
760 BIGFONT TRANSPARENT : MOVE 24,516 : LABEL "MAT PLOT",BigInk
770 SMALLFONT TRANSPARENT : MOVE 184,516 : LABEL "RIPPLE TANK   /   "+Title$,DimInk
780 MAT PLOT Ramp,Shade,646,510,257,12
790 MOVE 604,516 : LABEL "-"+DEC$(Limit,"0.0"),BigInk
800 MOVE 912,516 : LABEL DEC$(Limit,"0.0"),BigInk
810 MOVE 24,24 : LABEL "1  single    2  in phase    3  opposite    P  palette    C  contrast    Space  pause    Esc  exit",DimInk
820 MOVE 816,24 : LABEL "480 x 222",BigInk
830 RETURN
