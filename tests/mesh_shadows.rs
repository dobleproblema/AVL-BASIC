use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

const CANVAS: &str = "MODE 640:MAT BASE 0:DIM D(639,479):PAPER RGB(100,120,200):CLG OFFSCREEN";
const BASE: u32 = 0x6478c8;
const HALF: u32 = 0x323c64;

fn pixel(interpreter: &Interpreter, x: usize, y: usize) -> u32 {
    interpreter.graphics.buffer()[(479 - y) * 640 + x]
}

#[test]
fn compiled_map_reprojects_a_caster_and_preserves_receiver_depth_and_identity() {
    let mut interpreter = Interpreter::new();
    interpreter
        .program
        .load_text(&format!(
            "10 {CANVAS}:DIM V(3,2),F(0,3),C(0,2)\n\
         20 V(0,0)=-1:V(0,1)=-1:V(1,0)=1:V(1,1)=-1:V(2,0)=1:V(2,1)=1:V(3,0)=-1:V(3,1)=1\n\
         30 F(0,1)=1:F(0,2)=2:F(0,3)=3:C(0,0)=100:C(0,1)=120:C(0,2)=200\n\
         40 MESHLIGHT 2,0,5,1,0,0:MESHCAMERA 2,0,5,2,0,0,100\n\
         50 MESHPOSE 0,0,1,0,0,0,.5:FMESH D,V,F,C SCENE:MESHSHADOW MAP D\n\
         60 MAT D=0:CLG OFFSCREEN:MESHCAMERA 0,0,5,0,0,0,100\n\
         70 MESHID 7:MESHPOSE 0,0,0,0,0,0,2:FMESH D,V,F,C SCENE\n\
         80 MESHID 0:Opacity=.5:MESHSHADOW D,Opacity\n90 END"
        ))
        .unwrap();
    interpreter.run_loaded().unwrap();
    // The light sees the caster at x=270. Its shadow on the back plane
    // centers at x=310, shifted ten pixels left of the caster in this view.
    assert_eq!(pixel(&interpreter, 300, 240), HALF);
    assert_eq!(pixel(&interpreter, 330, 240), BASE);
    assert_eq!(pixel(&interpreter, 310, 260), BASE);
    let mut number = |expr| {
        eval_expression(&mut interpreter, expr)
            .unwrap()
            .as_number()
            .unwrap()
    };
    assert!((number("D(300,240)") - 0.2).abs() < 1e-12);
    assert_eq!(number("MESHPICK(300,240)"), 7.0);
}

#[test]
fn filtering_uses_pixel_centers_and_ignores_empty_and_nearer_depth() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(CANVAS).unwrap();
    interpreter
        .process_immediate(
            "MESHCAMERA 0,0,5,0,0,0,100:D(320,240)=.5:D(320,241)=.5:D(320,242)=.5:\
         MESHSHADOW MAP D:MAT D=0:D(320,240)=.2:D(319,240)=.2:D(320,241)=1:\
         MESHCAMERA .025,0,5,.025,0,0,100:MESHSHADOW D,1",
        )
        .unwrap();
    // A half-pixel translation splits the coverage of one shadow texel.
    assert_eq!(pixel(&interpreter, 319, 240), HALF);
    assert_eq!(pixel(&interpreter, 320, 240), HALF);
    assert_eq!(pixel(&interpreter, 320, 241), BASE);
    assert_eq!(pixel(&interpreter, 320, 242), BASE);
}

#[test]
fn sparse_capture_preserves_every_filter_edge_and_ignores_depth_outside_the_viewport() {
    let render = |background: &str, shift: &str| {
        let mut interpreter = Interpreter::new();
        interpreter.process_immediate(CANVAS).unwrap();
        // A positive but distant background forces the full capture rectangle
        // without blocking the receiver. A zero background permits cropping.
        interpreter
            .process_immediate(&format!(
                "MESHCAMERA 0,0,5,0,0,0,128:ORIGIN 0,0,100,190,290,170:\
                 MAT D={background}:D(99,180)=1:D(100,180)=.5:D(157,223)=.5:D(173,290)=.5:\
                 MESHSHADOW MAP D:ORIGIN 0,0:MAT D=.25:\
                 MESHCAMERA {shift},{shift},5,{shift},{shift},0,128:MESHSHADOW D,1"
            ))
            .unwrap();
        // A half-pixel translation on both axes splits the isolated caster
        // equally across four samples, leaving 75% of the original RGB.
        assert_eq!(pixel(&interpreter, 157, 223), 0x4b5a96);
        assert_eq!(pixel(&interpreter, 98, 180), BASE);
        interpreter.graphics.buffer().to_vec()
    };
    for shift in ["0.015625", "-0.015625"] {
        assert!(render("0", shift) == render(".001", shift));
    }
}

