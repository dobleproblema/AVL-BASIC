100 REM The same fairy PNG as an RGB texture and as an RGBA texture.
110 REM A: switch images, B: bilinear, M: mipmaps, SPACE: pause, ESC: exit.
120 MODE 640 : SCREEN : RAD : PAPER 0 : CLG OFFSCREEN : SMALLFONT TRANSPARENT
130 DIM Fairy$(1),State$(1) : State$(0)="OFF" : State$(1)="ON"
140 BLOAD "assets/fairy-layers-rgba.png",Fairy$(0)
150 BLOAD "assets/fairy-layers-rgba.png",Fairy$(1) AS RGBA
160 W=IMGWIDTH(Fairy$(1)) : H=IMGHEIGHT(Fairy$(1))
170 GOSUB 1000
180 UseAlpha=1 : Linear=1 : Mips=1 : Paused=0 : Angle=0
190 SCREEN BILINEAR ON : SCREEN MIPMAP ON
200 MaxFrames=0 : FixedDt=0 : FinalPNG$="" : FrameNo=0 : LastTick=TIME
210 NowTick=TIME : Dt=MIN(NowTick-LastTick,.1) : LastTick=NowTick
220 IF FixedDt>0 THEN Dt=FixedDt
230 IF Paused=0 THEN Angle=Angle+.64*Dt
240 REM Rotate two perpendicular half-edges about the center (X,Y).
250 C=COS(Angle) : S=SIN(Angle) : Zoom=.65+.5*COS(2*Angle)
260 X=320+128*S : Y=258
270 Ux=W*Zoom*C/2 : Uy=W*Zoom*S/2 : Vx=-H*Zoom*S/2 : Vy=H*Zoom*C/2
280 X0=X-Ux-Vx : Y0=Y-Uy-Vy : X1=X+Ux-Vx : Y1=Y+Uy-Vy
290 X2=X+Ux+Vx : Y2=Y+Uy+Vy : X3=X-Ux+Vx : Y3=Y-Uy+Vy
300 REM Restore the sky, then draw the entire fairy with one quad.
310 TRECTANGLE Sky$,0,-1,640,479
320 TQUAD Fairy$(UseAlpha),X0,Y0,0,0,X1,Y1,W,0,X2,Y2,W,H,X3,Y3,0,H
325 MOVE 16,462 : LABEL "ZOOM "+STR$(INT(100*Zoom+.5))+"%",Gold
330 MOVE 16,26 : LABEL "A  RGBA ",WhiteInk : LABEL State$(UseAlpha),Mint
340 MOVE 132,26 : LABEL "B  BILINEAR ",WhiteInk : LABEL State$(Linear),Mint
350 MOVE 284,26 : LABEL "M  MIPMAP ",WhiteInk : LABEL State$(Mips),Mint
360 MOVE 420,26 : IF Paused THEN LABEL "SPACE  RESUME",Gold ELSE LABEL "SPACE  PAUSE",WhiteInk
370 MOVE 556,26 : LABEL "ESC  EXIT",WhiteInk
380 FRAME 60 : FrameNo=FrameNo+1
390 IF MaxFrames>0 AND FrameNo>=MaxFrames THEN GOTO 480
400 K$=UPPER$(INKEY$) : IF K$=CHR$(27) THEN GOTO 480
410 IF K$=" " THEN Paused=1-Paused
420 IF K$="A" THEN UseAlpha=1-UseAlpha
430 IF K$="B" THEN Linear=1-Linear
440 IF K$="M" THEN Mips=1-Mips
450 IF Linear THEN SCREEN BILINEAR ON ELSE SCREEN BILINEAR OFF
460 IF Mips THEN SCREEN MIPMAP ON ELSE SCREEN MIPMAP OFF
470 GOTO 210
480 IF FinalPNG$<>"" THEN BSAVE FinalPNG$
490 SCREEN CLOSE : END
1000 REM Paint the night sky once. Stars are visible through the wings.
1010 WhiteInk=RGB(230,239,255) : Mint=RGB(112,245,209) : Gold=RGB(255,215,146)
1020 FOR J=40 TO 479
1030   F=(479-J)/440 : DRAW 0,J,639,J,RGB(14+43*F,18+95*F,57+115*F)
1040 NEXT J
1050 RANDOMIZE 12
1060 FOR I=1 TO 240
1070   X=INT(RND*640) : Y=54+INT(RND*420)
1080   PLOT X,Y,WhiteInk
1090   IF I MOD 12=0 THEN DRAW X-2,Y,X+2,Y,Gold : DRAW X,Y-3,X,Y+3,Gold
1100 NEXT I
1110 FOR X=0 TO 639
1120   DRAW X,40,X,87+23*SIN(X*.018)+7*SIN(X*.047),RGB(42,70,130)
1130   DRAW X,40,X,67+15*COS(X*.023),RGB(25,41,90)
1140 NEXT X
1150 FRECTANGLE 0,0,639,39,RGB(9,15,37)
1160 Sky$=SCREEN$ : RETURN
