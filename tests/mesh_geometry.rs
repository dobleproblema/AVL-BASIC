use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

fn number(interpreter: &mut Interpreter, expression: &str) -> f64 {
    eval_expression(interpreter, expression)
        .unwrap()
        .as_number()
        .unwrap()
}

fn bounds(interpreter: &mut Interpreter) -> [f64; 6] {
    std::array::from_fn(|i| number(interpreter, &format!("B({},{})", i / 3, i % 3)))
}

#[test]
fn bounds_use_only_xyz_and_transform_the_vertices_before_taking_extrema() {
    let mut interpreter = Interpreter::new();
    interpreter
        .program
        .load_text(
            "10 DIM V(2,8),B(1,2):DEG:MAT BASE 1\n\
             20 V(1,0)=4:V(1,2)=-1:V(2,1)=2:V(2,2)=1:V(1,4)=100:V(2,8)=255\n\
             30 MESHPOSE 10,20,30,0,0,45,2\n\
             40 MESHBOUNDS V,B SCENE\n50 END",
        )
        .unwrap();
    interpreter.run_loaded().unwrap();
    let root2 = std::f64::consts::SQRT_2;
    let expected = [
        10.0 - 2.0 * root2,
        20.0,
        28.0,
        10.0 + 4.0 * root2,
        20.0 + 4.0 * root2,
        32.0,
    ];
    for (got, wanted) in bounds(&mut interpreter).into_iter().zip(expected) {
        assert!((got - wanted).abs() < 1e-12);
    }

    interpreter.process_immediate("MESHBOUNDS V,B").unwrap();
    assert_eq!(bounds(&mut interpreter), [0., 0., -1., 4., 2., 1.]);
    interpreter.process_immediate("V(1,2)=INF").unwrap();
    let error = interpreter
        .process_immediate("MESHBOUNDS V,B SCENE")
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(bounds(&mut interpreter), [0., 0., -1., 4., 2., 1.]);
}

#[test]
fn project_uses_the_world_camera_and_includes_both_depth_boundaries() {
    let mut interpreter = Interpreter::new();
    interpreter
        .program
        .load_text(
            "10 MODE 640:CLG OFFSCREEN:ORIGIN 10,20\n\
             20 MESHCAMERA 0,0,5,0,0,0,60,1,3\n\
             30 MESHPOSE 10,20,30,0,0,0\n\
             40 SX=2:MESHPROJECT SX,-SX,4,SX,SY,Q\n50 END",
        )
        .unwrap();
    interpreter.run_loaded().unwrap();
    let output = |i: &mut Interpreter| ["SX", "SY", "Q"].map(|v| number(i, v));
    assert_eq!(output(&mut interpreter), [440., 120., 1.]);
    for (point, expected) in [
        ("2,-2,2", [360., 200., 1. / 3.]),
        ("20,0,3", [920., 240., 0.5]),
        ("1,1,4.1", [0.; 3]),
        ("1,1,1.9", [0.; 3]),
        ("1,1,6", [0.; 3]),
    ] {
        interpreter
            .process_immediate(&format!("MESHPROJECT {point},SX,SY,Q"))
            .unwrap();
        assert_eq!(output(&mut interpreter), expected);
    }
    for far in ["1", ".5", "INF"] {
        let error = interpreter
            .process_immediate(&format!("MESHCAMERA 0,0,5,0,0,0,60,1,{far}"))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
    }
    interpreter
        .process_immediate("MESHPROJECT 0,0,0,SX,SY,Q")
        .unwrap();
    assert_eq!(output(&mut interpreter), [0.; 3]);
    interpreter
        .process_immediate("MESHCAMERA 5,0,0,0,0,0,60:MESHPROJECT 0,0,1,SX,SY,Q")
        .unwrap();
    assert_eq!(output(&mut interpreter), [308., 240., 0.2]);
}

#[test]
fn queries_require_only_the_settings_they_use_and_check_output_types() {
    let mut interpreter = Interpreter::new();
    interpreter
        .process_immediate("DIM V(2,5),B(1,2),BAD(1,1)")
        .unwrap();
    for (command, code) in [
        ("MESHBOUNDS V,B SCENE", ErrorCode::InvalidArgument),
        ("MESHBOUNDS V,BAD", ErrorCode::InvalidIndex),
        ("MESHBOUNDS BAD,B", ErrorCode::InvalidIndex),
        ("MESHBOUNDS V,B$", ErrorCode::TypeMismatch),
        ("MESHPROJECT 0,1,2,SX,SY,Q", ErrorCode::InvalidArgument),
        ("MESHPROJECT 0,1,2,SX,SY,Q$", ErrorCode::TypeMismatch),
        ("MESHPROJECT 0,1,2,SX,SY,Q(1)", ErrorCode::Syntax),
    ] {
        let error = interpreter.process_immediate(command).unwrap_err();
        assert_eq!(error.code, code, "{command}");
    }
    interpreter
        .process_immediate("DIM SCENE(1,2):MESHBOUNDS V, SCENE")
        .unwrap();
}

const LINE_SETUP: &str = "MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0:DIM D(639,479):\
    MESHPOSE -1,0,1,0,0,0:MESHCAMERA 0,0,5,0,0,0,60,1,3";

