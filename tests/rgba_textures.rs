//! RGBA images in affine texture statements. Tests go through the BASIC parser.
use avl_basic::{ErrorCode, Interpreter};

fn run(vm: &mut Interpreter, source: &str) {
    vm.process_immediate(source)
        .unwrap_or_else(|e| panic!("{source}: {e:?}"));
}

fn canvas() -> Interpreter {
    let mut vm = Interpreter::new();
    run(&mut vm, "MODE 640:PAPER 0:CLG OFFSCREEN");
    vm
}

#[test]
fn png_alpha_matches_sprite_including_global_alpha_and_reversed_uv() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("colors.png");
    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), 256, 1);
    encoder.set_color(png::ColorType::Rgba);
    let bytes: Vec<_> = (0..=255).flat_map(|a| [213, 30, 133, a]).collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&bytes)
        .unwrap();

    let mut vm = Interpreter::new();
    vm.root_dir = temp.path().to_path_buf();
    vm.current_dir = temp.path().to_path_buf();
    vm.program
        .load_text(
            r#"10 MODE 640:PAPER RGB(15,76,237):CLG OFFSCREEN
20 BLOAD "colors.png",T$ AS RGBA
30 FOR I=0 TO 2:A=I/2
40 TRECTANGLE T$,0,I*3,256,I*3+1 ALPHA A
50 TRECTANGLE T$,0,I*3+1,256,I*3+2,256,0,0,1 ALPHA A
60 SPRITE T$,0,I*3+3 ALPHA A
70 NEXT I"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    for i in 0..=2 {
        let y = f64::from(i * 3);
        for x in 0..=255 {
            let x = f64::from(x);
            let sprite = vm.graphics.test(x, y + 3.);
            assert_eq!(vm.graphics.test(x, y + 1.), sprite, "{i} {x}");
            assert_eq!(vm.graphics.test(255. - x, y + 2.), sprite, "{i} {x}");
        }
    }
    assert_eq!(vm.graphics.test(0., 7.), 0x0f4ced);
    assert_eq!(vm.graphics.test(255., 7.), 0xd51e85);
}

#[test]
fn quad_and_two_triangles_blend_once_on_the_diagonal_in_either_winding() {
    for filters in ["", "SCREEN BILINEAR ON:SCREEN MIPMAP ON:"] {
        let mut vm = canvas();
        run(&mut vm, &format!(r#"{filters}T$="1x1@RGBA:ff800080""#));
        run(
            &mut vm,
            "TQUAD T$,0,0,0,0,8,0,16,0,8,8,16,16,0,8,0,16 ALPHA .5",
        );
        run(
            &mut vm,
            "TTRIANGLE T$,8,0,0,0,16,8,16,16,16,0,16,0 ALPHA .5",
        );
        run(&mut vm, "TTRIANGLE T$,8,8,0,16,16,8,16,16,8,0,0,0 ALPHA .5");
        for x in 0..16 {
            for y in 1..=8 {
                assert_eq!(vm.graphics.test(x.into(), y.into()), 0x402000, "{x} {y}");
            }
        }
        run(&mut vm, "TRECTANGLE T$,1,1,7,6 ALPHA 0");
        assert_eq!((vm.graphics.xpos(), vm.graphics.ypos()), (1., 6.));
        assert_eq!(vm.graphics.test(4., 4.), 0x402000);
    }
}

#[test]
fn transparent_or_keyed_magenta_does_not_bleed_into_filtered_red() {
    for (image, key) in [
        ("ff0000ffff00ff00", ""),
        ("ff0000ffff00ffcc", ",RGB(255,0,255)"),
    ] {
        let mut vm = canvas();
        run(&mut vm, &format!(r#"T$="2x1@RGBA:{image}""#));
        run(&mut vm, &format!("TRECTANGLE T$,0,0,2,1{key}"));
        assert_eq!(vm.graphics.test(0., 1.), 0xff0000);
        assert_eq!(vm.graphics.test(1., 1.), 0);
        run(&mut vm, "SCREEN BILINEAR ON");
        run(&mut vm, &format!("TRECTANGLE T$,0,1,3,2{key}"));
        assert_eq!(vm.graphics.test(1., 2.), 0x800000);
        run(&mut vm, "SCREEN MIPMAP ON");
        for (y, filter) in [(3, "OFF"), (4, "ON")] {
            run(
                &mut vm,
                &format!("SCREEN BILINEAR {filter}:TRECTANGLE T$,0,0,1,{y}{key} ALPHA .5"),
            );
            assert_eq!(vm.graphics.test(0., y.into()), 0x400000);
        }
        // The same cache entry can be redrawn with a different color key.
        run(&mut vm, "TRECTANGLE T$,0,4,1,5,2");
        assert_eq!(
            vm.graphics.test(0., 5.),
            if key.is_empty() { 0 } else { 0x660066 }
        );
    }
}

#[test]
fn mipmap_keeps_partial_coverage_at_odd_sizes_and_does_not_key_synthesized_colors() {
    let mut vm = canvas();
    run(&mut vm, "SCREEN MIPMAP ON");
    run(
        &mut vm,
        r#"T$="3x1@RGBA:00ff000000ff0000ff0000c0":TRECTANGLE T$,0,0,1,1"#,
    );
    assert_eq!(vm.graphics.test(0., 1.), 0x400000);
    run(
        &mut vm,
        r#"T$="2x1@RGBA:fe0000ff000000ff":TRECTANGLE T$,1,0,2,1,RGB(127,0,0)"#,
    );
    assert_eq!(vm.graphics.test(1., 1.), 0x7f0000);
    run(
        &mut vm,
        r#"T$="4x1@RGBA:ff0000ff00ff0000ff00008000ff0000":TRECTANGLE T$,2,0,3,1"#,
    );
    assert_eq!(vm.graphics.test(2., 1.), 0x600000);
}

#[test]
fn array_expressions_edits_and_rejected_depth_forms_leave_other_draws_intact() {
    let mut vm = canvas();
    run(
        &mut vm,
        r#"DIM P$(1),D(639,479):P$(1)="1x1@RGBA:ff000040":T$=P$(1)"#,
    );
    run(&mut vm, "TRECTANGLE CROP$(P$(1),0,0,1,1),0,0,2,2");
    run(&mut vm, "TRECTANGLE T$,2,0,4,2");
    run(&mut vm, r#"MID$(T$,10,8)="00ff0080":TRECTANGLE T$,4,0,6,2"#);
    assert_eq!(
        [0., 2., 4.].map(|x| vm.graphics.test(x, 1.)),
        [0x400000, 0x400000, 0x008000]
    );
    for cmd in [
        "TTRIANGLE T$,D,0,0,1,0,0,8,0,1,1,0,8,8,1,1,1",
        "TQUAD P$(1),D,0,0,1,0,0,8,0,1,1,0,8,8,1,1,1,0,8,1,0,1",
        r#"TRECTANGLE "1x1@RGBA:ff0000xx",0,0,2,2"#,
    ] {
        assert_eq!(
            vm.process_immediate(cmd).unwrap_err().code,
            ErrorCode::InvalidValue,
            "{cmd}"
        );
    }
    assert_eq!(
        vm.process_immediate("TRECTANGLE T$,0,0,2,2 ALPHA 1.1")
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
    assert_eq!(vm.graphics.test(1., 1.), 0x400000);
}