#[test]
fn empty_capture_replaces_the_previous_map_and_can_be_applied() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(CANVAS).unwrap();
    interpreter
        .process_immediate(
            "MESHCAMERA 0,0,5,0,0,0,100:D(300,200)=1:MESHSHADOW MAP D:\
             MAT D=0:ORIGIN 0,0,200,400,300,100:D(199,200)=1:MESHSHADOW MAP D:\
             ORIGIN 0,0:MAT D=.25:MESHSHADOW D,1",
        )
        .unwrap();
    assert!(interpreter.graphics.buffer().iter().all(|&rgb| rgb == BASE));
}

#[test]
fn a_side_light_uses_its_own_scale_and_orientation() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(CANVAS).unwrap();
    interpreter
        .process_immediate(
            "MESHCAMERA 5,0,0,0,0,0,100:SCALE 0,1278,0,479,0:\
             D(156,239)=1:D(157,239)=1:D(156,240)=1:D(157,240)=1:MESHSHADOW MAP D:\
             SCALE:MAT D=0:MESHCAMERA 0,0,5,0,0,0,100:\
             D(320,240)=1/4.75:D(320,241)=1/5:MESHSHADOW D,1",
        )
        .unwrap();
    // At z=.25 the point lands at x=157.49 in the side view. The next
    // pixel is at z=0, so it projects to x=160, beyond the caster.
    assert_eq!(pixel(&interpreter, 320, 240), 0);
    assert_eq!(pixel(&interpreter, 320, 241), BASE);
}

#[test]
fn capture_and_apply_respect_both_viewports_origin_far_plane_and_bias() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(CANVAS).unwrap();
    interpreter
        .process_immediate(
            "ORIGIN 7,9,0,340,260,0:MESHCAMERA 0,0,5,0,0,0,100,.5,3:MAT D=1:MESHSHADOW MAP D:\
         ORIGIN 0,0,330,359,280,230:MESHCAMERA 0,0,5,0,0,0,100:MAT D=.5:D(330,241)=.25:\
         D(330,242)=1/1.01:MESHSHADOW D,1",
        )
        .unwrap();
    assert_eq!(pixel(&interpreter, 330, 240), 0);
    for (x, y) in [(329, 240), (334, 240), (330, 252), (330, 241), (330, 242)] {
        assert_eq!(pixel(&interpreter, x, y), BASE, "{x},{y}");
    }
    interpreter.process_immediate("MESHSHADOW D,1,0").unwrap();
    assert_eq!(pixel(&interpreter, 330, 242), 0);
}

#[test]
fn validation_and_off_do_not_modify_the_image_or_replace_a_valid_map_on_error() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(CANVAS).unwrap();
    interpreter
        .process_immediate("DIM A(10,10):MAT D=1")
        .unwrap();
    assert!(interpreter.process_immediate("MESHSHADOW MAP D").is_err());
    interpreter
        .process_immediate("MESHCAMERA 0,0,5,0,0,0,100")
        .unwrap();
    assert!(interpreter.process_immediate("MESHSHADOW D,1").is_err());
    interpreter
        .process_immediate("MESHSHADOW MAP D:MAT D=.5")
        .unwrap();
    for command in [
        "MESHSHADOW MAP A",
        "MESHSHADOW A,1",
        "MESHSHADOW D,1.1",
        "MESHSHADOW D,-1",
        "MESHSHADOW D,1,-1",
        "MESHSHADOW D,",
    ] {
        assert!(interpreter.process_immediate(command).is_err(), "{command}");
    }
    interpreter.process_immediate("MESHSHADOW D,0").unwrap();
    assert_eq!(pixel(&interpreter, 320, 240), BASE);
    interpreter
        .process_immediate("MESHSHADOW D,.5:MESHSHADOW OFF")
        .unwrap();
    assert_eq!(pixel(&interpreter, 320, 240), HALF);
    assert_eq!(
        interpreter
            .process_immediate("MESHSHADOW D,.5")
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
}
