use avl_basic::expr::eval_expression;
use avl_basic::{ErrorCode, Interpreter};

const CANVAS: &str = "MODE 640:CLG OFFSCREEN:MAT BASE 0:DIM D(639,479)";
const CAMERA: &str = "MESHCAMERA 0,0,5,0,0,0,100";
const OTHER: &str = "MESHCAMERA 1,0,5,0,0,0,100";
const LIGHT: &str = "MESHLIGHT 0,0,5,.3,.7,0";

fn run(vm: &mut Interpreter, source: &str) {
    vm.process_immediate(source).unwrap();
}

fn invalid(vm: &mut Interpreter, source: &str) {
    assert_eq!(
        vm.process_immediate(source).unwrap_err().code,
        ErrorCode::InvalidArgument,
        "{source}"
    );
}

#[test]
fn compiled_map_and_use_accept_expressions_and_keep_slots_independent() {
    let mut vm = Interpreter::new();
    vm.program
        .load_text(&format!(
            "10 {CANVAS}\n\
             20 FOR I=0 TO 1:MESHCAMERA I,0,5,0,0,0,100\n\
             30 MeshShadow Map D,I+1:NEXT I\n\
             40 {LIGHT}:MeshShadow Use 1\n\
             50 MESHLIGHT ADD 1,0,5,.3,0:MESHSHADOW USE 1+1,.5+.25,1/100\n60 END"
        ))
        .unwrap();
    vm.run_loaded().unwrap();
    // Both slots are live. A recapture must use the matching lamp position.
    invalid(&mut vm, "MESHSHADOW MAP D,1");
    run(&mut vm, "MESHSHADOW MAP D,2");
    run(&mut vm, CAMERA);
    invalid(&mut vm, "MESHSHADOW MAP D,2");
    run(&mut vm, "MESHSHADOW MAP D,1");
    // Detaching the second lamp allows slot 2 to move independently.
    run(&mut vm, "MESHSHADOW USE 2,0:MESHSHADOW MAP D,2");
    run(&mut vm, OTHER);
    invalid(&mut vm, "MESHSHADOW MAP D,1");
}

#[test]
fn replacing_a_binding_or_redefining_the_primary_releases_the_old_slot() {
    let mut vm = Interpreter::new();
    run(
        &mut vm,
        &format!("{CANVAS}:{CAMERA}:MESHSHADOW MAP D,1:MESHSHADOW MAP D,2:{LIGHT}"),
    );
    run(&mut vm, "MESHSHADOW USE 1:MESHSHADOW USE 2");
    run(&mut vm, OTHER);
    run(&mut vm, "MESHSHADOW MAP D,1");
    invalid(&mut vm, "MESHSHADOW MAP D,2");
    run(&mut vm, LIGHT);
    run(&mut vm, "MESHSHADOW MAP D,2");
    invalid(&mut vm, "MESHSHADOW USE 2");
    run(&mut vm, "MESHLIGHT ADD 1,0,5,1,1:MESHSHADOW USE 2");
    run(&mut vm, LIGHT);
    run(&mut vm, CAMERA);
    run(&mut vm, "MESHSHADOW MAP D,2");
}

#[test]
fn validates_map_and_point_light_before_changing_a_binding() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    invalid(&mut vm, "MESHSHADOW MAP D,1");
    run(&mut vm, CAMERA);
    run(&mut vm, "MESHSHADOW MAP D,1");
    invalid(&mut vm, "MESHSHADOW USE 1");
    run(&mut vm, "MESHLIGHT 1,0,5,0,1,0");
    invalid(&mut vm, "MESHSHADOW USE 1");
    run(&mut vm, LIGHT);
    run(&mut vm, "MESHSHADOW USE 1");
    for source in [
        "MESHSHADOW MAP D,0",
        "MESHSHADOW MAP D,1.5",
        "MESHSHADOW MAP D,5",
        "MESHSHADOW USE 2",
        "MESHSHADOW USE 0",
        "MESHSHADOW USE 1.5",
        "MESHSHADOW USE 3",
        "MESHSHADOW USE 4",
        "MESHSHADOW USE 5",
        "MESHSHADOW USE INF",
        "MESHSHADOW USE 1,-.01",
        "MESHSHADOW USE 1,1.01",
        "MESHSHADOW USE 1,.5,-.01",
        "MESHSHADOW USE 1,.5,INF",
    ] {
        invalid(&mut vm, source);
    }
    for source in [
        "MESHSHADOW MAP D,",
        "MESHSHADOW MAP D,1,2",
        "MESHSHADOW USE",
        "MESHSHADOW USE 1,",
        "MESHSHADOW USE 1,,.02",
        "MESHSHADOW USE 1,1,0,2",
    ] {
        assert_eq!(
            vm.process_immediate(source).unwrap_err().code,
            ErrorCode::ArgumentMismatch,
            "{source}"
        );
    }
    run(&mut vm, "MESHLIGHT SUN 0,0,1,1");
    invalid(&mut vm, "MESHSHADOW USE 1");
    run(&mut vm, OTHER);
    invalid(&mut vm, "MESHSHADOW MAP D,1");
    // A failed recapture also preserves the previous map's eye.
    run(&mut vm, LIGHT);
    run(&mut vm, "MESHSHADOW USE 1");
}

