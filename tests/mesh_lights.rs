use avl_basic::{ErrorCode, Interpreter};

const SCENE: &str =
    "MODE 640:PAPER 0:CLG OFFSCREEN:MAT BASE 0:DIM D(639,479),V(3,8),F(0,3),C(0,2),UV(0,3,1):\
    V(0,0)=-1:V(0,1)=-1:V(1,0)=1:V(1,1)=-1:V(2,0)=1:V(2,1)=1:V(3,0)=-1:V(3,1)=1:\
    F(0,1)=1:F(0,2)=2:F(0,3)=3:MAT C=100:MESHPOSE 0,0,0,0,0,0:MESHCAMERA 0,0,5,0,0,0,100";

fn draw(interpreter: &mut Interpreter, command: &str) -> u32 {
    interpreter
        .process_immediate(&format!("MAT D=0:CLG OFFSCREEN:{command}"))
        .unwrap();
    interpreter.graphics.buffer()[640 * (479 - 240) + 320]
}

#[test]
fn primary_replaces_extra_lights_and_ambient_is_counted_once() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(SCENE).unwrap();
    interpreter
        .process_immediate(
            "MESHLIGHT 0,0,2,.2,.5,.25,0,RGB(255,0,0):\
             MESHLIGHT ADD 0,0,1,.5,1,26:MESHLIGHT SUN 0,0,9,.75,4",
        )
        .unwrap();
    // Both point lights contribute .25. The directional light contributes .75.
    assert_eq!(draw(&mut interpreter, "FMESH D,V,F,C SCENE"), 0x2d2d5f);
    interpreter
        .process_immediate("MESHLIGHT 0,0,2,.2,.5,.25")
        .unwrap();
    assert_eq!(draw(&mut interpreter, "FMESH D,V,F,C SCENE"), 0x2d2d2d);
}

#[test]
fn compiled_lights_shade_flat_gouraud_and_textured_faces_with_one_highlight_curve() {
    let mut interpreter = Interpreter::new();
    interpreter
        .program
        .load_text(&format!(
            "10 {SCENE}\n\
             20 FOR I=0 TO 3:V(I,5)=1:V(I,6)=100:V(I,7)=100:V(I,8)=100:NEXT I\n\
             30 T$=\"1x1:ffffff\"\n\
             40 MESHLIGHT 0,0,0,0,0,0,.5\n\
             50 FOR I=1 TO 2:MeshLight Sun 0,0,1,.5,2:NEXT I\n\
             60 MESHLIGHT SUN 0,0,-1,1\n\
             70 END"
        ))
        .unwrap();
    interpreter.run_loaded().unwrap();
    for command in [
        "FMESH D,V,F,C SCENE",
        "GMESH D,V,F SCENE",
        "TMESH T$,D,V,F,UV SCENE",
    ] {
        assert_eq!(draw(&mut interpreter, command), 0x4b0000, "{command}");
    }
}

#[test]
fn light_modifiers_preserve_first_coordinate_expressions_and_negative_positions() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(SCENE).unwrap();
    interpreter.process_immediate("ADD=1:SUN=-1").unwrap();
    for expr in ["ADD - 1", "SUN +1", "SUN + 1", "ADD * 0", "ADD MOD 1"] {
        interpreter
            .process_immediate(&format!("MESHLIGHT {expr},0,2,.1,.5,0"))
            .unwrap();
        assert_eq!(
            draw(&mut interpreter, "FMESH D,V,F,C SCENE"),
            0x3c3c3c,
            "{expr}"
        );
    }
    interpreter
        .process_immediate("MESHLIGHT ADD -1,0,1,.5,0,RGB(255,0,0)")
        .unwrap();
    assert_eq!(draw(&mut interpreter, "FMESH D,V,F,C SCENE"), 0x5f3c3c);
}

#[test]
fn invalid_light_updates_leave_the_whole_light_set_intact() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate(SCENE).unwrap();
    for command in ["MESHLIGHT SUN 0,1,0,1", "MESHLIGHT ADD 0,1,0,1,1"] {
        assert_eq!(
            interpreter.process_immediate(command).unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }
    interpreter
        .process_immediate("ADD=0:SUN=0:MESHLIGHT ADD ,SUN,2,.1,.5,0:MESHLIGHT ADD 0,0,1,.25,0")
        .unwrap();
    for command in [
        "MESHLIGHT SUN 0,0,0,1",
        "MESHLIGHT SUN 0,0,1,-1",
        "MESHLIGHT ADD 0,1,0,1,-1",
        "MESHLIGHT ADD 0,1,0,1,0,16777216",
        "MESHLIGHT 0,1,0,.2,1,0,0,-1",
    ] {
        assert_eq!(
            interpreter.process_immediate(command).unwrap_err().code,
            ErrorCode::InvalidArgument,
            "{command}"
        );
        assert_eq!(draw(&mut interpreter, "FMESH D,V,F,C SCENE"), 0x555555);
    }
}
