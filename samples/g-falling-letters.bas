100 REM Falling letters. C toggles the 60 FPS cap, SPACE restarts, ESC exits.
105 MODE 800 : SCREEN : SCREEN SYNC OFF : PAPER 0 : SMALLFONT : RAD : RANDOMIZE : MAT BASE 0
110 MaxN=108 : Slots=32 : MaxDots=MaxN*Slots
115 DIM Path$(26),Pic$(MaxN),X(MaxN),Y(MaxN),A(MaxN),VX(MaxN),VY(MaxN),Spin(MaxN)
120 DIM MX(MaxN),MY(MaxN),Last(MaxN),U(MaxDots),V(MaxDots)
125 DIM PX(MaxDots),PY(MaxDots),Owner(MaxDots),Link(MaxDots),Grid(1599)
130 FOR I=1 TO 26 : READ Path$(I) : NEXT I
135 Tick=0 : Due=4 : Limited=1 : Prev=TIME : FpsStart=Prev : FpsCount=0 : Fps$="-- FPS"
140 WHILE 1
145   Key$=UPPER$(INKEY$) : IF Key$=CHR$(27) THEN SCREEN CLOSE : END
150   IF Key$="C" THEN Limited=1-Limited : FpsStart=TIME : FpsCount=0 : Fps$="-- FPS"
155   IF Key$=" " THEN Tick=0 : Due=4 : MAT Last=0
160   WHILE Due>=1
165     IF Tick MOD 144=0 THEN GOSUB NewLetter
170     GOSUB Physics : Tick=Tick+1 : Due=Due-1
175   WEND
180   CLG OFFSCREEN
185   FOR I=1 TO MaxN
190     IF Last(I)=0 THEN CONTINUE
195     C=COS(A(I)) : S=SIN(A(I)) : P=40*(C-S) : Q=40*(C+S)
200     CX=X(I)-C*MX(I)+S*MY(I) : CY=Y(I)-S*MX(I)-C*MY(I)
205     TQUAD Pic$(I),CX-P,CY-Q,0,0,CX+Q,CY-P,120,0,CX+P,CY+Q,120,120,CX-Q,CY+P,0,120,0
210   NEXT I
215   MOVE WIDTH-8-8*LEN(Fps$),HEIGHT-9 : LABEL Fps$,IIF(Limited,1,RGB(255,213,94)),0
220   IF Limited THEN FRAME 60 ELSE FRAME
225   Now=TIME : FpsCount=FpsCount+1 : Due=Due+240*MIN(0.1,MAX(0,Now-Prev)) : Prev=Now
230   IF Now-FpsStart>=0.5 THEN
235     Fps$=TRIM$(DEC$(FpsCount/(Now-FpsStart),"#####.0"))+" FPS" : FpsCount=0 : FpsStart=Now
240   END IF
245 WEND
250 NewLetter:
255 REM Reuse the slot of any letter that has tumbled off the end of the floor.
260 FOR N=1 TO MaxN : IF Last(N)=0 THEN EXIT FOR
265 NEXT N : IF N>MaxN THEN RETURN
270 REM Sample the same strokes densely for the picture and every 16th point for collisions.
275 Glyph$=Path$(1+INT(26*RND)) : Hue=2*PI*RND
280 Dye=RGB(155+94*COS(Hue),155+94*COS(Hue-2*PI/3),155+94*COS(Hue+2*PI/3))
285 CLG OFFSCREEN : FirstDot=(N-1)*Slots : K=FirstDot : SX=0 : SY=0 : Lift=1 : Bend=0
290 FOR L=1 TO LEN(Glyph$) STEP 2
295   IF MID$(Glyph$,L,2)=".." THEN Lift=1 : CONTINUE
300   IF MID$(Glyph$,L,2)="~~" THEN Bend=1 : CONTINUE
305   BX=7*(VAL(MID$(Glyph$,L,1))-4) : BY=7*(VAL(MID$(Glyph$,L+1,1))-4)
310   IF Bend=1 THEN GX=BX : GY=BY : Bend=2 : CONTINUE
315   IF Lift THEN AX=BX : AY=BY
320   IF Bend THEN GX=2*GX-AX-BX : GY=2*GY-AY-BY ELSE GX=0 : GY=0
325   DX=BX-AX : DY=BY-AY : Steps=16*MAX(1,ROUND(SQR(DX*DX+DY*DY)/9+Bend/4))
330   FOR T=IIF(Lift,Steps,1) TO Steps
335     F=T/Steps : TX=AX+F*(DX+(1-F)*GX) : TY=AY+F*(DY+(1-F)*GY)
340     FCIRCLE 60+1.5*TX,60+1.5*TY,10,Dye ALPHA 0.55
345     IF T MOD 16=0 THEN K=K+1 : U(K)=TX : V(K)=TY : SX=SX+TX : SY=SY+TY : Owner(K)=N
350   NEXT T
355   AX=BX : AY=BY : Lift=0 : Bend=0
360 NEXT L
365 REM Rotate around the mean of the collision points.
370 Last(N)=K : MX(N)=SX/(K-FirstDot) : MY(N)=SY/(K-FirstDot)
375 Pic$(N)=SPRITE$(0,0,119,119)
380 X(N)=55+RND*(WIDTH-110) : Y(N)=HEIGHT+48 : A(N)=2*PI*RND
385 VX(N)=(RND-0.5)*0.5 : VY(N)=-0.25 : Spin(N)=0.035*(RND-0.5)
390 RETURN
395 Physics:
400 REM Fixed 240 Hz physics keeps the same falling speed at any frame rate.
405 MAT Grid=0
410 FOR I=1 TO MaxN
415   IF Last(I)=0 THEN CONTINUE
420   IF ABS(VX(I))+ABS(VY(I))+28*ABS(Spin(I))<0.175 THEN VX(I)=0.97*VX(I) : Spin(I)=0.97*Spin(I)
425   VY(I)=MAX(-4,MIN(2,VY(I)))
430   X(I)=X(I)+VX(I) : Y(I)=Y(I)+VY(I) : VY(I)=VY(I)-0.0225
435   IF X(I)<-60 OR X(I)>WIDTH+60 OR Y(I)<-60 THEN Last(I)=0 : CONTINUE
440   A(I)=A(I)+Spin(I) : C=COS(A(I)) : S=SIN(A(I))
445   IF Y(I)>HEIGHT+100 THEN CONTINUE
450   FOR K=(I-1)*Slots+1 TO Last(I)
455     TX=U(K)-MX(I) : TY=V(K)-MY(I)
460     BX=X(I)+C*TX-S*TY : BY=Y(I)+S*TX+C*TY : PX(K)=BX : PY(K)=BY
465     REM Only the bottom is solid. Round the two ends of the floor.
470     IF BY<7 THEN
475       DX=BX-MAX(0,MIN(WIDTH,BX)) : DY=BY+7 : D2=DX*DX+DY*DY
480       IF D2<196 AND D2>0 THEN D=SQR(D2) : NX=DX/D : NY=DY/D : Depth=14-D : J=0 : GOSUB Contact
485     END IF
490     REM A 30-pixel search square touches at most four 32-pixel cells.
495     Cell=205+INT((BX-16)/32)+40*INT((BY-16)/32)
500     FOR B=Cell TO Cell+40 STEP 40 : FOR Bucket=B TO B+1
505       H=Grid(Bucket)
510       WHILE H
515         DX=BX-PX(H) : DY=BY-PY(H) : D2=DX*DX+DY*DY
520         IF D2<225 AND D2>0 THEN
525           D=SQR(D2) : NX=DX/D : NY=DY/D : Depth=15-D : J=Owner(H) : GOSUB Contact
530         END IF
535         H=Link(H)
540       WEND
545     NEXT Bucket : NEXT B
550   NEXT K
555   REM Insert all discs together to avoid self-collisions. The grid has a five-cell margin.
560   FOR K=(I-1)*Slots+1 TO Last(I)
565     Cell=205+INT(PX(K)/32)+40*INT(PY(K)/32)
570     Link(K)=Grid(Cell) : Grid(Cell)=K
575   NEXT K
580 NEXT I
585 RETURN
590 Contact:
595 REM The normal impulse stops penetration. Friction at the contact changes the spin.
600 RX=BX-7*NX-X(I) : RY=BY-7*NY-Y(I)
605 OX=0 : OY=0 : WI=1 : WJ=0
610 IF J THEN OX=BX-7*NX-X(J) : OY=BY-7*NY-Y(J) : WJ=1
615 DXV=VX(I)-Spin(I)*RY-VX(J)+Spin(J)*OY : DYV=VY(I)+Spin(I)*RX-VY(J)-Spin(J)*OX
620 VN=DXV*NX+DYV*NY : VT=DYV*NX-DXV*NY
625 Arm=RX*NY-RY*NX : Other=OX*NY-OY*NX
630 Push=(MAX(0.3*MAX(0,Depth-0.18),-0.16*VN-0.08)-VN)/(WI*(1+Arm*Arm/700)+WJ*(1+Other*Other/700))
635 IF Push<=0 THEN RETURN
640 Drag=MAX(-0.68*Push,MIN(0.68*Push,-VT/2.5))
645 FX=Push*NX-Drag*NY : FY=Push*NY+Drag*NX
650 VX(I)=VX(I)+WI*FX : VY(I)=VY(I)+WI*FY : Spin(I)=Spin(I)+WI*(RX*FY-RY*FX)/700
652 IF J=0 AND ABS(VX(I))<0.175 THEN VX(I)=VX(I)-MAX(-Push,MIN(Push,VX(I)))
655 IF J THEN VX(J)=VX(J)-WJ*FX : VY(J)=VY(J)-WJ*FY : Spin(J)=Spin(J)-WJ*(OX*FY-OY*FX)/700
660 RETURN
665 REM A to Z on a 0..8 grid. Each pair is X,Y. .. lifts the pen, ~~ marks a Bezier control point.
670 DATA "104870..2262","101848~~6866~~644414..4454~~7472~~705010","77~~6848~~1814~~1040~~6071"
675 DATA "101838~~7874~~703010","78181070..1464","101878..1464"
680 DATA "77~~6848~~1814~~1040~~707444","1018..7078..1474","2868..4840..2060"
685 DATA "287873~~7040~~1012","1018..7813..3470","181070"
690 DATA "1018437870","10187078","48~~7874~~7040~~1014~~1848"
695 DATA "101858~~7876~~745414","48~~7874~~7040~~1014~~1848..5380","101858~~7876~~745414..4470"
700 DATA "77~~6848~~1816~~1444~~7472~~7040~~2011","1878..4840","1813~~1040~~707378"
705 DATA "184078","0810457088","1870..1078","184478..4440","18781070"