#[test]
fn off_clear_and_run_release_all_light_maps_and_the_legacy_map() {
    for reset in ["MESHSHADOW OFF", "CLEAR", "RUN"] {
        let mut vm = Interpreter::new();
        run(
            &mut vm,
            &format!("{CANVAS}:{CAMERA}:MESHSHADOW MAP D:FOR I=1 TO 4:MESHSHADOW MAP D,I:NEXT I:{LIGHT}:MESHSHADOW USE 4"),
        );
        if reset == "RUN" {
            vm.program.load_text("10 END").unwrap();
            vm.run_loaded().unwrap();
        } else {
            run(&mut vm, reset);
        }
        if reset == "MESHSHADOW OFF" {
            run(&mut vm, OTHER);
            run(&mut vm, "MESHSHADOW MAP D,1");
            run(&mut vm, "MESHSHADOW OFF");
        } else {
            run(&mut vm, CANVAS);
        }
        run(&mut vm, CAMERA);
        run(&mut vm, LIGHT);
        for i in 1..=4 {
            invalid(&mut vm, &format!("MESHSHADOW USE {i}"));
        }
        invalid(&mut vm, "MESHSHADOW D,1");
    }
}

#[test]
fn contextual_names_and_the_legacy_map_remain_independent_of_light_slots() {
    let mut vm = Interpreter::new();
    run(
        &mut vm,
        "MODE 640:MAT BASE 0:DIM MAP(639,479),USE(639,479):PAPER RGB(100,120,200):CLG OFFSCREEN",
    );
    run(&mut vm, CAMERA);
    run(&mut vm, "MAP(320,240)=1:MESHSHADOW MAP MAP:MAP(320,240)=0");
    run(&mut vm, "MESHSHADOW MAP MAP,1:USE(320,240)=.5");
    run(&mut vm, "MESHSHADOW MAP ,1:MESHSHADOW USE ,0.5");
    assert_eq!(vm.graphics.buffer()[640 * (479 - 240) + 320], 0x323c64);
}

const QUAD: &str = "DIM V(3,8),F(0,3),C(0,2),UV(0,3,1):V(0,0)=-1:V(0,1)=-1:V(1,0)=1:V(1,1)=-1:\
     V(2,0)=1:V(2,1)=1:V(3,0)=-1:V(3,1)=1:F(0,1)=1:F(0,2)=2:F(0,3)=3:MAT C=100:\
     FOR I=0 TO 3:V(I,5)=1:V(I,6)=100:V(I,7)=100:V(I,8)=100:NEXT I:T$=\"1x1:ffffff\"";
const RECEIVERS: [&str; 3] = [
    "FMESH D,V,F,C SCENE",
    "GMESH D,V,F SCENE",
    "TMESH T$,D,V,F,UV SCENE",
];

fn render(vm: &mut Interpreter, lights: &str, receiver: &str) -> Vec<u32> {
    run(vm, &format!("MAT D=0:CLG OFFSCREEN:{lights}:{receiver}"));
    vm.graphics.buffer().to_vec()
}

fn center(image: &[u32], x: usize) -> u32 {
    image[640 * (479 - 240) + x]
}

