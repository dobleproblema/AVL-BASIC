use avl_basic::{ErrorCode, Interpreter};

fn run(vm: &mut Interpreter, command: &str) {
    vm.process_immediate(command)
        .unwrap_or_else(|e| panic!("{command}: {e:?}"));
}

fn canvas() -> Interpreter {
    let mut vm = Interpreter::new();
    run(&mut vm, "MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0");
    run(&mut vm, "DIM A(2,1),P(2):P(0)=2:P(1)=RGB(7,8,9):P(2)=4");
    run(&mut vm, "A(0,0)=-5:A(1,0)=.49:A(2,0)=.5");
    run(&mut vm, "A(0,1)=1:A(1,1)=1.5:A(2,1)=30");
    vm
}

#[test]
fn mat_plot_uses_xy_coordinates_clamps_rounds_and_preserves_state() {
    let mut vm = canvas();
    run(&mut vm, "INK 5:MASK 0:PENWIDTH 4:MOVE 80,90");
    run(&mut vm, "mat plot A,P,10,20,6,6");
    assert_eq!((vm.graphics.xpos(), vm.graphics.ypos()), (80., 90.));
    let red = 0xff0000;
    let mid = 0x070809;
    let blue = 0x0000ff;
    let rows = [[red, red, mid], [mid, blue, blue]];
    for y in 19..=26 {
        for x in 9..=16 {
            let expected = if (10..16).contains(&x) && (20..26).contains(&y) {
                rows[(y - 20) / 3][(x - 10) / 2]
            } else {
                0
            };
            assert_eq!(vm.graphics.test(x as f64, y as f64), expected, "{x},{y}");
        }
    }
    run(&mut vm, "MASK 255:PENWIDTH 1:PLOT 100,200");
    assert_eq!(vm.graphics.test(100., 200.), 0xffff00);
}

#[test]
fn mat_plot_base_one_ignores_borders_and_maps_real_ranges() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            r#"10 MODE 640:MAT BASE 1:DIM A(3,2),P(3)
20 P(0)=-100:P(1)=2:P(2)=4:P(3)=6
30 A(1,1)=-999:A(2,1)=15:A(3,1)=40
40 A(1,2)=90:A(2,2)=2.5:A(3,2)=-10
50 CALL DisplayField(A,P)
60 A(1,1)=2:MAT PLOT A,P,20,10,3,2:FRAME:END
100 DEF SUB DisplayField(M,Colors)
110 MAT PLOT M,Colors,1+2,MAX(1,7),3,2,-10,40
120 SUBEND"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    for (y, expected) in [
        (7., [0xff0000, 0xff, 0xff00ff]),
        (8., [0xff00ff, 0xff, 0xff0000]),
    ] {
        assert_eq!([3., 4., 5.].map(|x| vm.graphics.test(x, y)), expected);
    }
    assert_eq!(vm.graphics.test(20., 10.), 0xff);
}

#[test]
fn mat_plot_clips_without_resampling_and_honors_scale() {
    let mut vm = canvas();
    run(&mut vm, "ORIGIN 5,7,10,19,21,12:MAT PLOT A,P,2,2,12,8");
    run(&mut vm, "ORIGIN");
    for y in 7..=19 {
        for x in 7..=21 {
            let expected = match (x, y) {
                (10..=14, 12) => 0xff0000,
                (15..=18, 12) | (10, 13..=16) => 0x070809,
                (11..=18, 13..=16) => 0xff,
                _ => 0,
            };
            assert_eq!(vm.graphics.test(x as f64, y as f64), expected, "{x},{y}");
        }
    }
    run(
        &mut vm,
        "ORIGIN 9,9,20,40,60,40:SCALE 0,10,0,10:MAT PLOT A,P,1,1,3,2",
    );
    run(&mut vm, "SCALE:ORIGIN");
    assert_eq!(vm.graphics.test(22., 42.), 0xff0000);
    assert_eq!(vm.graphics.test(27., 45.), 0xff);
    assert_eq!(vm.graphics.test(28., 45.), 0);
    assert_eq!(vm.graphics.test(27., 46.), 0);
}

