use std::fmt::Write as _;

use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

const MODEL: &str = "GMESH D,V,F SCENE";

fn set_row<const N: usize>(source: &mut String, array: &str, row: usize, values: [f64; N]) {
    for (column, value) in values.into_iter().enumerate() {
        write!(source, ":{array}({row},{column})={value}").unwrap();
    }
}

fn number(interpreter: &mut Interpreter, expression: &str) -> f64 {
    eval_expression(interpreter, expression)
        .unwrap()
        .as_number()
        .unwrap()
}

fn setup(vertices: &[[f64; 9]], faces: &[[f64; 3]], focal: f64, near: f64) -> String {
    let mut source = format!(
        "MODE 640:PAPER 0:CLG OFFSCREEN:\
         DIM D(639,479),REFZ(639,479),V({},8),F({},2):\
         MESHPOSE 0,0,0,0,0,0:MESHCAMERA 0,0,5,0,0,0,{focal},{near}:MESHLIGHT 0,0,5,1,0,0",
        vertices.len() - 1,
        faces.len() - 1
    );
    for (row, vertex) in vertices.iter().enumerate() {
        set_row(&mut source, "V", row, *vertex);
    }
    for (row, face) in faces.iter().enumerate() {
        set_row(&mut source, "F", row, *face);
    }
    source
}

#[test]
fn transformed_and_lit_model_matches_projected_mesh() {
    let vertices = [
        [-1.0, -1.0, 0.0, 0.0, 0.0, 1.0, 210.0, 60.0, 90.0],
        [1.0, -1.0, 0.0, 0.0, 0.0, 1.0, 40.0, 180.0, 60.0],
        [0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 60.0, 70.0, 210.0],
    ];
    let mut source = setup(&vertices, &[[0.0, 1.0, 2.0]], 80.0, 1.0);
    source.push_str(
        ":DEG:MESHPOSE 2,0,1,0,90,0:\
         MESHCAMERA 6,0,1,2,0,1,80,1:\
         MESHLIGHT 4,0,1,.1,2,.25:\
         DIM P(2,5)",
    );
    // Rotation about Y turns +Z normals towards +X. The camera looks along
    // -X, so each vertex is at depth 4 and world -Z points screen right.
    for (row, (x, y, distance_squared)) in [
        (300.0, 220.0, 6.0_f64),
        (340.0, 220.0, 6.0),
        (320.0, 260.0, 5.0),
    ]
    .into_iter()
    .enumerate()
    {
        let brightness =
            0.1 + 2.0 * (2.0 / distance_squared.sqrt()) / (1.0 + 0.25 * distance_squared);
        let [_, _, _, _, _, _, r, g, b] = vertices[row];
        set_row(
            &mut source,
            "P",
            row,
            [x, y, 0.25, r * brightness, g * brightness, b * brightness],
        );
    }

    let mut interpreter = Interpreter::new();
    interpreter
        .program
        .load_text(&format!(
            "10 {source}\n20 MAT BASE 1\n30 {MODEL}\n\
             40 MODELIMAGE$=SCREEN$:CLG OFFSCREEN:GMESH REFZ,P,F\n\
             50 SAME=(MODELIMAGE$=SCREEN$):MAT BASE 0:MAT DIFF=D-REFZ\n60 END"
        ))
        .unwrap();
    interpreter.run_loaded().unwrap();
    assert_ne!(number(&mut interpreter, "SAME"), 0.0);
    assert_eq!(number(&mut interpreter, "AMAX(D)"), 0.25);
    assert_eq!(number(&mut interpreter, "MAXAB(DIFF)"), 0.0);
}

#[test]
fn crossing_near_plane_interpolates_rgb_and_fully_clipped_face_is_invisible() {
    let vertices = [
        [-1.0, -1.0, 2.0, 0.0, 0.0, 1.0, 240.0, 40.0, 120.0],
        [1.0, -1.0, 2.0, 0.0, 0.0, 1.0, 40.0, 240.0, 60.0],
        [0.0, 1.0, 4.0, 0.0, 0.0, 1.0, 160.0, 140.0, 200.0],
        [1.0, 0.0, 4.0, 0.0, 0.0, 1.0, 255.0, 255.0, 255.0],
        [2.0, 0.0, 4.0, 0.0, 0.0, 1.0, 255.0, 255.0, 255.0],
        [1.0, 1.0, 4.0, 0.0, 0.0, 1.0, 255.0, 255.0, 255.0],
    ];
    let mut interpreter = Interpreter::new();
    let source = setup(&vertices, &[[0.0, 1.0, 2.0], [3.0, 4.0, 5.0]], 120.0, 2.0);
    interpreter
        .process_immediate(&format!("{source}:{MODEL}"))
        .unwrap();
    let actual = interpreter.graphics.buffer().to_vec();

    // The two edges that crossed near do so at t=.5, creating a quad.
    // Draw the two reference triangles through the existing rasterizer.
    interpreter
        .process_immediate(
            "CLG OFFSCREEN:\
             GTRIANGLE REFZ,290,240,.5,200,90,160,280,200,1/3,240,40,120,360,200,1/3,40,240,60:\
             GTRIANGLE REFZ,290,240,.5,200,90,160,360,200,1/3,40,240,60,350,240,.5,100,190,130:\
             MAT DIFF=D-REFZ",
        )
        .unwrap();
    assert!(number(&mut interpreter, "AMAX(D)") > 0.4);
    assert!(number(&mut interpreter, "MAXAB(DIFF)") <= 1e-14);
    for (&actual, &expected) in actual.iter().zip(interpreter.graphics.buffer()) {
        // The clipped quad may be triangulated along either diagonal. Its
        // final RGB rounding can differ by one on a half-integer channel.
        for shift in [0, 8, 16] {
            assert!(((actual >> shift) & 255).abs_diff((expected >> shift) & 255) <= 1);
        }
    }
}

#[test]
fn invalid_index_in_fully_clipped_last_face_is_atomic() {
    let vertices = [
        [-1.0, -1.0, 0.0, 0.0, 0.0, 1.0, 255.0, 50.0, 20.0],
        [1.0, -1.0, 0.0, 0.0, 0.0, 1.0, 255.0, 50.0, 20.0],
        [0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 255.0, 50.0, 20.0],
        [-1.0, -1.0, 6.0, 0.0, 0.0, 1.0, 255.0, 50.0, 20.0],
        [1.0, -1.0, 6.0, 0.0, 0.0, 1.0, 255.0, 50.0, 20.0],
    ];
    let mut interpreter = Interpreter::new();
    let source = setup(&vertices, &[[0.0, 1.0, 2.0], [3.0, 4.0, 5.0]], 80.0, 1.0);
    interpreter
        .process_immediate(&format!("{source}:MAT D=.125:MOVE 11,13"))
        .unwrap();
    let before = interpreter.graphics.buffer().to_vec();
    let error = interpreter.process_immediate(MODEL).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidIndex);
    assert!(interpreter.graphics.buffer() == before);
    assert_eq!(number(&mut interpreter, "AMIN(D)"), 0.125);
    assert_eq!(number(&mut interpreter, "AMAX(D)"), 0.125);
    assert_eq!(
        (interpreter.graphics.xpos(), interpreter.graphics.ypos()),
        (11.0, 13.0)
    );
}