#[test]
fn four_maps_attenuate_only_their_own_light_in_all_sixteen_combinations() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, CAMERA);
    run(&mut vm, "MESHPOSE 0,0,0,0,0,0:MESHFOG RGB(40,100,60),2,8");
    // Shuffle the slots and keep every map nonempty. The receiver is at
    // depth 5, so only samples with inverse depth .5 block its light.
    let lamps = [(3, 2, 0.75), (1, 4, 0.5), (4, 3, 0.25), (2, 7, 0.125)];
    for mask in 0..16 {
        let mut actual = String::new();
        let mut expected = String::new();
        for (i, (slot, tint, power)) in lamps.into_iter().enumerate() {
            let blocked = mask & (1 << i) != 0;
            let depth = if blocked { ".5" } else { ".01" };
            run(&mut vm, &format!("MAT D={depth}:MESHSHADOW MAP D,{slot}"));
            let command = if i == 0 {
                "MESHLIGHT 0,0,5,.2,"
            } else {
                ":MESHLIGHT ADD 0,0,5,"
            };
            let suffix = if i == 0 { ",0,.55," } else { ",0," };
            let reduced = if blocked { power * 0.25 } else { power };
            actual.push_str(&format!(
                "{command}{power}{suffix}{tint}:MESHSHADOW USE {slot},.75"
            ));
            expected.push_str(&format!("{command}{reduced}{suffix}{tint}"));
        }
        for receiver in RECEIVERS {
            let reference = render(&mut vm, &expected, receiver);
            let shadowed = render(&mut vm, &actual, receiver);
            assert!(reference == shadowed, "{receiver} mask={mask:04b}");
        }
    }
}

#[test]
fn four_half_covered_edges_blend_all_sixteen_states_before_rounding() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    // All four edges have half a texel of coverage at x=320.5. Clamp
    // highlights so the result differs from halving the light powers.
    run(
        &mut vm,
        "MESHCAMERA -1.03125,0,5,-1.03125,0,0,80:\
        FTRIANGLE D,0,0,.25,337,0,.25,337,500,.25:\
        FOR I=1 TO 4:MESHSHADOW MAP D,I:NEXT I:\
        MESHCAMERA 0,0,5,0,0,0,80:MESHPOSE 0,0,0,0,0,0",
    );
    // Each lamp alone saturates the receiving material. All states are
    // white (100) except the fully occluded one (20). The mean is 95.
    let mut lights = "MESHLIGHT -1.03125,0,5,.2,2,0,1:MESHSHADOW USE 1".to_string();
    for i in 2..=4 {
        lights.push_str(&format!(
            ":MESHLIGHT ADD -1.03125,0,5,2,0:MESHSHADOW USE {i}"
        ));
    }
    for receiver in RECEIVERS {
        let image = render(&mut vm, &lights, receiver);
        assert_eq!(center(&image, 318), 0x141414, "{receiver}");
        assert_eq!(center(&image, 320), 0x5f5f5f, "{receiver}");
        assert_eq!(center(&image, 322), 0x646464, "{receiver}");
    }
}

#[test]
fn sparse_slots_three_and_four_preserve_their_identity_after_rebinding() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, CAMERA);
    run(
        &mut vm,
        "MESHPOSE 0,0,0,0,0,0:MAT D=.5:MESHSHADOW MAP D,4:MAT D=.01:MESHSHADOW MAP D,3",
    );
    for receiver in RECEIVERS {
        let expected = render(
            &mut vm,
            "MESHLIGHT 0,0,5,.1,0,0,0,2:MESHLIGHT ADD 0,0,5,.7,0,4",
            receiver,
        );
        let actual = render(&mut vm, "MESHLIGHT 0,0,5,.1,.8,0,0,2:MESHSHADOW USE 4:MESHLIGHT ADD 0,0,5,.7,0,4:MESHSHADOW USE 3", receiver);
        assert!(expected == actual, "{receiver}");
    }
    run(&mut vm, OTHER);
    invalid(&mut vm, "MESHSHADOW MAP D,3");
    invalid(&mut vm, "MESHSHADOW MAP D,4");
    run(&mut vm, "MESHSHADOW USE 3,0:MESHSHADOW MAP D,3");
    invalid(&mut vm, "MESHSHADOW MAP D,4");
}

fn number(vm: &mut Interpreter, expr: &str) -> f64 {
    eval_expression(vm, expr).unwrap().as_number().unwrap()
}

