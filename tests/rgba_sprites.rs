use avl_basic::{ErrorCode, Interpreter};
use std::fs::File;

#[test]
fn sprite_ids_keep_their_image_when_the_source_or_its_binding_changes() {
    let mut basic = Interpreter::new();
    basic
        .program
        .load_text(
            r#"10 MODE 640 : PAPER 0 : CLG OFFSCREEN : DIM Pic$(1)
20 A$="1x1:ff0000" : Pic$(1)="1x1@RGBA:00ff0080" : Calls=0
30 SPRITE A$,1,1,,1 : SPRITE Pic$(FNIndex()),2,1,,2
40 MID$(A$,5,6)="0000ff" : CALL Repaint(Pic$)
50 SPRITE A$,3,1 : SPRITE Pic$(1),4,1
60 SPRITE MOVE 1,5,1 : SPRITE MOVE 2,6,1
70 SPRITE HITTEST Pic$(FNIndex()),5,1,,1 : SPRITE MOVE 1,7,1
80 PRINT Calls : END
100 DEF FNIndex()
110 Calls=Calls+1 : FNIndex=1
120 FNEND
200 DEF SUB Repaint(Frames$)
210 Frames$(1)="1x1:abcdef"
220 SUBEND"#,
        )
        .unwrap();
    basic.run_loaded().unwrap();
    assert_eq!(basic.take_output(), " 2\n");
    let row = (basic.graphics.height - 2) * basic.graphics.width;
    assert_eq!(
        &basic.graphics.buffer()[row + 1..row + 8],
        &[0xff0000, 0x008000, 0x0000ff, 0xabcdef, 0xff0000, 0x008000, 0xff0000]
    );
}

#[test]
fn sprite_snapshots_the_source_before_evaluating_coordinates() {
    let mut basic = Interpreter::new();
    basic
        .program
        .load_text(
            r#"10 MODE 640 : S$="1x1:ff0000" : DIM Tile$(1) : Tile$(1)=S$
20 SPRITE S$,FNChange(),1,,3 : SPRITE S$,2,1
30 SPRITE Tile$(1),FNChangeCell(),1,,4 : SPRITE Tile$(1),4,1
40 SPRITE MOVE 3,5,1 : SPRITE MOVE 4,6,1 : END
100 DEF FNChange()
110 S$="1x1:0000ff" : FNChange=1
120 FNEND
200 DEF FNChangeCell()
210 Tile$(1)="1x1:00ff00" : FNChangeCell=3
220 FNEND"#,
        )
        .unwrap();
    basic.run_loaded().unwrap();
    let row = (basic.graphics.height - 2) * basic.graphics.width;
    assert_eq!(
        &basic.graphics.buffer()[row + 1..row + 7],
        &[0xff0000, 0x0000ff, 0xff0000, 0x00ff00, 0xff0000, 0xff0000]
    );
}

