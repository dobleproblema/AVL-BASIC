use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

const GRADIENT: &str = "GLINE D,20.5,50.5,.25,255,0,0,100.5,50.5,.75,0,0,255";

fn number(interpreter: &mut Interpreter, expression: &str) -> f64 {
    eval_expression(interpreter, expression)
        .unwrap()
        .as_number()
        .unwrap()
}

fn color(interpreter: &Interpreter, x: usize, y: usize) -> u32 {
    interpreter.graphics.buffer()[(479 - y) * 640 + x]
}

#[test]
fn cached_and_immediate_line_interpolate_rgb_and_depth() {
    let setup = "MODE 640:PAPER 0:CLG OFFSCREEN:DIM D(639,479)";
    let mut immediate = Interpreter::new();
    immediate.process_immediate(setup).unwrap();
    immediate.process_immediate(GRADIENT).unwrap();

    let mut cached = Interpreter::new();
    cached
        .program
        .load_text(&format!("10 {setup}\n20 {GRADIENT}\n30 END"))
        .unwrap();
    cached.run_loaded().unwrap();
    assert!(immediate.graphics.buffer() == cached.graphics.buffer());
    for mut interpreter in [immediate, cached] {
        assert_eq!(color(&interpreter, 20, 50), 0xff0000);
        assert_eq!(color(&interpreter, 100, 50), 0x0000ff);
        // Midpoint color is weighted by q: red 63.75, blue 191.25.
        assert_eq!(color(&interpreter, 60, 50), 0x4000bf);
        assert_eq!(number(&mut interpreter, "D(60,50)"), 0.5);
        assert_eq!(number(&mut interpreter, "XPOS"), 100.5);
        assert_eq!(number(&mut interpreter, "YPOS"), 50.5);
    }
}

#[test]
fn triangle_hides_only_the_farther_part_of_the_line() {
    let mut interpreter = Interpreter::new();
    let line = "GLINE D,10.5,40.5,.2,255,0,0,130.5,40.5,.8,0,0,255";
    // Keep the triangle depth between two line samples to avoid a depth tie.
    let triangle = "GTRIANGLE D,20,10,.503,24,140,48,120,10,.503,24,140,48,80,110,.503,24,140,48";
    interpreter
        .process_immediate(&format!(
            "MODE 640:PAPER 0:CLG OFFSCREEN:DIM D(639,479):{triangle}:{line}:MAT REFZ=D"
        ))
        .unwrap();
    let first = interpreter.graphics.buffer().to_vec();
    assert_eq!(color(&interpreter, 10, 40), 0xff0000);
    assert_eq!(color(&interpreter, 60, 40), 0x188c30);
    assert_eq!(color(&interpreter, 90, 40), 0x1c00e3);
    assert_eq!(color(&interpreter, 130, 40), 0x0000ff);
    assert!((number(&mut interpreter, "D(60,40)") - 0.503).abs() < 1e-14);
    assert!((number(&mut interpreter, "D(90,40)") - 0.6).abs() < 1e-14);
    interpreter
        .process_immediate(&format!(
            "CLG OFFSCREEN:MAT D=0:{line}:{triangle}:MAT DIFF=D-REFZ"
        ))
        .unwrap();
    assert!(first == interpreter.graphics.buffer());
    assert_eq!(number(&mut interpreter, "MAXAB(DIFF)"), 0.0);
}

#[test]
fn flat_triangle_shares_depth_with_line_in_immediate_and_cached_calls() {
    let setup = "MODE 640:PAPER 0:CLG OFFSCREEN:DIM D(639,479):INK RGB(24,140,48)";
    let line = "GLINE D,10.5,40.5,.2,255,0,0,130.5,40.5,.8,0,0,255";
    let triangle = "FTRIANGLE D,20,10,.5,120,10,.55,80,110,.48";
    let reference = "GTRIANGLE D,20,10,.5,24,140,48,120,10,.55,24,140,48,80,110,.48,24,140,48";
    let mut interpreter = Interpreter::new();
    interpreter
        .process_immediate(&format!("{setup}:{reference}:{line}:MAT REFZ=D"))
        .unwrap();
    let expected = interpreter.graphics.buffer().to_vec();
    interpreter
        .process_immediate(&format!(
            "CLG OFFSCREEN:MAT D=0:{line}:{triangle}:MAT DIFF=D-REFZ"
        ))
        .unwrap();
    assert!(interpreter.graphics.buffer() == expected);
    assert!(number(&mut interpreter, "MAXAB(DIFF)") < 1e-14);
    assert_eq!(color(&interpreter, 60, 40), 0x188c30);
    assert_eq!(color(&interpreter, 90, 40), 0x1c00e3);

    let mut cached = Interpreter::new();
    cached
        .program
        .load_text(&format!(
            "10 {setup}:INK 1\n20 {line}\n30 {triangle},\"#188c30\"\n40 END"
        ))
        .unwrap();
    cached.run_loaded().unwrap();
    assert!(cached.graphics.buffer() == expected);
    assert_eq!(number(&mut cached, "XPOS"), 80.0);
    assert_eq!(number(&mut cached, "YPOS"), 110.0);
}

#[test]
fn invalid_line_arguments_leave_color_depth_and_cursor_unchanged() {
    let mut interpreter = Interpreter::new();
    interpreter
        .process_immediate(
            "MODE 640:PAPER 0:CLG OFFSCREEN:DIM D(639,479),SMALL(2,2):MAT D=.125:MOVE 11,13",
        )
        .unwrap();
    let pixels = interpreter.graphics.buffer().to_vec();
    for (command, code) in [
        (
            "GLINE D,20,30,.5,255,0,0,120,30,1,INF,0,0",
            ErrorCode::InvalidArgument,
        ),
        (
            "GLINE D,20,30,.5,255,0,0,120,30,1E308,255,0,0",
            ErrorCode::InvalidArgument,
        ),
        (
            "GLINE SMALL,20,30,.5,255,0,0,120,30,1,255,0,0",
            ErrorCode::InvalidValue,
        ),
    ] {
        assert_eq!(
            interpreter.process_immediate(command).unwrap_err().code,
            code
        );
        assert!(pixels == interpreter.graphics.buffer());
        assert_eq!(number(&mut interpreter, "AMIN(D)"), 0.125);
        assert_eq!(number(&mut interpreter, "AMAX(D)"), 0.125);
        assert_eq!(number(&mut interpreter, "XPOS"), 11.0);
        assert_eq!(number(&mut interpreter, "YPOS"), 13.0);
    }
}