#[test]
fn grazing_lights_do_not_shadow_their_own_flat_surface_at_any_map_scale() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, "MESHPOSE 0,0,0,0,0,0");
    // Both lamps see a single plane at a shallow angle, one along X and
    // the other along Y. A constant .02 bias alone leaves stripes on it.
    let red = "MESHLIGHT 3,0,.4,.15,3,0,.8,2";
    let blue = "MESHLIGHT ADD 0,-3,.4,3,0,4";
    for scale in ["1", ".75", ".5", ".25"] {
        run(&mut vm, "MESHLIGHT 0,0,0,1,0,0");
        for (slot, eye) in [(1, "3,0,.4"), (2, "0,-3,.4")] {
            run(
                &mut vm,
                &format!(
                    "MESHSHADOW SCALE {scale}:MESHCAMERA {eye},0,0,0,80:\
                     CLG OFFSCREEN:MAT D=0:FMESH D,V,F,C SCENE:MESHSHADOW MAP D,{slot}"
                ),
            );
        }
        run(&mut vm, CAMERA);
        for receiver in RECEIVERS {
            let lit = render(&mut vm, &format!("{red}:{blue}"), receiver);
            let color = center(&lit, 320);
            assert!(color >> 16 > 15 && color & 255 > 15);
            let actual = render(
                &mut vm,
                &format!("{red}:MESHSHADOW USE 1:{blue}:MESHSHADOW USE 2"),
                receiver,
            );
            assert!(lit == actual, "{receiver} with scale {scale}");
        }
    }
}

#[test]
fn one_default_binding_covers_multiple_meshes_after_switching_camera_and_pose() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, CAMERA);
    run(&mut vm, LIGHT);
    // Cover the receivers as seen by the light, then reuse D for the viewer.
    run(&mut vm, "MAT D=.5:MESHSHADOW MAP D,1:MESHSHADOW USE 1");
    run(&mut vm, "MESHCAMERA 0,0,6,0,0,0,120:MAT D=0:CLG OFFSCREEN");
    for (x, mesh) in [-3, 0, 3].into_iter().zip(RECEIVERS) {
        run(&mut vm, &format!("MESHPOSE {x},0,0,0,0,0:{mesh}"));
    }
    // The three meshes retain only ambient light (30% of RGB 100).
    for x in [260, 320, 380] {
        assert_eq!(center(vm.graphics.buffer(), x), 0x1e1e1e);
    }
}

#[test]
fn each_opaque_caster_removes_only_its_source_before_highlights_and_fog() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, "MESHLIGHT 0,0,0,1,0,0");
    // At z=1 these squares cover the full receiver at z=0 from each lamp.
    for (slot, x) in [(1, -1), (2, 1)] {
        run(
            &mut vm,
            &format!(
                "MAT D=0:CLG OFFSCREEN:MESHCAMERA {x},0,5,{x},0,0,100:\
             MESHPOSE {x}/5,0,1,0,0,0:FMESH D,V,F,C SCENE:MESHSHADOW MAP D,{slot}"
            ),
        );
    }
    run(&mut vm, CAMERA);
    run(&mut vm, "MESHPOSE 0,0,0,0,0,0");
    for receiver in RECEIVERS {
        for fog in ["MESHFOG OFF", "MESHFOG RGB(40,100,60),2,8"] {
            run(&mut vm, fog);
            for (red, blue) in [
                (1., 0.),
                (0., 1.),
                (0.5, 0.),
                (0., 0.5),
                (1., 1.),
                (0.5, 1.),
                (0., 0.),
            ] {
                let expected = render(
                    &mut vm,
                    &format!(
                        "MESHLIGHT -1,0,5,.2,{},0,.5,2:MESHLIGHT ADD 1,0,5,{},0,4",
                        1.2 * (1. - red),
                        1.2 * (1. - blue)
                    ),
                    receiver,
                );
                let actual = render(
                    &mut vm,
                    &format!(
                        "MESHLIGHT -1,0,5,.2,1.2,0,.5,2:MESHSHADOW USE 1,{red}:\
                     MESHLIGHT ADD 1,0,5,1.2,0,4:MESHSHADOW USE 2,{blue}"
                    ),
                    receiver,
                );
                let context = format!("{receiver}, {fog}, shadow strengths {red}/{blue}");
                let color = center(&actual, 320);
                if red == 1. && blue == 1. {
                    // Ambient remains, then the optional fog blends at 50%.
                    assert_eq!(
                        color,
                        if fog == "MESHFOG OFF" {
                            0x141414
                        } else {
                            0x1e3c28
                        },
                        "{context}"
                    );
                }
                assert!(actual == expected, "{context}");
            }
        }
    }
}

