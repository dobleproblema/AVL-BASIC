use std::fmt::Write as _;

use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

fn number(interpreter: &mut Interpreter, expression: &str) -> f64 {
    eval_expression(interpreter, expression)
        .unwrap()
        .as_number()
        .unwrap()
}

fn compare<const N: usize, const T: usize>(
    interpreter: &mut Interpreter,
    reference_command: &str,
    triangles: [[[f64; N]; 3]; T],
) {
    let mesh = interpreter.graphics.buffer().to_vec();
    assert!(number(interpreter, "AMAX(D)") > 0.0);
    let mut reference = "CLG OFFSCREEN".to_string();
    for triangle in triangles {
        write!(&mut reference, ":{reference_command}").unwrap();
        for component in triangle.into_iter().flatten() {
            write!(&mut reference, ",{component}").unwrap();
        }
    }
    reference.push_str(":MAT DIFF=D-REFZ");
    interpreter.process_immediate(&reference).unwrap();
    assert!(
        mesh == interpreter.graphics.buffer(),
        "color mismatch: {:?}",
        mesh.iter()
            .zip(interpreter.graphics.buffer())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .take(5)
            .collect::<Vec<_>>(),
    );
    assert_eq!(number(interpreter, "MAXAB(DIFF)"), 0.0);
}

#[test]
fn flat_mesh_quad_matches_two_constant_gouraud_triangles() {
    let mut interpreter = Interpreter::new();
    interpreter
        .process_immediate(
            "MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0:DIM D(639,479),REFZ(639,479),V(3,2),F(0,3),C(0,2):\
             V(0,0)=100:V(0,1)=100:V(0,2)=.25:V(1,0)=240:V(1,1)=100:V(1,2)=.5:\
             V(2,0)=240:V(2,1)=240:V(2,2)=.5:V(3,0)=100:V(3,1)=240:V(3,2)=.25:\
             F(0,1)=1:F(0,2)=2:F(0,3)=3:C(0,0)=180:C(0,1)=120:C(0,2)=60:FMESH D,V,F,C",
        )
        .unwrap();
    let a = [100.0, 100.0, 0.25, 180.0, 120.0, 60.0];
    let b = [240.0, 100.0, 0.5, 180.0, 120.0, 60.0];
    let c = [240.0, 240.0, 0.5, 180.0, 120.0, 60.0];
    let d = [100.0, 240.0, 0.25, 180.0, 120.0, 60.0];
    compare(&mut interpreter, "GTRIANGLE REFZ", [[a, b, c], [a, c, d]]);
}

#[test]
fn scene_scales_and_lights_a_flat_quad_as_one_face() {
    let mut interpreter = Interpreter::new();
    interpreter
        .program
        .load_text(
            "10 MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0:DIM D(639,479),REFZ(639,479),V(3,2),F(0,3),C(0,2)\n\
             20 V(0,0)=-1:V(0,1)=-1:V(1,0)=1:V(1,1)=-1:V(2,0)=1:V(2,1)=1:V(3,0)=-1:V(3,1)=1\n\
             30 F(0,1)=1:F(0,2)=2:F(0,3)=3:C(0,0)=180:C(0,1)=120:C(0,2)=60\n\
             40 MESHPOSE 1,0,1,0,0,0,2\n\
             50 MESHCAMERA 0,0,5,0,0,0,80,1\n\
             60 MESHLIGHT 1,0,3,.25,.5,.25\n\
             70 MAT BASE 1:FMESH D,V,F,C SCENE:MAT BASE 0\n80 END",
        )
        .unwrap();
    interpreter.run_loaded().unwrap();
    // The light is two units from the face center along its normal; the
    // brightness is exactly .25 + .5/(1 + .25*4) = .5 across both triangles.
    let a = [300.0, 200.0, 0.25, 90.0, 60.0, 30.0];
    let b = [380.0, 200.0, 0.25, 90.0, 60.0, 30.0];
    let c = [380.0, 280.0, 0.25, 90.0, 60.0, 30.0];
    let d = [300.0, 280.0, 0.25, 90.0, 60.0, 30.0];
    compare(&mut interpreter, "GTRIANGLE REFZ", [[a, b, c], [a, c, d]]);
}

