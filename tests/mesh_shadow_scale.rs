use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

const CANVAS: &str = "MODE 640:CLG OFFSCREEN:MAT BASE 0:DIM D(639,479)";
const QUAD: &str = "DIM V(3,8),F(0,3),C(0,2),UV(0,3,1):V(0,0)=-1:V(0,1)=-1:V(1,0)=1:V(1,1)=-1:\
    V(2,0)=1:V(2,1)=1:V(3,0)=-1:V(3,1)=1:F(0,1)=1:F(0,2)=2:F(0,3)=3:MAT C=100:\
    FOR I=0 TO 3:V(I,5)=1:V(I,6)=100:V(I,7)=100:V(I,8)=100:NEXT I:T$=\"1x1:ffffff\"";
const LAMP: &str = "MESHLIGHT 0,0,5,1,0,0:MESHCAMERA 0,0,5,0,0,0,128";
const CASTER: &str = "MESHPOSE 1.5,0,1,0,0,0,.5:FMESH D,V,F,C SCENE";

fn run(vm: &mut Interpreter, source: &str) {
    vm.process_immediate(source).unwrap();
}

fn number(vm: &mut Interpreter, expr: &str) -> f64 {
    eval_expression(vm, expr).unwrap().as_number().unwrap()
}

fn pixel(vm: &Interpreter, x: usize) -> u32 {
    vm.graphics.buffer()[640 * (479 - 240) + x]
}

#[test]
fn one_half_scale_pass_draws_multiple_casters_and_restores_the_viewer() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, LAMP);
    run(&mut vm, "MESHSHADOW SCALE .5");
    run(&mut vm, CASTER);
    run(
        &mut vm,
        "MESHPOSE -1.5,0,1,0,0,0,.5:TMESH T$,D,V,F,UV SCENE",
    );
    // At depth 4 the half-scale focal length is 64. A third caster is
    // inside the physical canvas but wholly outside the reduced viewport.
    run(&mut vm, "MESHPOSE 11,0,1,0,0,0,.5:GMESH D,V,F SCENE");
    assert_eq!(number(&mut vm, "D(344,240)"), 0.25);
    assert_eq!(number(&mut vm, "D(296,240)"), 0.25);
    assert_eq!(number(&mut vm, "D(368,240)"), 0.);
    assert_eq!(number(&mut vm, "D(496,240)"), 0.);
    // Use the very same camera for the receiver, without reissuing MESHCAMERA.
    run(
        &mut vm,
        "MESHSHADOW MAP D:CLG OFFSCREEN:MAT D=0:MESHPOSE 0,0,0,0,0,0,3:\
         FMESH D,V,F,C SCENE:MESHSHADOW D,1",
    );
    assert_eq!(pixel(&vm, 320), 0x646464);
    assert_eq!(pixel(&vm, 272), 0);
    assert_eq!(pixel(&vm, 368), 0);
    assert_eq!(pixel(&vm, 390), 0x646464);
}

#[test]
fn compiled_lamps_at_different_scales_match_explicit_viewports() {
    let render = |first: &str, second: &str| {
        let mut vm = Interpreter::new();
        vm.program
            .load_text(&format!(
                "10 {CANVAS}\n20 {QUAD}\n30 MESHLIGHT 0,0,5,1,0,0:S=.5\n\
                 40 {first}\n50 MESHPOSE -1.5,0,1,0,0,0,.5:GMESH D,V,F SCENE\n\
                 60 MESHSHADOW MAP D,1:ORIGIN 0,0:MAT D=0\n\
                 70 {second}\n80 {CASTER}\n\
                 90 MESHSHADOW MAP D,2:ORIGIN 0,0:MAT D=0:CLG OFFSCREEN\n\
                 100 MESHCAMERA 0,0,5,0,0,0,128:MESHPOSE 0,0,0,0,0,0,3\n\
                 110 MESHLIGHT -1,0,5,.2,.6,0,0,RGB(255,0,0):MESHSHADOW USE 1\n\
                 120 MESHLIGHT ADD 1,0,5,.6,0,RGB(0,0,255):MESHSHADOW USE 2\n\
                 130 FMESH D,V,F,C SCENE\n140 END"
            ))
            .unwrap();
        vm.run_loaded().unwrap();
        // The left caster blocks red and the right caster blocks blue.
        assert_eq!(pixel(&vm, 278) >> 16, 20);
        assert_eq!(pixel(&vm, 362) & 255, 20);
        assert!(pixel(&vm, 278) & 255 > 50);
        assert!(pixel(&vm, 362) >> 16 > 50);
        vm.graphics.buffer().to_vec()
    };
    let expected = render(
        "ORIGIN 0,0,160,479,359,120:MESHCAMERA -1,0,5,-1,0,0,64",
        "ORIGIN 0,0,240,399,299,180:MESHCAMERA 1,0,5,1,0,0,32",
    );
    let scaled = render(
        "MeshShadow Scale S:MESHCAMERA -1,0,5,-1,0,0,128",
        "MESHCAMERA 1,0,5,1,0,0,128:MESHSHADOW SCALE S/2",
    );
    assert!(scaled == expected);
}