#[test]
fn overlapping_red_and_blue_edges_filter_each_map_independently() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    // At 80 pixels focal length and depth 5, each lamp is offset by
    // half a texel from the viewer. The shadow edges meet at x=320.5.
    run(
        &mut vm,
        "MESHCAMERA -1.03125,0,5,-1.03125,0,0,80:\
         FTRIANGLE D,0,0,.25,337,0,.25,337,500,.25:MESHSHADOW MAP D,1:MAT D=0:\
         MESHCAMERA .96875,0,5,.96875,0,0,80:\
         FTRIANGLE D,305,0,.25,700,0,.25,305,500,.25:MESHSHADOW MAP D,2:\
         MESHCAMERA 0,0,5,0,0,0,80:MESHPOSE 0,0,0,0,0,0",
    );
    for receiver in RECEIVERS {
        let actual = render(
            &mut vm,
            "MESHLIGHT -1.03125,0,5,.2,.6,0,0,2:MESHSHADOW USE 1:\
             MESHLIGHT ADD .96875,0,5,.6,0,4:MESHSHADOW USE 2",
            receiver,
        );
        for (x, red, blue) in [(318, 0., 0.6), (320, 0.3, 0.3), (322, 0.6, 0.)] {
            let expected = render(
                &mut vm,
                &format!(
                    "MESHLIGHT -1.03125,0,5,.2,{red},0,0,2:MESHLIGHT ADD .96875,0,5,{blue},0,4"
                ),
                receiver,
            );
            assert_eq!(
                center(&actual, x),
                center(&expected, x),
                "{receiver}, x={x}"
            );
        }
        // The unblocked color exceeds 255. Interpolate the unrounded
        // result before saturating it to a display color.
        let actual = render(
            &mut vm,
            "MESHLIGHT -1.03125,0,5,0,4,0,0,2:MESHSHADOW USE 1",
            receiver,
        );
        let expected = render(&mut vm, "MESHLIGHT -1.03125,0,5,0,2,0,0,2", receiver);
        assert_eq!(center(&actual, 320), center(&expected, 320), "{receiver}");
    }
}

#[test]
fn constant_ambient_at_a_half_channel_does_not_dither_in_shadow() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, CAMERA);
    run(
        &mut vm,
        "MESHPOSE 0,0,0,0,0,0:MAT D=.5:MESHSHADOW MAP D,1:\
        FOR I=0 TO 3:V(I,6)=255:V(I,7)=255:V(I,8)=255:NEXT I",
    );
    for receiver in &RECEIVERS[1..] {
        let expected = render(&mut vm, "MESHLIGHT 0,0,5,.5,0,0", receiver);
        let actual = render(
            &mut vm,
            "MESHLIGHT 0,0,5,.5,.5,0:MESHSHADOW USE 1",
            receiver,
        );
        // Every covered pixel receives .5 * 255 = 127.5, rounded to 128.
        assert_eq!(
            expected.iter().filter(|&&rgb| rgb == 0x808080).count(),
            1600
        );
        assert!(actual == expected, "{receiver}");
    }
}

#[test]
fn clipped_receiver_keeps_texture_holes_depth_ids_and_unrelated_light() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(
        &mut vm,
        "MESHCAMERA -1,0,5,-1,0,0,100:MAT D=.5:MESHSHADOW MAP D,1",
    );
    // Both horizontal edges lie outside the viewer's depth interval.
    run(
        &mut vm,
        "RAD:MESHPOSE 0,0,0,.7,0,0:MESHCAMERA 0,0,5,0,0,0,100,4.7,5.3:\
        UV(0,1,0)=2:UV(0,2,0)=2:T$=\"2x1@RGBA:ff000000aaaaaaff\":MESHID 31",
    );
    let expected = render(
        &mut vm,
        "MESHLIGHT -1,0,5,.3,0,0,0,2:MESHLIGHT SUN 0,0,1,.3,26",
        RECEIVERS[2],
    );
    run(&mut vm, "MAT REFZ=D");
    let actual = render(
        &mut vm,
        "MESHLIGHT -1,0,5,.3,.7,0,0,2:MESHSHADOW USE 1:MESHLIGHT SUN 0,0,1,.3,26",
        RECEIVERS[2],
    );
    assert!(actual == expected);
    run(&mut vm, "MAT DIFF=D-REFZ");
    assert_eq!(number(&mut vm, "MAXAB(DIFF)"), 0.);
    assert_eq!(number(&mut vm, "MESHPICK(310,240)"), 0.);
    assert_eq!(number(&mut vm, "D(310,240)"), 0.);
    assert_eq!(number(&mut vm, "MESHPICK(330,240)"), 31.);
    assert!(number(&mut vm, "D(330,240)") > 0.);
}

