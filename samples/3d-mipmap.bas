10 REM One moving floor, drawn twice. Only the mipmap setting changes.
20 MODE 960 : SCREEN : PAPER RGB(12,21,34) : CLG OFFSCREEN
30 MAT BASE 0 : DIM Depth(959,539)
40 WhiteInk=RGB(226,237,251) : GrayInk=RGB(166,191,218)
50 Amber=RGB(255,191,96) : Mint=RGB(111,245,207)
60 REM Make four tiles with a fine pattern of alternating pixels.
70 FOR Y=0 TO 63 : FOR X=0 TO 63
80   Tile=IIF((X<32)=(Y<32),RGB(154,255,225),RGB(25,73,137))
90   PLOT X,Y,IIF((X+Y) MOD 2,Tile,RGB(21,53,102))
100 NEXT X : NEXT Y
110 Floor$=SPRITE$(0,0,63,63) : SCREEN BILINEAR ON
120 REM At eight times the distance, the same width shows eight times as many tiles.
130 NearU=192 : FarU=8*NearU : FarQ=1/8
140 Paused=0 : Swapped=0 : Travel=0 : LastTime=TIME
150 Redraw:
160 Now=TIME : IF Paused=0 THEN Travel=Travel+12*MIN(.1,Now-LastTime)
170 LastTime=Now : Travel=Travel-64*INT(Travel/64)
180 NearV=Travel : FarV=NearV+2304
190 CLG OFFSCREEN : MAT Depth=0 : BIGFONT TRANSPARENT
200 FOR Side=0 TO 1
210   X=240+480*Side : Enabled=(Side+Swapped) MOD 2
220   MOVE X-80+8*Enabled,506 : LABEL "MIPMAP ",WhiteInk
230   IF Enabled THEN LABEL "ON",Mint ELSE LABEL "OFF",Amber
240   IF Enabled THEN SCREEN MIPMAP ON ELSE SCREEN MIPMAP OFF
250   L=X-224 : R=X+224
260   TQUAD Floor$,Depth,L,80,1,-NearU,NearV,R,80,1,NearU,NearV,R,464,FarQ,FarU,FarV,L,464,FarQ,-FarU,FarV
270 NEXT Side
280 SCREEN MIPMAP OFF : SMALLFONT TRANSPARENT
290 Hint$="Watch the distant tiles. Both sides use bilinear filtering."
300 MOVE 480-4*LEN(Hint$),53 : LABEL Hint$,GrayInk
310 Keys$="SPACE  "+IIF(Paused,"Resume","Pause")+"     F  Swap sides     ESC  Exit"
320 MOVE 480-4*LEN(Keys$),24 : LABEL Keys$,WhiteInk
330 WaitForKey:
340 FRAME 60 : KeyPressed$=UPPER$(INKEY$)
350 IF KeyPressed$=CHR$(27) THEN SCREEN BILINEAR OFF : SCREEN CLOSE : END
360 IF KeyPressed$=" " THEN Paused=1-Paused : LastTime=TIME
370 IF KeyPressed$="F" THEN Swapped=1-Swapped
380 IF Paused AND KeyPressed$="" THEN GOTO WaitForKey
390 GOTO Redraw