#[test]
fn bad_sprite_sources_preserve_argument_order_and_the_registered_image() {
    let mut basic = Interpreter::new();
    basic
        .process_immediate(r#"MODE 640 : S$="1x1:abcdef" : SPRITE S$,1,1,,7 : S$="bad""#)
        .unwrap();
    for (source, error) in [
        ("SPRITE S$,1/0,1,,7", ErrorCode::DivisionByZero),
        ("SPRITE S$,1,1,,7 ALPHA 2", ErrorCode::InvalidArgument),
        ("SPRITE S$,1,1,,7", ErrorCode::InvalidValue),
        ("SPRITE 9,1/0,1,,7", ErrorCode::TypeMismatch),
    ] {
        assert_eq!(basic.process_immediate(source).unwrap_err().code, error);
    }
    basic.process_immediate("SPRITE MOVE 7,3,1").unwrap();
    assert_eq!(basic.graphics.test(3.0, 1.0), 0xabcdef);
}

#[test]
fn bload_rgba_and_crop_use_the_image_coordinates_and_keep_all_channels() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("atlas AS RGBA.png");
    let mut encoder = png::Encoder::new(File::create(path).unwrap(), 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    let rgba = [
        255, 0, 0, 0, 0, 255, 0, 128, 0, 0, 255, 255, 255, 255, 255, 64,
    ];
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&rgba)
        .unwrap();

    let mut basic = Interpreter::new();
    basic.root_dir = temp.path().to_path_buf();
    basic.current_dir = temp.path().to_path_buf();
    for line in [
        "10 BLOAD \"atlas AS RGBA.png\",Atlas$ as rgba",
        "20 BLOAD \"atlas AS RGBA.png\",Legacy$",
        "30 DIM Tile$(1) : Tile$(0)=CROP$(Atlas$,1,0,1,2)",
        "40 PRINT Tile$(0) : PRINT CROP$(Legacy$,0,1,2,1)",
        "45 PRINT IMGWIDTH(Atlas$);IMGHEIGHT(Legacy$);IMGWIDTH(Tile$(0));IMGHEIGHT(Tile$(0))",
        "50 BSAVE \"crop.png\",Tile$(0)",
    ] {
        basic.process_immediate(line).unwrap();
    }
    basic.run_loaded().unwrap();
    assert_eq!(
        basic.take_output(),
        "1x2@RGBA:00ff0080ffffff40\n2x1:0000ffffffff\n 2  2  1  2\n"
    );

    let decoder = png::Decoder::new(File::open(temp.path().join("crop.png")).unwrap());
    let mut reader = decoder.read_info().unwrap();
    let mut bytes = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut bytes).unwrap();
    assert_eq!(
        (info.width, info.height, info.color_type),
        (1, 2, png::ColorType::Rgba)
    );
    assert_eq!(
        &bytes[..info.buffer_size()],
        &[0, 255, 0, 128, 255, 255, 255, 64]
    );
}

