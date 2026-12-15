10 REM Static geometry for 3d-furniture-room.bas. Call after MAT BASE 0.
100 DEF SUB LoadDoor(DoorV,DoorF,DoorRGB)
110 REDIM DoorV(7,2),DoorF(1,3),DoorRGB(1,2)
120 RESTORE 140 : MAT READ DoorV,DoorF,DoorRGB
130 EXIT SUB
140 DATA 0,0,0, -1.16,0,0, -1.16,2.18,0, 0,2.18,0
150 DATA -.91,1.02,-.02, -1.02,1.02,-.02, -1.02,1.08,-.02, -.91,1.08,-.02
160 DATA 0,1,2,3, 4,5,6,7, 112,150,144, 228,172,78
170 SUBEND
210 DEF SUB LoadTile(TileV,TileF,TileUV)
220 LOCAL I
230 REDIM TileV(3,2),TileF(0,3),TileUV(0,3,1)
240 RESTORE 260 : MAT READ TileV,TileF
245 FOR I=0 TO 3 : READ TileUV(0,I,0),TileUV(0,I,1) : NEXT I
250 EXIT SUB
260 DATA -3.98,1.54,1.07, -3.98,1.54,.21, -3.98,2.40,.21, -3.98,2.40,1.07
270 DATA 0,1,2,3, 0,0, 9,0, 9,9, 0,9
280 SUBEND
300 REM Openwork wall tile. The transparent texels reveal the wall behind it.
310 DEF FNTile$()
320 LOCAL Tile$,Pattern$,Pixel$,ColNum,RowNum
330 RESTORE 500
340 Tile$="9x9@RGBA:"
350 FOR RowNum=1 TO 9
360   READ Pattern$
370   FOR ColNum=1 TO 9
380     Pixel$=MID$(Pattern$,ColNum,1)
390     IF Pixel$="." THEN Tile$=Tile$+"00000000"
400     IF Pixel$="X" THEN Tile$=Tile$+"23757aff"
410     IF Pixel$="O" THEN Tile$=Tile$+"f69942ff"
420   NEXT ColNum
430 NEXT RowNum
450 FNTile$=Tile$
460 EXIT FN
500 DATA "....X....",".O.XXX.O.","..X.O.X..",".X.OOO.X.","XXOOXOOXX"
510 DATA ".X.OOO.X.","..X.O.X..",".O.XXX.O.","....X...."
520 FNEND
960 DEF SUB MakeRoom(RoomV,RoomF,RoomRGB)
965 LOCAL Panel,BoardRow,BoardCol,OffsetX,EndX,PX,PY,PZ,UX,UY,UZ,VX,VY,VZ
970 LOCAL Tone,Red,Green,Blue,WallPanel,First,Corner
980 REDIM RoomV(311,2),RoomF(77,3),RoomRGB(77,2)
1000 REM Floorboards and wall panels are built once as one mesh of quads.
1010 Panel=0
1020 FOR BoardRow=0 TO 15
1030   PZ=-3.4+BoardRow*0.45 : OffsetX=0.65*((BoardRow MOD 3)-1)
1040   FOR BoardCol=0 TO 3
1050     PX=-4+BoardCol*2 : EndX=PX+2 : PY=0
1060     IF BoardCol>0 THEN PX=PX+OffsetX
1070     IF BoardCol<3 THEN EndX=EndX+OffsetX
1080     UX=0 : UY=0 : UZ=0.45 : VX=EndX-PX : VY=0 : VZ=0
1090     Tone=(BoardRow*13+BoardCol*23) MOD 21
1100     Red=160+Tone : Green=116+Tone : Blue=82+Tone
1110     GOSUB AddPanel
1120   NEXT BoardCol
1130 NEXT BoardRow
1140 RESTORE 4010
1150 FOR WallPanel=1 TO 14
1160   READ PX,PY,PZ,UX,UY,UZ,VX,VY,VZ,Red,Green,Blue
1170   GOSUB AddPanel
1180 NEXT WallPanel
1190 EXIT SUB
1290 AddPanel:
1300 REM Store a panel given one corner and two edges.
1310 First=4*Panel
1320 RoomV(First,0)=PX : RoomV(First,1)=PY : RoomV(First,2)=PZ
1330 RoomV(First+1,0)=PX+UX : RoomV(First+1,1)=PY+UY : RoomV(First+1,2)=PZ+UZ
1340 RoomV(First+2,0)=PX+UX+VX : RoomV(First+2,1)=PY+UY+VY : RoomV(First+2,2)=PZ+UZ+VZ
1350 RoomV(First+3,0)=PX+VX : RoomV(First+3,1)=PY+VY : RoomV(First+3,2)=PZ+VZ
1360 FOR Corner=0 TO 3 : RoomF(Panel,Corner)=First+Corner : NEXT Corner
1370 RoomRGB(Panel,0)=Red : RoomRGB(Panel,1)=Green : RoomRGB(Panel,2)=Blue
1380 Panel=Panel+1 : RETURN
4000 REM Walls, ceiling, skirting and door: corner, two edges, RGB.
4010 DATA -4,0,-3.4, 8,0,0, 0,2.8,0, 127,161,152
4020 DATA 4,0,3.8, -8,0,0, 0,2.8,0, 217,202,176
4030 DATA -4,0,3.8, 0,0,-7.2, 0,2.8,0, 217,202,176
4040 DATA 4,0,-3.4, 0,0,7.2, 0,2.8,0, 217,202,176
4050 DATA -4,2.8,-3.4, 8,0,0, 0,0,7.2, 231,226,213
4060 DATA -4,0,-3.39, 8,0,0, 0,.13,0, 205,194,176
4070 DATA 4,0,3.79, -8,0,0, 0,.13,0, 205,194,176
4080 DATA -3.99,0,3.8, 0,0,-7.2, 0,.13,0, 205,194,176
4090 DATA 3.99,0,-3.4, 0,0,7.2, 0,.13,0, 205,194,176
4100 DATA 1.50,0,3.79, -1.16,0,0, 0,2.18,0, 53,65,84
4110 DATA 1.56,0,3.77, -.06,0,0, 0,2.18,0, 202,189,164
4120 DATA .34,0,3.77, -.06,0,0, 0,2.18,0, 202,189,164
4130 DATA 1.56,2.18,3.77, -1.28,0,0, 0,.06,0, 202,189,164
4140 DATA 1.50,0,3.785, -1.16,0,0, 0,.22,0, 76,60,55
4150 SUBEND
