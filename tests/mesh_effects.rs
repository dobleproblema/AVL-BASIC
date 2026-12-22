use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

fn value(vm: &mut Interpreter, expr: &str) -> f64 {
    eval_expression(vm, expr).unwrap().as_number().unwrap()
}

fn run(vm: &mut Interpreter, source: &str) {
    vm.process_immediate(source).unwrap();
}

const SETUP: &str = "MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0:DIM D(WIDTH-1,HEIGHT-1)";
const BACK: &str = "MESHID 1:FTRIANGLE D,10,10,.25,300,10,.25,10,300,.25,RGB(0,0,255)";

#[test]
fn room_imports_places_and_picks_the_furniture_and_checks_moves() {
    let mut vm = Interpreter::new();
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/3d-furniture-room.bas");
    vm.load_file(&path).unwrap();
    // Sample the tabletop in the cactus's shadow. Per-light shadows preserve
    // daylight, while the global pass also darkens the daylight contribution.
    let loop_end = vm
        .program
        .line_numbers()
        .into_iter()
        .find(|&n| {
            vm.program
                .get(n)
                .unwrap()
                .trim()
                .eq_ignore_ascii_case("GOTO MainLoop")
        })
        .expect("Room frame loop");
    vm.program
        .add_source_line(&format!("{loop_end} GOTO 9000"))
        .unwrap();
    vm.program
        .merge_text(
            "9000 MESHPROJECT Layout(7,0)+.3,Layout(7,1),Layout(7,2)+.23,SX,SY,Q\n\
         9001 Probe=Probe+1\n\
         9002 IF Probe=1 THEN InShade=TEST(SX,SY):GlobalMode=1:ShadowDirty=1:GOTO MainLoop\n\
         9003 IF Probe=2 THEN GlobalShade=TEST(SX,SY):LampOn=0:GOTO MainLoop\n\
         9004 IF Probe=3 THEN DayOnly=TEST(SX,SY):LampOn=1:Shadows=0:GOTO MainLoop\n\
         9006 Lit=TEST(SX,SY)\n\
         9008 MESHPROJECT LampX,LampY-.15,LampZ,SX,SY,Q\n\
         9010 Picked=MESHPICK(SX,SY)\n\
         9020 DX=.12:DZ=.20:GOSUB MoveChair\n\
         9030 DX=10:GOSUB MoveChair\n\
         9040 GOSUB ToggleDoor\n\
         9050 END",
        )
        .unwrap();
    vm.run_loaded().unwrap();
    assert_eq!(value(&mut vm, "InShade"), value(&mut vm, "DayOnly"));
    assert!(value(&mut vm, "GlobalShade") < value(&mut vm, "DayOnly"));
    assert!(value(&mut vm, "Lit") > value(&mut vm, "DayOnly"));
    assert_eq!(value(&mut vm, "Picked=LampID"), -1.);
    assert!((value(&mut vm, "Layout(2,1)") - 0.0184).abs() < 1e-8);
    assert!((value(&mut vm, "Layout(7,1)") - 0.5184).abs() < 1e-8);
    assert!((value(&mut vm, "Layout(1,0)") + 2.68).abs() < 1e-8);
    assert!(value(&mut vm, "DoorAngle") < 0.);
}

#[test]
fn picking_follows_depth_in_both_orders_and_clg_respects_viewport() {
    let mut vm = Interpreter::new();
    run(&mut vm, SETUP);
    assert_eq!(value(&mut vm, "MESHPICK(80,60)"), 0.);
    let front = "MESHID 7:GTRIANGLE D,20,20,.5,255,0,0,180,20,.5,0,255,0,20,180,.5,0,0,255";
    for pair in [format!("{BACK}:{front}"), format!("{front}:{BACK}")] {
        run(&mut vm, &format!("CLG OFFSCREEN:MAT D=0:{pair}"));
        assert_eq!(value(&mut vm, "MESHPICK(80,60)"), 7.);
        assert_eq!(value(&mut vm, "MESHPICK(190,60)"), 1.);
        assert_eq!(value(&mut vm, "MESHPICK(-1,60)"), 0.);
        assert_eq!(value(&mut vm, "MESHPICK(80,-1E10)"), 0.);
        run(&mut vm, "MESHID 0:GLINE D,60,60,1,1,2,3,100,60,1,4,5,6");
        assert_eq!(value(&mut vm, "MESHPICK(80,60)"), 0.);
        run(&mut vm, "ORIGIN 10,10");
        assert_eq!(value(&mut vm, "MESHPICK(70,51)"), 7.);
        run(&mut vm, "ORIGIN 0,0,0,150,150,0:CLG OFFSCREEN:ORIGIN");
        assert_eq!(value(&mut vm, "MESHPICK(80,61)"), 0.);
        assert_eq!(value(&mut vm, "MESHPICK(190,60)"), 1.);
        run(&mut vm, "MESHID OFF");
        assert_eq!(value(&mut vm, "MESHPICK(190,60)"), 0.);
    }
}

