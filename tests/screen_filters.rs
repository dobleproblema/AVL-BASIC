use avl_basic::Interpreter;

#[test]
fn antialiased_graph_matches_one_draw_for_shallow_and_steep_lines() {
    // Both halves start on the same background. An extra blend at any
    // shared edge (especially with a wide pen) would change the RGB result.
    for (dx, dy, step) in [
        (160, 20, ""),
        (160, -20, ""),
        (20, 160, ""),
        (20, -160, ""),
        (160, 20, ",0.25"),
        (20, 160, ",3.5"),
        (10, 14, ",2"),
        (83, -83, ",1.3"),
    ] {
        for width in [1, 2, 4] {
            for mask in [255, 89] {
                let mut vm = Interpreter::new();
                let source = format!(
                    r#"10 MODE 640 : SCREEN : PAPER RGB(17,41,83) : CLG OFFSCREEN
20 SCALE 0,639,0,479,0 : INK RGB(241,183,59) : PENWIDTH {width} : MASK {mask}
30 SCREEN ANTIALIAS ON : GRAPHRANGE 16,16+{dx},0,479
40 GRAPH 240+(X-16)*({dy})/{dx}{step}
50 DRAW 336,240,336+{dx},240+({dy})
60 END"#
                );
                vm.program.load_text(&source).unwrap();
                vm.run_loaded().unwrap();
                for (y, row) in vm.graphics.buffer().chunks_exact(640).enumerate() {
                    if let Some(x) = (0..320).find(|&x| row[x] != row[x + 320]) {
                        panic!("GRAPH differs from DRAW at ({x},{y}) in {source}");
                    }
                }
            }
        }
    }
}

#[test]
fn graph_keeps_fractional_height_only_when_requested_and_respects_the_range() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            r#"10 MODE 640 : SCREEN : PAPER 0 : CLG OFFSCREEN : INK 1
20 SCALE 0,639,0,479,0 : GRAPHRANGE 80,176,100,240
30 SCREEN ANTIALIAS ON : GRAPH "111.25+0*X"
40 SCREEN ANTIALIAS OFF : GRAPH 216.25+0*X
50 END"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    let g = &vm.graphics;
    for x in [80., 81., 125., 175., 176.] {
        assert_eq!(g.test(x, 111.), 0xbfbfbf);
        assert_eq!(g.test(x, 112.), 0x404040);
        assert_eq!(g.test(x, 216.), 0xffffff);
        assert_eq!(g.test(x, 217.), 0);
    }
    for x in [79., 177.] {
        assert_eq!(g.test(x, 111.), 0);
        assert_eq!(g.test(x, 112.), 0);
    }
    assert_eq!((g.xpos(), g.ypos()), (176., 216.25));
}

#[test]
fn antialiased_graph_leaves_a_gap_at_a_vertical_asymptote() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            r#"10 MODE 640 : SCREEN : PAPER 0 : CLG OFFSCREEN : INK 1
20 SCALE 0,639,0,479,0 : GRAPHRANGE 96,160,160,240
30 SCREEN ANTIALIAS ON : PENWIDTH 4 : GRAPH 200+256/(X-128)
40 END"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    let g = &vm.graphics;
    assert_eq!(g.test(96., 192.), 0xffffff);
    assert_eq!(g.test(160., 208.), 0xffffff);
    for y in 160..=240 {
        assert_eq!(g.test(128., y as f64), 0);
    }
}

#[test]
fn cached_draws_read_the_live_settings_and_replacing_a_cell_discards_its_levels() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            r#"10 MODE 640:SCREEN:CLG OFFSCREEN:DIM Pic$(1)
20 Pic$(0)="2x2:ff0000000000000000ff0000":Pic$(1)=Pic$(0)
30 FOR I=0 TO 3
40   IF I=1 THEN SCREEN BILINEAR ON:SCREEN ANTIALIAS ON
50   IF I=2 THEN SCREEN BILINEAR OFF:SCREEN MIPMAP ON
60   IF I=3 THEN SCREEN ANTIALIAS OFF:SCREEN MIPMAP OFF
70   X=20*I
80   TRECTANGLE Pic$(0),X,10,X+8,18,1,1,1,1
90   TRECTANGLE Pic$(1),X,20,X+8,28,0,0,16,16
100  DRAW X,30,X+8,34,1
110 NEXT I
120 SCREEN MIPMAP ON:Pic$(1)="2x2:00ff0000ff0000ff0000ff00"
130 TRECTANGLE Pic$(1),80,20,88,28,0,0,16,16
140 END"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    let row = |x: f64, y: f64| [0., 20., 40., 60.].map(|dx| vm.graphics.test(x + dx, y));
    assert_eq!(row(2., 12.), [0, 0x800000, 0, 0]);
    assert_eq!(row(2., 22.), [0, 0x800000, 0x800000, 0]);
    assert_eq!(row(1., 31.), [0, 0x808080, 0x808080, 0]);
    assert_eq!(vm.graphics.test(82., 22.), 0x00ff00);
}

