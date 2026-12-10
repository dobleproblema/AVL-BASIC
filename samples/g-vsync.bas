10 REM Compare display synchronization with fast, full-height bars.
20 MODE 640,360 : SCREEN FULL OFF : SCREEN SYNC OFF
30 Dark=RGB(29,41,53) : Gold=RGB(255,214,107) : BarWidth=48 : Speed=800
40 PAPER Dark : SMALLFONT TRANSPARENT : SyncText$="OFF" : Started=TIME : GOSUB 300
50 WHILE KEYDOWN(27)=0
60   VKey=KEYDOWN(86)
70   IF VKey<>0 AND LastVKey=0 THEN GOSUB 200 : GOSUB 300
80   LastVKey=VKey
90   CLG OFFSCREEN : INK Gold
100  REM Use elapsed time so synchronization does not change the speed.
110  Period=2*BarWidth : Offset=INT((TIME-Started)*Speed) MOD Period
120  FOR X=BarWidth-Offset TO WIDTH-1 STEP Period
130    FRECTANGLE X,0,X+BarWidth-1,HEIGHT-1
140  NEXT X
150  MOVE 8,HEIGHT-8 : LABEL "VSYNC "+SyncText$+"   "+TimingText$+"   V TOGGLE   ESC EXIT",Gold,Dark
155  FrameStart=TIME
160  FRAME
162  FrameEnd=TIME : FrameCount=FrameCount+1 : FrameSeconds=FrameSeconds+FrameEnd-FrameStart
164  IF FrameEnd-StatsStart>=1 THEN
165    FrameRate=FrameCount/(FrameEnd-StatsStart) : FrameMs=1000*FrameSeconds/FrameCount
166    TimingText$=TRIM$(DEC$(FrameRate,"#####"))+" FPS   FRAME "+TRIM$(DEC$(FrameMs,"####.##"))+" MS"
167    StatsStart=FrameEnd : FrameCount=0 : FrameSeconds=0
168  ENDIF
170 WEND
180 SCREEN CLOSE
190 END
200 REM Keep running if the display backend cannot enable synchronization.
210 IF SyncEnabled THEN SCREEN SYNC OFF : SyncEnabled=0 : SyncText$="OFF" : RETURN
220 ON ERROR RESUME NEXT
230 SCREEN SYNC ON
240 SyncEnabled=(ERR=0)
250 ON ERROR GOTO 0
260 SyncText$="UNAVAILABLE" : IF SyncEnabled THEN SyncText$="ON"
270 RETURN
300 REM Restart the timing sample whenever V is pressed.
310 StatsStart=TIME : FrameCount=0 : FrameSeconds=0 : TimingText$="-- FPS   FRAME -- MS"
320 RETURN
