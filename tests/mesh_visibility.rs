use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

const SETUP: &str = "MODE 640:CLG OFFSCREEN:DIM B(1,2):MESHCAMERA 0,0,5,0,0,0,100,1,8";

fn visible(vm: &mut Interpreter, min: [f64; 3], max: [f64; 3]) -> f64 {
    let [x, y, z] = min;
    let [u, v, w] = max;
    vm.process_immediate(&format!(
        "B(0,0)={x}:B(0,1)={y}:B(0,2)={z}:B(1,0)={u}:B(1,1)={v}:B(1,2)={w}"
    ))
    .unwrap();
    eval_expression(vm, "MeshVisible(b)")
        .unwrap()
        .as_number()
        .unwrap()
}

#[test]
fn rejects_each_plane_but_keeps_crossings_even_without_visible_corners() {
    let mut vm = Interpreter::new();
    vm.process_immediate(SETUP).unwrap();
    for point in [
        [-17., 0., 0.],
        [17., 0., 0.],
        [0., -13., 0.],
        [0., 13., 0.],
        [0., 0., 4.1],
        [0., 0., -3.1],
        [0., 0., 6.],
    ] {
        assert_eq!(visible(&mut vm, point, point), 0., "{point:?}");
    }
    for point in [[0., 0., 4.], [0., 0., -3.], [15.99, 11.99, 0.]] {
        assert_eq!(visible(&mut vm, point, point), -1., "{point:?}");
    }
    assert_eq!(visible(&mut vm, [-50., -50., 0.], [50., 50., 0.]), -1.);
    assert_eq!(visible(&mut vm, [-1., -1., -20.], [1., 1., 10.]), -1.);
    assert_eq!(visible(&mut vm, [15., 0., 0.], [20., 1., 0.]), -1.);
    assert_eq!(visible(&mut vm, [30., 0., -1.], [31., 1., 8.]), 0.);
}

#[test]
fn viewport_origin_scale_and_camera_orientation_match_scene_projection() {
    let mut vm = Interpreter::new();
    vm.process_immediate(SETUP).unwrap();
    vm.process_immediate("ORIGIN 7,9,0,340,260,0").unwrap();
    for (point, expected) in [
        ([0.65, 0.55, 0.], -1.),
        ([0.8, 0., 0.], 0.),
        ([0., 0.7, 0.], 0.),
    ] {
        assert_eq!(visible(&mut vm, point, point), expected);
    }
    vm.process_immediate("SCALE 0,639,0,479,0").unwrap();
    assert_eq!(visible(&mut vm, [0.8, 0.7, 0.], [0.8, 0.7, 0.]), -1.);
    vm.process_immediate("SCALE:ORIGIN:MESHCAMERA 0,0,0,1,0,0,100")
        .unwrap();
    assert_eq!(visible(&mut vm, [100., 0., 0.], [101., 1., 1.]), -1.);
    assert_eq!(visible(&mut vm, [-5., 0., 0.], [-1., 1., 1.]), 0.);
    assert_eq!(visible(&mut vm, [1., 0., 5.], [1., 1., 6.]), 0.);
}

#[test]
fn compiled_if_reads_world_bounds_with_the_current_camera_and_ignores_pose() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            "10 MODE 640:CLG OFFSCREEN:DIM V(1,2),B(1,2):V(0,0)=-1:V(1,0)=1\n\
         20 MESHPOSE 50,0,0,0,0,0:MESHBOUNDS V,B SCENE\n\
         30 MESHPOSE 500,0,0,0,0,0:MAT BASE 1\n\
         40 FOR I=0 TO 100 STEP 50\n\
         50 MESHCAMERA I,0,5,I,0,0,100\n\
         60 IF MESHVISIBLE(B) THEN N=N+1:Seen=I\n\
         70 NEXT I\n80 END",
        )
        .unwrap();
    vm.run_loaded().unwrap();
    assert_eq!(
        eval_expression(&mut vm, "N").unwrap().as_number().unwrap(),
        1.
    );
    assert_eq!(
        eval_expression(&mut vm, "Seen")
            .unwrap()
            .as_number()
            .unwrap(),
        50.
    );
}

#[test]
fn rejects_missing_camera_bad_bounds_and_non_array_arguments() {
    let mut vm = Interpreter::new();
    vm.process_immediate("DIM B(1,2),A(2,1),B$(1,2)").unwrap();
    assert_eq!(
        eval_expression(&mut vm, "MESHVISIBLE(B)").unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    vm.process_immediate("MESHCAMERA 0,0,5,0,0,0,100").unwrap();
    for (arg, code) in [
        ("A", ErrorCode::InvalidIndex),
        ("B$", ErrorCode::TypeMismatch),
        ("B(0,0)", ErrorCode::Syntax),
        ("B, B", ErrorCode::ArgumentMismatch),
    ] {
        assert_eq!(
            eval_expression(&mut vm, &format!("MESHVISIBLE({arg})"))
                .unwrap_err()
                .code,
            code,
            "{arg}"
        );
    }
    for value in ["1", "INF"] {
        vm.process_immediate(&format!("B(0,2)={value}")).unwrap();
        assert_eq!(
            eval_expression(&mut vm, "MESHVISIBLE(B)").unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }
}