#[test]
fn cube_sample_loads_its_texture_and_switches_resolution_and_sides() {
    let mut vm = Interpreter::new();
    vm.load_file(std::path::Path::new("samples/3d-cube-bilinear.bas"))
        .unwrap();
    // Freeze the front view, switch to 32 x 32, then move the filtered cube left.
    vm.program
        .add_source_line("370 PassNo=PassNo+1 : PRINT SourceSize : IF PassNo=4 THEN END")
        .unwrap();
    vm.program
        .add_source_line("375 KeyPressed$=MID$(\"0TF\",PassNo,1)")
        .unwrap();
    vm.run_loaded().unwrap();
    assert_eq!(vm.take_output(), " 64\n 64\n 32\n 32\n");

    // Each unfiltered texel spans eight pixels on a 256-pixel face.
    let has_flat_blocks = |left: usize| {
        vm.graphics
            .buffer()
            .chunks_exact(vm.graphics.width)
            .skip(142)
            .take(256)
            .all(|row| {
                row[left..left + 256]
                    .chunks_exact(8)
                    .all(|block| block.iter().all(|pixel| *pixel == block[0]))
            })
    };
    assert!(!has_flat_blocks(112));
    assert!(has_flat_blocks(592));
}

#[test]
fn circle_and_circler_use_the_live_switch_and_preserve_the_graphics_cursor() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            r#"10 MODE 640 : SCREEN : PAPER 0 : INK 1 : CLG OFFSCREEN : MOVE 40,60
20 FOR I=0 TO 2
30 IF I=1 THEN SCREEN ANTIALIAS ON ELSE SCREEN ANTIALIAS OFF
40 CIRCLE 100+200*I,340,33.5
50 CIRCLER 60+200*I,50,33.5
60 NEXT I
70 END"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    let g = &vm.graphics;
    assert_eq!((g.xpos(), g.ypos()), (40., 60.));
    for y in [110., 340.] {
        for x in [133., 134.] {
            assert!(matches!(g.test(x, y), 0 | 0xffffff));
            assert_eq!(g.test(x + 200., y), 0x808080);
            assert_eq!(g.test(x + 400., y), g.test(x, y));
        }
    }
}

#[test]
fn scaled_circle_and_relative_full_turn_enclose_the_same_fill() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            r#"10 MODE 640 : SCREEN : PAPER 0 : CLG OFFSCREEN : DEG
20 SCREEN ANTIALIAS OFF : SCALE 0,319.5,0,479,0 : MOVE 80,55
30 CIRCLE 40,125,30.5,1,.5
40 CIRCLER 50,70,30.5,1,0,360,.5
50 FILL 40,125,2 : FILL 130,125,2 : FILL 0,0,4
60 SCALE : END"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    let g = &vm.graphics;
    for x in [80., 260.] {
        assert_eq!(g.test(x, 125.), 0xff0000);
        assert_eq!(g.test(x + 31., 125.), 0xffffff);
        assert_eq!(g.test(x, 94.), 0xffffff);
        assert_eq!(g.test(x + 32., 125.), 0x0000ff);
    }
    for row in g.buffer().chunks_exact(640) {
        assert_eq!(&row[40..120], &row[220..300]);
    }
}

#[test]
fn circle_arcs_keep_clockwise_angles_and_match_relative_ellipses_after_scale() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            r#"10 MODE 640 : SCREEN : CLG OFFSCREEN : SCREEN ANTIALIAS ON : DEG
20 CIRCLE 80,380,31,1,0,90
30 CIRCLE 240,380,31,1,315,45
40 CIRCLE 400,380,31,1,45,315
50 CIRCLE 560,380,31,1,180,180
60 SCALE 0,319.5,0,479,0 : MOVE 20,80
70 CIRCLE 80.125,120,51,1,315,225,.75
80 RAD : CIRCLER 220.125,40,51,1,-PI/4,5*PI/4,.75
90 SCALE : END"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    let g = &vm.graphics;
    let cardinal = |x: f64| {
        [(31., 0.), (0., -31.), (-31., 0.), (0., 31.)].map(|(dx, dy)| g.test(x + dx, 380. + dy))
    };
    let white = 0xffffff;
    assert_eq!(cardinal(80.), [white, white, 0, 0]);
    assert_eq!(cardinal(240.), [white, 0, 0, 0]);
    assert_eq!(cardinal(400.), [0, white, white, white]);
    assert_eq!(cardinal(560.), [0, 0, white, 0]);
    assert_eq!(g.test(237., 120.), 0xbfbfbf);
    assert_eq!(g.test(236., 120.), 0x404040);
    for row in g.buffer().chunks_exact(640).skip(260) {
        assert_eq!(&row[..320], &row[320..]);
    }
}

#[test]
fn circle_antialiasing_does_not_change_filled_discs_or_sectors() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            r#"10 MODE 640 : SCREEN : CLG OFFSCREEN : MOVE 80,110 : DEG
20 FOR I=0 TO 1
30 IF I THEN SCREEN ANTIALIAS ON
40 FCIRCLE 160+320*I,320,74,7,1.3
50 FCIRCLER 80+320*I,0,57,3,300,215,1.4 ALPHA .55
60 NEXT I
70 END"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    for row in vm.graphics.buffer().chunks_exact(640) {
        assert_eq!(&row[..320], &row[320..]);
    }
}