#[test]
fn scene_line_clips_xyz_and_rgb_before_projection_without_lighting() {
    let line = "GLINE D,0,0,4,0,0,0,2,0,0,200,40,120 SCENE";
    let mut interpreter = Interpreter::new();
    interpreter
        .program
        .load_text(&format!("10 {LINE_SETUP}\n20 {line}\n30 END"))
        .unwrap();
    interpreter.run_loaded().unwrap();
    let image = interpreter.graphics.buffer().to_vec();
    // The clipping planes cut the world segment at 1/4 and 3/4 respectively.
    interpreter
        .process_immediate(
            "MAT REFZ=D:MAT D=0:CLG OFFSCREEN:SCENE=80:\
             GLINE D,290,240,1,50,10,30,330,240,1/3,150,30,10 + SCENE:MAT DIFF=D-REFZ",
        )
        .unwrap();
    assert_eq!(number(&mut interpreter, "MAXAB(DIFF)"), 0.0);
    assert!(number(&mut interpreter, "AMAX(D)") > 0.0);
    assert!(image == interpreter.graphics.buffer());
    interpreter
        .process_immediate("CLG OFFSCREEN:MAT D=0")
        .unwrap();
    interpreter.process_immediate(line).unwrap();
    assert!(image == interpreter.graphics.buffer());
}

#[test]
fn fully_clipped_scene_line_preserves_cursor_but_validates_depth_buffer() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(LINE_SETUP).unwrap();
    let line = "GLINE D,0,0,-1,255,0,0,2,0,0,0,0,255 SCENE";
    interpreter
        .process_immediate(&format!("MOVE 10,11:{line}"))
        .unwrap();
    assert_eq!(number(&mut interpreter, "AMAX(D)"), 0.);
    assert_eq!(
        (interpreter.graphics.xpos(), interpreter.graphics.ypos()),
        (10., 11.)
    );
    interpreter.process_immediate("DIM E(1,2)").unwrap();
    assert_eq!(
        interpreter
            .process_immediate(&line.replace(" D,", " E,"))
            .unwrap_err()
            .code,
        ErrorCode::InvalidValue
    );
}

#[test]
fn a_triangle_crossing_both_depth_planes_becomes_a_pentagon() {
    let mut interpreter = Interpreter::new();
    interpreter
        .process_immediate(
            "MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0:DIM D(639,479),V(2,2),F(0,2),C(0,2):\
             V(0,0)=-1:V(0,1)=-1:V(0,2)=5:V(1,0)=1:V(1,1)=-1:V(1,2)=3:V(2,1)=1:V(2,2)=1:\
             F(0,1)=1:F(0,2)=2:C(0,0)=255:MESHPOSE 0,0,0,0,0,0:MESHLIGHT 0,0,0,1,0,0:\
             MESHCAMERA 0,0,5,0,0,0,120,1,3:FMESH D,V,F,C SCENE",
        )
        .unwrap();
    let image = interpreter.graphics.buffer().to_vec();
    interpreter
        .process_immediate(
            "MAT REFZ=D:MAT D=0:CLG OFFSCREEN:INK RGB(255,0,0):\
             FTRIANGLE D,310,260,1/3,230,180,1,320,120,1:\
             FTRIANGLE D,310,260,1/3,320,120,1,380,180,.5:\
             FTRIANGLE D,310,260,1/3,380,180,.5,340,240,1/3:MAT DIFF=D-REFZ",
        )
        .unwrap();
    assert!(image == interpreter.graphics.buffer());
    assert_eq!(number(&mut interpreter, "MAXAB(DIFF)"), 0.);
}

#[test]
fn texture_crossing_both_planes_survives_even_when_every_vertex_is_outside() {
    let mut interpreter = Interpreter::new();
    interpreter
        .process_immediate(
            "MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0:DIM D(639,479),V(2,2),F(0,2),UV(0,2,1):\
             V(0,1)=1:V(0,2)=5:V(1,0)=-1:V(1,1)=-1:V(1,2)=1:V(2,0)=1:V(2,1)=-1:V(2,2)=1:\
             F(0,1)=1:F(0,2)=2:UV(0,0,0)=.5:UV(0,1,1)=1:UV(0,2,0)=1:UV(0,2,1)=1:\
             T$=\"2x2:f0202040d0403040e0e0c020\":MESHPOSE 0,0,0,0,0,0:MESHLIGHT 0,0,0,1,0,0:\
             MESHCAMERA 0,0,5,0,0,0,120,1,3:TMESH T$,D,V,F,UV SCENE",
        )
        .unwrap();
    let image = interpreter.graphics.buffer().to_vec();
    assert!(number(&mut interpreter, "AMAX(D)") > 0.);
    interpreter
        .process_immediate(
            "MAT REFZ=D:MAT D=0:CLG OFFSCREEN:\
             TQUAD T$,D,350,220,1/3,.875,.75,350,300,1,.625,.25,\
             290,300,1,.375,.25,290,220,1/3,.125,.75:MAT DIFF=D-REFZ",
        )
        .unwrap();
    assert!(image == interpreter.graphics.buffer());
    assert_eq!(number(&mut interpreter, "MAXAB(DIFF)"), 0.);
}