#[test]
fn image_dimensions_accept_expressions_and_reject_invalid_images() {
    let mut vm = Interpreter::new();
    vm.process_immediate("MODE 640,360").unwrap();
    vm.process_immediate("W=imgwidth(SCREEN$):H=ImgHeight(SPRITE$(5,7,9,13))")
        .unwrap();
    vm.process_immediate(r#"DIM T$(2,1):T$(1,0)="2x1@RGBA:0123456789ABCDEF""#)
        .unwrap();
    vm.process_immediate("PRINT W;H;IMGWIDTH(CROP$(T$(1,0),0,0,1,1));2*IMGHEIGHT(T$(1,0))")
        .unwrap();
    assert_eq!(vm.take_output(), " 640  7  1  2\n");
    for function in ["IMGWIDTH", "IMGHEIGHT"] {
        for (arg, code) in [
            ("", ErrorCode::ArgumentMismatch),
            ("T$(1,0),1", ErrorCode::ArgumentMismatch),
            ("10", ErrorCode::TypeMismatch),
            ("T$(3,1)", ErrorCode::IndexOutOfRange),
            ("T$(1.5,0)", ErrorCode::InvalidIndex),
            ("T$(0,0)", ErrorCode::InvalidValue),
            (r#""0x1:""#, ErrorCode::InvalidValue),
            (r#""1x1:zzzzzz""#, ErrorCode::InvalidValue),
            (r#""2x1@RGBA:ff112233""#, ErrorCode::InvalidValue),
            (r#""9999999999999999999x5:""#, ErrorCode::InvalidValue),
        ] {
            let cmd = format!("PRINT {function}({arg})");
            assert_eq!(vm.process_immediate(&cmd).unwrap_err().code, code, "{cmd}");
        }
    }
}

#[test]
fn dimensions_follow_mutation_rebinding_and_the_current_mat_base() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(
            r#"10 M$="1x2:ff000000ff00":DIM Pic$(2):MAT Pic$=M$
20 PRINT IMGWIDTH(M$);IMGHEIGHT(Pic$(1,0))
30 CALL Show("3x1:aaaaaabbbbbbcccccc",Pic$)
40 PRINT IMGWIDTH(M$);IMGHEIGHT(M$);IMGWIDTH(Pic$(1))
50 MID$(M$,1,3)="2x1":MAT BASE 1
60 PRINT IMGWIDTH(M$);IMGHEIGHT(M$);IMGWIDTH(Pic$(1,1))
70 MAT Pic$=M$:PRINT IMGHEIGHT(Pic$(1)):END
100 DEF SUB Show(M$,P$)
110 PRINT IMGWIDTH(M$);IMGHEIGHT(M$):P$(1)=M$
120 SUBEND"#,
        )
        .unwrap();
    vm.run_loaded().unwrap();
    assert_eq!(vm.take_output(), " 1  2\n 3  1\n 1  2  3\n 2  1  3\n 1\n");
    for (mutation, image) in [
        (r#"MID$(M$,5,1)="z""#, "M$"),
        ("REDIM Pic$(0):REDIM Pic$(1)", "Pic$(1)"),
    ] {
        vm.process_immediate(mutation).unwrap();
        let err = vm
            .process_immediate(&format!("PRINT IMGWIDTH({image})"))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidValue, "{mutation}");
    }
}

#[test]
fn crop_and_bload_validate_geometry_format_and_destination() {
    let mut basic = Interpreter::new();
    basic.process_immediate("S$=\"2x1:112233445566\"").unwrap();
    for (source, expected) in [
        ("T$=CROP$(S$,-1,0,1,1)", ErrorCode::InvalidArgument),
        ("T$=CROP$(S$,0,0,1.5,1)", ErrorCode::InvalidArgument),
        ("T$=CROP$(S$,0,0,0,1)", ErrorCode::InvalidArgument),
        ("T$=CROP$(S$,1,0,2,1)", ErrorCode::InvalidArgument),
        ("T$=CROP$(S$,0,0,1)", ErrorCode::ArgumentMismatch),
        ("T$=CROP$(\"bad\",0,0,1,1)", ErrorCode::InvalidValue),
        ("BLOAD \"missing.png\" AS RGBA", ErrorCode::ArgumentMismatch),
        ("BLOAD \"missing.png\",S$ AS RGBX", ErrorCode::Syntax),
    ] {
        assert_eq!(
            basic.process_immediate(source).unwrap_err().code,
            expected,
            "{source}"
        );
    }
}

#[test]
fn rgba_sprite_without_a_color_key_keeps_its_id_and_visual_opacity() {
    let mut basic = Interpreter::new();
    for source in [
        "MODE 640 : PAPER 0 : CLG OFFSCREEN : COLMODE 2",
        "S$=\"2x1@RGBA:ff000000ff000080\" : P$=\"1x1:ffffff\"",
        "SPRITE S$,5,5,,17 ALPHA .5",
        "SPRITE HITTEST P$,5,5,,22",
    ] {
        basic.process_immediate(source).unwrap();
    }
    assert_eq!(basic.graphics.hitsprite(), 0);
    basic
        .process_immediate("SPRITE HITTEST P$,6,5,,22")
        .unwrap();
    assert_eq!(basic.graphics.hitid(), 17);
    basic.process_immediate("SPRITE MOVE 17,8,5").unwrap();
    let row = (basic.graphics.height - 1 - 5) * basic.graphics.width;
    assert_eq!(basic.graphics.buffer()[row + 8], 0);
    assert_eq!(basic.graphics.buffer()[row + 9], 0x400000);

    basic
        .process_immediate("SPRITE MOVE 17,11,5 ALPHA 0 : SPRITE HITTEST P$,12,5,,22")
        .unwrap();
    assert_eq!(basic.graphics.buffer()[row + 12], 0);
    assert_eq!(basic.graphics.hitid(), 17);
}
