use std::fmt::Write as _;

use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

const POSITIONS: [[f64; 3]; 6] = [
    [15.125, 17.375, 0.5],
    [85.625, 15.75, 0.8],
    [95.25, 85.125, 0.7],
    [12.5, 90.625, 0.4],
    [105.75, 35.625, 1.3],
    [115.625, 103.75, 1.2],
];
const TRIANGLES: [[usize; 3]; 2] = [[0, 1, 2], [0, 4, 5]];
const QUADS: [[usize; 4]; 2] = [[0, 1, 2, 3], [0, 4, 5, 2]];

fn setup<const N: usize>(faces: [[usize; N]; 2], modulated: bool) -> (String, String) {
    let last_corner = N - 1;
    let mut setup = format!(
        "MODE 640:PAPER 0:CLG OFFSCREEN:ORIGIN 7,9:T$=\"2x2:f0202040d0403040e0e0c020\":\
         DIM D(639,479),REFZ(639,479),V(5,2),F(1,{last_corner}),UV(1,{last_corner},1),LUZ(1,{last_corner},2)"
    );
    for (index, position) in POSITIONS.iter().enumerate() {
        for (coordinate, value) in position.iter().enumerate() {
            write!(setup, ":V({index},{coordinate})={value}").unwrap();
        }
    }

    let primitive = if N == 3 { "TTRIANGLE" } else { "TQUAD" };
    let mut reference = String::new();
    for (face, vertices) in faces.iter().enumerate() {
        write!(reference, ":{primitive} T$,REFZ").unwrap();
        for (corner, &vertex) in vertices.iter().enumerate() {
            // The common vertex 0 has different UV and light data on each face.
            let u = (corner as f64 + face as f64) * 0.625;
            let v = (corner as f64 - face as f64) * 0.875;
            write!(
                setup,
                ":F({face},{corner})={vertex}:UV({face},{corner},0)={u}:UV({face},{corner},1)={v}"
            )
            .unwrap();
            write!(
                reference,
                ",V({vertex},0),V({vertex},1),V({vertex},2),UV({face},{corner},0),UV({face},{corner},1)"
            )
            .unwrap();
            if modulated {
                for (channel, value) in [240 - face * 90, 90 + corner * 30, 180].iter().enumerate()
                {
                    write!(setup, ":LUZ({face},{corner},{channel})={value}").unwrap();
                    write!(reference, ",LUZ({face},{corner},{channel})").unwrap();
                }
            }
        }
    }
    setup.push_str(":MAT BASE 1");
    (setup, reference)
}

fn number(interpreter: &mut Interpreter, expression: &str) -> f64 {
    eval_expression(interpreter, expression)
        .unwrap()
        .as_number()
        .unwrap()
}

fn assert_equal_renders<const N: usize>(faces: [[usize; N]; 2], modulated: bool, skip_last: bool) {
    let (mut setup, reference) = setup(faces, modulated);
    if skip_last {
        setup.push_str(":V(5,2)=0");
    }
    let mesh = if modulated {
        "TMESH T$,D,V,F,UV,LUZ"
    } else {
        "TMESH T$,D,V,F,UV"
    };
    let compare = format!(
        "MESHFRAME$=SCREEN$:MX=XPOS:MY=YPOS:CLG OFFSCREEN{reference}:\
         SAMEIMAGE=(MESHFRAME$=SCREEN$):SAMECURSOR=(MX=XPOS AND MY=YPOS):MAT BASE 0:MAT DIFF=D-REFZ"
    );
    for stored in [false, true] {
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
        assert_eq!(number(&mut interpreter, "ABSUM(DIFF)"), 0.0);
    }
}

#[test]
fn indexed_triangles_match_opaque_calls_in_immediate_and_stored_programs() {
    assert_equal_renders(TRIANGLES, false, false);
}

#[test]
fn indexed_quads_preserve_face_corner_uv_and_light_across_shared_vertices() {
    assert_equal_renders(QUADS, true, false);
    assert_equal_renders(QUADS, true, true);
}

#[test]
fn invalid_input_in_the_last_face_leaves_pixels_depth_and_cursor_unchanged() {
    let (setup, _) = setup(QUADS, true);
    for (mutation, expected) in [
        ("F(1,3)=6", Some(ErrorCode::InvalidIndex)),
        ("F(1,3)=.5", Some(ErrorCode::InvalidIndex)),
        ("UV(1,2,0)=1.7976931348623157E308", Some(ErrorCode::InvalidArgument)),
        ("UV(1,3,1)=INF", Some(ErrorCode::InvalidArgument)),
        ("LUZ(1,3,2)=INF", Some(ErrorCode::InvalidArgument)),
        ("REDIM UV(1,3,0)", None),
    ] {
        let mut interpreter = Interpreter::new();
        interpreter.process_immediate(&setup).unwrap();
        interpreter
            .process_immediate("MAT BASE 0:MAT D=.125:MOVE 11,13")
            .unwrap();
        let before = interpreter.graphics.buffer().to_vec();
        interpreter.process_immediate(mutation).unwrap();

        let error = interpreter
            .process_immediate("TMESH T$,D,V,F,UV,LUZ")
            .unwrap_err();
        if let Some(expected) = expected {
            assert_eq!(error.code, expected, "{mutation}");
        }
        assert!(interpreter.graphics.buffer() == before, "{mutation}");
        assert_eq!(number(&mut interpreter, "AMIN(D)"), 0.125);
        assert_eq!(number(&mut interpreter, "AMAX(D)"), 0.125);
        assert_eq!(
            (interpreter.graphics.xpos(), interpreter.graphics.ypos()),
            (11.0, 13.0)
        );
    }
}
