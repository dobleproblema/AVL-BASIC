use std::fmt::Write as _;

use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

const VERTICES: [[f64; 6]; 10] = [
    [-26.125, 9.375, 0.5, 230.0, 30.0, 80.0],
    [89.625, 15.75, 0.8, 75.0, 220.0, 10.0],
    [92.25, 85.125, 0.7, 30.0, 70.0, 230.0],
    [93.25, 15.75, 1.3, 240.0, 175.0, 30.0],
    [117.625, 103.75, 1.2, 150.0, 240.0, 50.0],
    [-26.125, 9.375, 0.5, 15.0, 185.0, 255.0],
    [89.625, 15.75, 0.8, 220.0, 40.0, 130.0],
    [92.25, 85.125, 0.7, 255.0, 245.0, 20.0],
    [105.0, 98.5, 0.9, 20.0, 255.0, 255.0],
    [114.0, 96.125, 1.1, 200.0, 200.0, 200.0],
];

// The first two faces cover identical pixels at equal depth. Later faces
// overlap or share vertices, including one with a small bounding rectangle.
const FACES: [[usize; 3]; 4] = [[0, 1, 2], [5, 6, 7], [0, 3, 4], [4, 8, 9]];

fn fixture() -> (String, String) {
    let mut setup = format!(
        "MODE 640:PAPER 0:CLG OFFSCREEN:DIM D(639,479),REFZ(639,479),V({},5),F({},2)",
        VERTICES.len() - 1,
        FACES.len() - 1,
    );
    for (index, vertex) in VERTICES.iter().enumerate() {
        for (field, value) in vertex.iter().enumerate() {
            write!(setup, ":V({index},{field})={value}").unwrap();
        }
    }

    let mut reference = String::new();
    for (face, indices) in FACES.iter().enumerate() {
        reference.push_str(":GTRIANGLE REFZ");
        for (corner, &vertex) in indices.iter().enumerate() {
            write!(setup, ":F({face},{corner})={vertex}").unwrap();
            for field in 0..6 {
                write!(reference, ",V({vertex},{field})").unwrap();
            }
        }
    }
    (setup, reference)
}

fn number(interpreter: &mut Interpreter, expression: &str) -> f64 {
    eval_expression(interpreter, expression)
        .unwrap()
        .as_number()
        .unwrap()
}

fn assert_equal_renders(settings: &str, stored: bool) {
    let (setup, reference) = fixture();
    let setup = format!("{setup}:MAT BASE 1:{settings}");
    let compare = format!(
        "MESHFRAME$=SCREEN$:MX=XPOS:MY=YPOS:CLG OFFSCREEN{reference}:\
         SAMEIMAGE=(MESHFRAME$=SCREEN$):SAMECURSOR=(MX=XPOS AND MY=YPOS):MAT BASE 0:MAT DIFF=D-REFZ"
    );
    let mesh = "GMESH D,V,F";
    let mut interpreter = Interpreter::new();
    if stored {
        interpreter
            .program
            .load_text(&format!("10 {setup}\n20 {mesh}\n30 {compare}\n40 END"))
            .unwrap();
        interpreter.run_loaded().unwrap();
    } else {
        interpreter.process_immediate(&setup).unwrap();
        interpreter.process_immediate(mesh).unwrap();
        interpreter.process_immediate(&compare).unwrap();
    }

    assert_ne!(number(&mut interpreter, "SAMEIMAGE"), 0.0);
    assert_ne!(number(&mut interpreter, "SAMECURSOR"), 0.0);
    assert!(number(&mut interpreter, "AMAX(D)") > 0.0);
    assert_eq!(number(&mut interpreter, "MAXAB(DIFF)"), 0.0);
}

#[test]
fn gouraud_mesh_matches_triangles_with_clipping_and_depth_ties() {
    assert_equal_renders("ORIGIN 7,9", false);
    assert_equal_renders("SCALE -20,160,-20,130", true);
}

#[test]
fn mesh_still_moves_cursor_to_last_vertex_when_last_face_is_skipped() {
    assert_equal_renders("ORIGIN 7,9:V(9,2)=0", false);
    assert_equal_renders("ORIGIN 7,9:V(9,2)=-1", true);
}

#[test]
fn invalid_final_face_leaves_pixels_depth_and_cursor_unchanged() {
    let (setup, _) = fixture();
    for (mutation, expected) in [
        ("F(3,2)=-1", ErrorCode::InvalidIndex),
        ("F(3,2)=.5", ErrorCode::InvalidIndex),
        ("F(3,2)=10", ErrorCode::InvalidIndex),
        ("V(9,5)=INF", ErrorCode::InvalidArgument),
        ("V(9,2)=1E308", ErrorCode::InvalidArgument),
    ] {
        let mut interpreter = Interpreter::new();
        interpreter.process_immediate(&setup).unwrap();
        interpreter
            .process_immediate("MAT D=.125:MOVE 11,13")
            .unwrap();
        let before = interpreter.graphics.buffer().to_vec();
        interpreter.process_immediate(mutation).unwrap();

        let error = interpreter.process_immediate("GMESH D,V,F").unwrap_err();
        assert_eq!(error.code, expected, "{mutation}");
        assert!(interpreter.graphics.buffer() == before, "{mutation}");
        assert_eq!(number(&mut interpreter, "AMIN(D)"), 0.125);
        assert_eq!(number(&mut interpreter, "AMAX(D)"), 0.125);
        assert_eq!(
            (interpreter.graphics.xpos(), interpreter.graphics.ypos()),
            (11.0, 13.0)
        );
    }
}