const TEXTURED_SCENE: &str = "MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0:T$=\"2x2:f0202040d0403040e0e0c020\":\
     DIM D(639,479),REFZ(639,479),V(5,5),F(1,2),UV(1,2,1):\
     V(0,0)=-1:V(0,1)=-1:V(0,2)=1:V(0,5)=1:V(1,0)=1:V(1,1)=-1:V(1,2)=1:V(1,5)=1:\
     V(2,1)=1:V(2,2)=5:V(2,5)=1:F(0,1)=1:F(0,2)=2:\
     UV(0,0,0)=-.125:UV(0,0,1)=.25:UV(0,1,0)=2.125:UV(0,1,1)=.5:UV(0,2,0)=.5:UV(0,2,1)=2.25:\
     V(3,0)=1:V(3,2)=4:V(3,5)=1:V(4,0)=2:V(4,2)=4:V(4,5)=1:\
     V(5,0)=1:V(5,1)=1:V(5,2)=4:V(5,5)=1:F(1,0)=3:F(1,1)=4:F(1,2)=5:\
     MESHPOSE 0,0,0,0,0,0:MESHCAMERA 0,0,5,0,0,0,160,2:MESHLIGHT 0,0,5,.5,0,0";

#[test]
fn textured_model_clips_and_interpolates_uv_with_lighting() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(TEXTURED_SCENE).unwrap();
    interpreter
        .process_immediate("TMESH T$,D,V,F,UV SCENE")
        .unwrap();
    // Two edges cross the near plane at their midpoints. The second face
    // stays behind near. Ambient .5 supplies a constant texel multiplier.
    let midpoint_ca = [280.0, 240.0, 0.5, 0.1875, 1.25, 127.5, 127.5, 127.5];
    let a = [280.0, 200.0, 0.25, -0.125, 0.25, 127.5, 127.5, 127.5];
    let b = [360.0, 200.0, 0.25, 2.125, 0.5, 127.5, 127.5, 127.5];
    let midpoint_bc = [360.0, 240.0, 0.5, 1.3125, 1.375, 127.5, 127.5, 127.5];
    compare(
        &mut interpreter,
        "TTRIANGLE T$,REFZ",
        [[midpoint_ca, a, b], [midpoint_ca, b, midpoint_bc]],
    );
}

#[test]
fn invalid_texture_data_in_a_later_clipped_face_is_atomic() {
    for (mutation, expected) in [
        ("F(1,2)=50", ErrorCode::InvalidIndex),
        ("UV(1,2,1)=INF", ErrorCode::InvalidArgument),
    ] {
        let mut interpreter = Interpreter::new();
        interpreter.process_immediate(TEXTURED_SCENE).unwrap();
        interpreter
            .process_immediate("MAT D=.125:MOVE 11,13")
            .unwrap();
        let before = interpreter.graphics.buffer().to_vec();
        interpreter.process_immediate(mutation).unwrap();
        let error = interpreter
            .process_immediate("TMESH T$,D,V,F,UV SCENE")
            .unwrap_err();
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

#[test]
fn textured_xyz_face_uses_one_brightness_from_its_winding_and_center() {
    let mut interpreter = Interpreter::new();
    interpreter
        .process_immediate(
            "MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0:T$=\"2x2:f0202040d0403040e0e0c020\":\
             DIM D(639,479),REFZ(639,479),V(2,2),F(0,2),UV(0,2,1):\
             V(0,0)=-1:V(0,1)=-1:V(1,0)=1:V(1,1)=-1:V(2,1)=2:F(0,1)=1:F(0,2)=2:\
             UV(0,1,0)=2:UV(0,2,0)=1:UV(0,2,1)=2:\
             MESHPOSE 0,0,0,0,0,0:MESHCAMERA 0,0,4,0,0,0,160:MESHLIGHT 0,0,2,.25,.5,.25:\
             TMESH T$,D,V,F,UV SCENE",
        )
        .unwrap();
    // The light is two units along the face normal from the center. All
    // corners get .25 + .5/(1 + .25*4) = .5, even at different light distances.
    let a = [280.0, 200.0, 0.25, 0.0, 0.0, 127.5, 127.5, 127.5];
    let b = [360.0, 200.0, 0.25, 2.0, 0.0, 127.5, 127.5, 127.5];
    let c = [320.0, 320.0, 0.25, 1.0, 2.0, 127.5, 127.5, 127.5];
    compare(&mut interpreter, "TTRIANGLE T$,REFZ", [[a, b, c]]);
}