#[test]
fn replacing_a_bound_map_takes_effect_without_use_and_off_leaves_lights_intact() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, CAMERA);
    run(&mut vm, LIGHT);
    run(
        &mut vm,
        "MESHPOSE 0,0,0,0,0,0:MAT D=.5:MESHSHADOW MAP D,1:MESHSHADOW USE 1",
    );
    let draw = |vm: &mut Interpreter| {
        run(vm, "MAT D=0:CLG OFFSCREEN:FMESH D,V,F,C SCENE");
        center(vm.graphics.buffer(), 320)
    };
    assert_eq!(draw(&mut vm), 0x1e1e1e);
    run(&mut vm, "MAT D=0:MESHSHADOW MAP D,1");
    assert_eq!(draw(&mut vm), 0x646464);
    run(&mut vm, "MAT D=.5:MESHSHADOW MAP D,1");
    assert_eq!(draw(&mut vm), 0x1e1e1e);
    // At only .01 in front of the receiver the default .02 bias suppresses
    // the shadow. Rebinding with zero bias reveals that same occluder.
    run(&mut vm, "MAT D=1/4.99:MESHSHADOW MAP D,1");
    assert_eq!(draw(&mut vm), 0x646464);
    run(&mut vm, "MESHSHADOW USE 1,1,0");
    assert_eq!(draw(&mut vm), 0x1e1e1e);
    run(&mut vm, "MESHSHADOW OFF");
    assert_eq!(draw(&mut vm), 0x646464);
}

#[test]
fn colocated_lights_can_reassign_or_release_only_the_requested_slot() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, CAMERA);
    run(
        &mut vm,
        "MESHPOSE 0,0,0,0,0,0:MAT D=.5:MESHSHADOW MAP D,1:MESHSHADOW MAP D,2",
    );
    for action in ["MESHSHADOW USE 1", "MESHSHADOW USE 2:MESHSHADOW USE 1,0"] {
        let image = render(
            &mut vm,
            &format!(
                "MESHLIGHT 0,0,5,.2,.6,0,0,2:MESHSHADOW USE 1:MESHLIGHT ADD 0,0,5,.6,0,4:{action}"
            ),
            RECEIVERS[0],
        );
        assert_eq!(center(&image, 320), 0x501414, "{action}");
    }
}

#[test]
fn projected_single_light_matches_legacy_filter_on_a_clipped_sloping_surface() {
    let mut vm = Interpreter::new();
    run(&mut vm, CANVAS);
    run(&mut vm, QUAD);
    run(&mut vm, CAMERA);
    // Both implementations see exactly the same sparse depth map. Use a
    // cropped off-center viewport so its tile and image edges differ.
    run(
        &mut vm,
        "ORIGIN 3,2,280,391,278,201:\
        FTRIANGLE D,268,236,.31,332,209,.25,365,286,.32:\
        MESHSHADOW MAP D:MESHSHADOW MAP D,1:ORIGIN 0,0,15,615,445,18:\
        SCALE 0,639,0,479,0:MESHCAMERA 2,1,4,0,0,0,175,3.2,5.7:MESHPOSE 0,0,0,0,0,0,4",
    );
    // With only one light and zero ambient, shadowing its contribution is
    // equivalent to darkening the final pixel. Power 1 gives exactly RGB 100.
    let light = "MESHLIGHT 0,0,5,0,1,0";
    let lit = render(&mut vm, light, RECEIVERS[0]);
    run(&mut vm, "MESHSHADOW D,1");
    let expected = vm.graphics.buffer().to_vec();
    let actual = render(&mut vm, &format!("{light}:MESHSHADOW USE 1"), RECEIVERS[0]);
    assert!(expected.iter().zip(&lit).filter(|(a, b)| a != b).count() > 1000);
    assert!(expected.iter().any(|&p| p > 0 && p < 0x646464));
    assert!(actual == expected);
}
