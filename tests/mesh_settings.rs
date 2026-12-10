use avl_basic::expr::eval_expression;
use avl_basic::{BasicError, ErrorCode, Interpreter};

const MODEL: &str = "MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0:DIM D(639,479),V(3,2),F(0,3),C(0,2):\
     V(0,0)=-1:V(0,1)=-1:V(1,0)=1:V(1,1)=-1:V(2,0)=1:V(2,1)=1:V(3,0)=-1:V(3,1)=1:\
     F(0,1)=1:F(0,2)=2:F(0,3)=3:C(0,0)=55:C(0,1)=45:C(0,2)=36";
const POSE: &str = "MESHPOSE 0,0,0,0,0,0";
const CAMERA: &str = "MESHCAMERA 0,0,1,0,0,0,20";
const LIGHT: &str = "MESHLIGHT 0,0,5,2,0,0";
const DRAW: &str = "FMESH D,V,F,C SCENE";

fn number(interpreter: &mut Interpreter, expression: &str) -> f64 {
    eval_expression(interpreter, expression)
        .unwrap()
        .as_number()
        .unwrap()
}

fn assert_missing(error: BasicError, detail: &str) {
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.detail.as_deref(), Some(detail));
}

#[test]
fn positional_settings_accept_expressions_and_restore_defaults_when_tail_is_omitted() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(MODEL).unwrap();
    interpreter
        .process_immediate(
            "SCENE=WIDTH/32:\
             MESHPOSE 0,0,0,0,0,0,2:MESHCAMERA 0,0,1,0,0,0,40,2:MESHLIGHT 0,0,5,2,0,0,1:\
             MESHPOSE 3-3,0,0,0,0,0:MESHCAMERA 0,0,1,0,0,0,SCENE:MESHLIGHT 0,0,5,1+1,0,0:\
             FMESH D,V,F,C SCENE",
        )
        .unwrap();
    // Resetting near restores visibility. Resetting scale narrows the square,
    // and resetting highlights allows the source colors to be doubled.
    let row = 640 * (479 - 240);
    let buffer = interpreter.graphics.buffer();
    assert_eq!(buffer[row + 320], 0x6e5a48);
    assert_eq!(buffer[row + 300], 0x6e5a48);
    assert_eq!(buffer[row + 299], 0);
    assert_eq!(number(&mut interpreter, "AMAX(D)"), 1.0);
    assert_eq!(number(&mut interpreter, "SCENE"), 20.0);
}

#[test]
fn scene_can_name_the_last_array_in_a_projected_mesh() {
    let mut interpreter = Interpreter::new();
    interpreter
        .process_immediate(&format!(
            "{MODEL}:ORIGIN 320,240:V(0,2)=1:V(1,2)=1:V(2,2)=1:V(3,2)=1:\
             DIM SCENE(0,2):MAT SCENE=C:FMESH D,V,F, SCENE",
        ))
        .unwrap();
    assert_eq!(number(&mut interpreter, "AMAX(D)"), 1.0);
    assert!(interpreter.graphics.buffer().contains(&0x372d24));
}

#[test]
fn invalid_settings_preserve_the_scene() {
    let mut interpreter = Interpreter::new();
    interpreter
        .process_immediate(&format!("{MODEL}:{POSE}:{CAMERA}:{LIGHT}:{DRAW}"))
        .unwrap();
    let reference = interpreter.graphics.buffer().to_vec();
    for (source, code) in [
        ("MESHPOSE 2,3,4,0,0,0,-1", ErrorCode::InvalidArgument),
        ("MESHPOSE 2,3,4,1,2,1/0", ErrorCode::DivisionByZero),
        ("MESHPOSE 1,2,3,4,5", ErrorCode::ArgumentMismatch),
        ("MESHCAMERA 0,0,0,0,0,0,500", ErrorCode::InvalidArgument),
        ("MESHCAMERA 0,0,5,0,0,0,500,0", ErrorCode::InvalidArgument),
        ("MESHLIGHT 0,0,5,.5,5,.25,2", ErrorCode::InvalidArgument),
        ("FMESH D,V,F,C,P,CAM,L", ErrorCode::ArgumentMismatch),
    ] {
        assert_eq!(
            interpreter.process_immediate(source).unwrap_err().code,
            code,
            "{source}",
        );
        interpreter
            .process_immediate(&format!("CLG OFFSCREEN:MAT D=0:{DRAW}"))
            .unwrap();
        assert!(
            reference == interpreter.graphics.buffer(),
            "scene changed after {source}",
        );
        assert_eq!(number(&mut interpreter, "AMAX(D)"), 1.0);
    }
}

#[test]
fn scene_requirements_are_reported_and_clear_and_run_reset_them() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(MODEL).unwrap();
    for (command, detail) in [
        (POSE, "SCENE requires MESHPOSE."),
        (CAMERA, "SCENE requires MESHCAMERA."),
        (LIGHT, "SCENE requires MESHLIGHT."),
    ] {
        assert_missing(interpreter.process_immediate(DRAW).unwrap_err(), detail);
        interpreter.process_immediate(command).unwrap();
    }
    interpreter.process_immediate(DRAW).unwrap();

    interpreter.process_immediate("CLEAR").unwrap();
    interpreter.process_immediate(MODEL).unwrap();
    assert_missing(
        interpreter.process_immediate(DRAW).unwrap_err(),
        "SCENE requires MESHPOSE.",
    );

    interpreter
        .process_immediate(&format!("{POSE}:{CAMERA}:{LIGHT}"))
        .unwrap();
    interpreter
        .program
        .load_text(&format!("10 {MODEL}\n20 {DRAW}\n30 END"))
        .unwrap();
    assert_missing(
        interpreter.run_loaded().unwrap_err(),
        "SCENE requires MESHPOSE.",
    );
}

#[test]
fn setters_evaluate_in_order_and_scene_remains_active_after_returning() {
    let mut interpreter = Interpreter::new();
    interpreter
        .program
        .load_text(&format!(
            "10 {MODEL}\n\
             20 CALL CONFIGURE\n\
             30 {DRAW}\n\
             40 END\n\
             100 DEF SUB CONFIGURE\n\
             110 MESHPOSE FNTICK(1)-1,FNTICK(2)-2,FNTICK(3)-3,0,0,FNTICK(4)-4\n\
             120 {CAMERA}\n\
             130 {LIGHT}\n\
             140 SUBEND\n\
             200 DEF FNTICK(X)\n\
             210 SEQUENCE=SEQUENCE*10+X:FNTICK=X\n\
             220 FNEND",
        ))
        .unwrap();
    interpreter.run_loaded().unwrap();
    assert_eq!(number(&mut interpreter, "SEQUENCE"), 1234.0);
    assert_eq!(number(&mut interpreter, "AMAX(D)"), 1.0);
    let reference = interpreter.graphics.buffer().to_vec();
    interpreter
        .process_immediate(&format!("CLG OFFSCREEN:MAT D=0:{DRAW}"))
        .unwrap();
    assert!(reference == interpreter.graphics.buffer());
}