#[test]
fn rgba_threshold_skips_depth_and_id_before_lighting_and_cache_is_safe() {
    let mut vm = Interpreter::new();
    let scene = r#"DIM V(3,2),F(0,3),UV(0,3,1)
V(0,0)=-1:V(0,1)=-1:V(1,0)=1:V(1,1)=-1:V(2,0)=1:V(2,1)=1:V(3,0)=-1:V(3,1)=1
F(0,1)=1:F(0,2)=2:F(0,3)=3:UV(0,1,0)=2:UV(0,2,0)=2
MESHCAMERA 0,0,2,0,0,0,100:MESHPOSE 0,0,0,0,0,0:MESHLIGHT 0,0,0,.5,0,0
T$="2x1@RGBA:ff00007f00ff0080":MESHID 9:TMESH T$,D,V,F,UV SCENE:FRAME"#;
    let program = format!("{SETUP}\n{scene}")
        .lines()
        .enumerate()
        .map(|(i, line)| format!("{} {line}\n", (i + 1) * 10))
        .collect::<String>();
    vm.program.load_text(&program).unwrap();
    vm.run_loaded().unwrap();
    assert_eq!(value(&mut vm, "D(300,240)"), 0.);
    assert_eq!(value(&mut vm, "MESHPICK(300,240)"), 0.);
    assert_eq!(value(&mut vm, "TEST(340,240)"), 0x008000 as f64);
    assert_eq!(value(&mut vm, "MESHPICK(340,240)"), 9.);
    run(
        &mut vm,
        "MESHID 2:GLINE D,280,240,.3,1,2,3,360,240,.3,1,2,3",
    );
    assert_eq!(value(&mut vm, "MESHPICK(300,240)"), 2.);
    assert_eq!(value(&mut vm, "MESHPICK(340,240)"), 9.);
    run(&mut vm, "TRECTANGLE T$,0,0,10,10");
    assert_eq!(value(&mut vm, "TEST(2,5)"), 0x7f0000 as f64);
    assert_eq!(value(&mut vm, "TEST(8,5)"), 0x008000 as f64);
    run(&mut vm, r#"T$="1x1:ffffff":TRECTANGLE T$,0,0,10,10"#);
    assert_eq!(value(&mut vm, "TEST(5,5)"), 0xffffff as f64);
}

#[test]
fn projected_cutout_and_fog_do_not_change_depth() {
    let mut vm = Interpreter::new();
    run(&mut vm, SETUP);
    run(&mut vm, "DIM V(2,2),F(0,2),UV(0,2,1):V(1,0)=200:V(2,1)=200:F(0,1)=1:F(0,2)=2:V(0,2)=.5:V(1,2)=.5:V(2,2)=.5");
    run(
        &mut vm,
        "MESHFOG RGB(0,0,255),1,3:MESHID 8:TMESH \"1x1@RGBA:ff000000\",D,V,F,UV",
    );
    assert_eq!(value(&mut vm, "D(50,60)"), 0.);
    run(&mut vm, "TMESH \"1x1@RGBA:ff0000ff\",D,V,F,UV");
    assert_eq!(value(&mut vm, "TEST(50,60)"), 0x800080 as f64);
    assert_eq!(value(&mut vm, "D(50,60)"), 0.5);
    assert_eq!(value(&mut vm, "MESHPICK(50,60)"), 8.);
    for invalid in [
        "MESHID -1",
        "MESHID 2.5",
        "MESHID 4294967296",
        "MESHFOG 1,-1,1",
        "MESHFOG 1,4,4",
    ] {
        assert_eq!(
            vm.process_immediate(invalid).unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }
    run(
        &mut vm,
        "CLG OFFSCREEN:MAT D=0:FTRIANGLE D,0,0,.25,200,0,.25,0,200,.25,RGB(255,0,0)",
    );
    assert_eq!(value(&mut vm, "TEST(50,60)"), 255.);
    assert_eq!(value(&mut vm, "MESHPICK(50,60)"), 8.);
    run(&mut vm, "MESHFOG OFF:MAT D=0:TMESH \"1x1:ff0000\",D,V,F,UV");
    assert_eq!(value(&mut vm, "TEST(50,60)"), 0xff0000 as f64);
    run(&mut vm, "MODE 960");
    assert_eq!(value(&mut vm, "MESHPICK(50,60)"), 0.);
}