#[test]
fn mat_plot_checks_all_inputs_before_writing() {
    let mut vm = canvas();
    run(&mut vm, "DIM S$(2),T(1,1,1),Z(0,1):MOVE 42,75");
    let before = vm.graphics.buffer().to_vec();
    for (args, code) in [
        ("A,P,0,0,2", ErrorCode::ArgumentMismatch),
        ("A,P,0,0,2,2,1", ErrorCode::ArgumentMismatch),
        ("A,P,0,0,,2", ErrorCode::ArgumentMismatch),
        ("A(0,0),P,0,0,2,2", ErrorCode::Syntax),
        ("Absent,P,0,0,2,2", ErrorCode::Undefined),
        ("A,Absent,0,0,2,2", ErrorCode::Undefined),
        ("S$,P,0,0,2,2", ErrorCode::TypeMismatch),
        ("A,S$,0,0,2,2", ErrorCode::TypeMismatch),
        ("A,A,0,0,2,2", ErrorCode::InvalidDimensions),
        ("T,P,0,0,2,2", ErrorCode::InvalidDimensions),
        ("P,P,0,0,2,2", ErrorCode::InvalidDimensions),
        ("A,P,0,0,0,3", ErrorCode::InvalidArgument),
        ("A,P,0,0,3,-2", ErrorCode::InvalidArgument),
        ("A,P,0,0,2,2,4,4", ErrorCode::InvalidArgument),
        ("A,P,0,0,2,2,4,3", ErrorCode::InvalidArgument),
        ("A,P,0,0,2,2,0,INF", ErrorCode::InvalidArgument),
        ("A,P,0,0,2,2,-INF,1", ErrorCode::InvalidArgument),
        ("A,P,0,0,2,INF", ErrorCode::InvalidArgument),
        ("A,P,0,0,2,\"bad\"", ErrorCode::TypeMismatch),
    ] {
        let err = vm
            .process_immediate(&format!("MAT PLOT {args}"))
            .unwrap_err();
        assert_eq!(err.code, code, "{args}");
    }
    // A nonfinite source cell must be diagnosed even when downsampled away.
    run(&mut vm, "A(2,1)=INF");
    assert_eq!(
        vm.process_immediate("MAT PLOT A,P,0,0,1,1")
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
    run(&mut vm, "A(2,1)=0:P(2)=-1");
    assert_eq!(
        vm.process_immediate("MAT PLOT A,P,0,0,3,2")
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
    run(&mut vm, "MAT BASE 1");
    assert_eq!(
        vm.process_immediate("MAT PLOT Z,P,0,0,3,2")
            .unwrap_err()
            .code,
        ErrorCode::InvalidDimensions
    );
    assert_eq!(vm.graphics.buffer(), before);
    assert_eq!((vm.graphics.xpos(), vm.graphics.ypos()), (42., 75.));
}

#[test]
fn mat_plot_range_midpoint_rounds_up_even_for_extreme_finite_limits() {
    let mut vm = canvas();
    run(&mut vm, "DIM Ramp(255):MAT Ramp=2:Ramp(128)=4");
    for (value, range) in [
        ("50", "0,100"),
        ("1E-314", "0,2E-314"),
        ("0", "-1E308,1E308"),
    ] {
        run(
            &mut vm,
            &format!("A(1,0)={value}:MAT PLOT A,Ramp,0,0,3,2,{range}"),
        );
        assert_eq!(vm.graphics.test(1., 0.), 0xff, "{range}");
    }
}

#[test]
fn mat_plot_resolves_arrays_after_coordinates_and_reports_the_error_line() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            r#"10 MODE 640:MAT BASE 0:DIM M(0,0),P(0):N=0
20 ON ERROR GOTO 90
30 MAT PLOT M,P,FNSize(M),FNColors(P),2,1
40 MAT PLOT M,P,0,0,2,1,1,1
50 PRINT N:END
90 PRINT ERL:RESUME NEXT
100 DEF FNSize(A)
110 REDIM A(1,0):A(0,0)=0:A(1,0)=1:N=10*N+1:FNSize=5
120 FNEND
200 DEF FNColors(B)
210 REDIM B(1):B(0)=2:B(1)=4:N=10*N+2:FNColors=7
220 FNEND"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    assert_eq!(vm.take_output(), " 40\n 12\n");
    assert_eq!(vm.graphics.test(5., 7.), 0xff0000);
    assert_eq!(vm.graphics.test(6., 7.), 0x0000ff);
}

#[test]
fn mat_plot_downsampling_keeps_the_central_peak_and_handles_one_color() {
    let mut vm = canvas();
    run(&mut vm, "DIM M(15,9),C(0):C(0)=1:M(8,5)=2");
    run(&mut vm, "MAT PLOT M,P,0,0,6,4:MAT PLOT M,C,10,10,1,1,0,2");
    assert_eq!(vm.graphics.test(3., 2.), 0xff);
    assert_eq!(vm.graphics.test(10., 10.), 0xffffff);
    run(&mut vm, "MAT PLOT M,P,-1E9,-1E9,2E9,2E9");
    assert_eq!(vm.graphics.test(4., 4.), 0xff);
    run(&mut vm, "MAT PLOT M,C,-1E10,-1E10,2E10,2E10");
    assert_eq!(vm.graphics.test(4., 4.), 0xffffff);
}