#[test]
fn errors_do_not_consume_the_scale_but_a_successful_numbered_map_does() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, LAMP);
    run(&mut vm, "MESHSHADOW SCALE .5");
    for arg in ["0", "-.1", "1.01", "INF"] {
        let error = vm
            .process_immediate(&format!("MESHSHADOW SCALE {arg}"))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{arg}");
    }
    for source in [
        "MESHSHADOW SCALE",
        "MESHSHADOW SCALE .5,.25",
        "MESHSHADOW SCALE .5,",
    ] {
        assert_eq!(
            vm.process_immediate(source).unwrap_err().code,
            ErrorCode::ArgumentMismatch,
            "{source}"
        );
    }
    assert!(vm.process_immediate("MESHSHADOW MAP D,5").is_err());
    run(&mut vm, CASTER);
    assert_eq!(number(&mut vm, "D(344,240)"), 0.25);
    run(&mut vm, "MESHSHADOW MAP D,1:MAT D=0");
    run(&mut vm, CASTER);
    assert_eq!(number(&mut vm, "D(368,240)"), 0.25);
    assert_eq!(number(&mut vm, "D(344,240)"), 0.);
}

#[test]
fn scene_lines_and_queries_share_the_reduced_window_but_plain_lines_do_not() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, LAMP);
    run(
        &mut vm,
        "ORIGIN 8,4,0,399,359,0:MESHPOSE 0,0,0,0,0,0:MESHSHADOW SCALE .5:\
         MESHPROJECT 0,0,0,X,Y,Q:DIM B(1,2),E(1,2)",
    );
    // The projected origin (328,244) moves halfway toward (200,180).
    assert_eq!(number(&mut vm, "X"), 256.);
    assert_eq!(number(&mut vm, "Y"), 208.);
    assert_eq!(number(&mut vm, "MESHVISIBLE(B)"), -1.);
    run(&mut vm, "B(0,0)=4:B(1,0)=5");
    assert_eq!(number(&mut vm, "MESHVISIBLE(B)"), 0.);
    let line = "GLINE D,-20,0,0,255,0,0,20,0,0,0,0,255 SCENE";
    run(&mut vm, line);
    for x in [99, 100, 299, 300] {
        let expected = if (100..300).contains(&x) { 0.2 } else { 0. };
        assert_eq!(number(&mut vm, &format!("D({x},212)")), expected);
    }
    assert!(vm.process_immediate(&line.replace(" D,", " E,")).is_err());
    run(&mut vm, "GLINE D,2,6,1,255,0,0,12,6,1,255,0,0");
    assert_eq!(number(&mut vm, "D(15,10)"), 1.);
    run(&mut vm, "MESHSHADOW MAP D:MESHPROJECT 0,0,0,X,Y,Q");
    assert_eq!(number(&mut vm, "X"), 320.);
    assert_eq!(number(&mut vm, "Y"), 240.);
}

#[test]
fn odd_map_height_keeps_the_half_pixel_center_under_basic_scale() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, LAMP);
    run(
        &mut vm,
        "ORIGIN 0,0,0,639,374,105:SCALE 0,1278,0,538,0:MESHSHADOW SCALE .5:\
         MESHPROJECT 0,0,0,X,Y,Q",
    );
    // The 320 x 135 map is centered at (320,239.5) in physical pixels.
    // The original optical center was at (160,225), or (-160,-15)
    // relative to the 640 x 270 viewport center.
    assert_eq!(number(&mut vm, "X"), 480.);
    assert_eq!(number(&mut vm, "Y"), 254.);
    run(&mut vm, "MESHSHADOW MAP D,1:MESHPROJECT 0,0,0,X,Y,Q");
    assert_eq!(number(&mut vm, "X"), 320.);
    assert_eq!(number(&mut vm, "Y"), 240.);
}

#[test]
fn explicit_cancel_off_clear_and_run_restore_the_original_projection() {
    for reset in ["MESHSHADOW SCALE 1", "MESHSHADOW OFF", "CLEAR", "RUN"] {
        let mut vm = Interpreter::new();
        run(&mut vm, CANVAS);
        run(&mut vm, "MESHSHADOW SCALE .25");
        if reset == "RUN" {
            vm.program.load_text("10 END").unwrap();
            vm.run_loaded().unwrap();
        } else {
            run(&mut vm, reset);
        }
        if matches!(reset, "RUN" | "CLEAR") {
            run(&mut vm, "MAT BASE 0:DIM D(639,479)");
        }
        run(&mut vm, QUAD);
        run(&mut vm, LAMP);
        run(&mut vm, CASTER);
        assert_eq!(number(&mut vm, "D(368,240)"), 0.25, "{reset}");
    }
}
