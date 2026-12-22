use super::*;

const BAR: &str = "4x1:112233112233112233112233";
const DOT: &str = "1x1:abcdef";

#[test]
fn sprite_ids_share_the_decoded_value_until_the_last_reference_is_dropped() {
    use std::sync::Arc;
    let mut vm = crate::Interpreter::new();
    vm.process_immediate(r#"MODE 640 : A$="1x1:abcdef" : SPRITE A$,1,1,,1 : SPRITE A$,2,1,,2"#)
        .unwrap();
    let saved = Arc::downgrade(&vm.graphics.sprites[&1].image.0);
    assert!(Arc::ptr_eq(
        &vm.graphics.sprites[&1].image.0,
        &vm.graphics.sprites[&2].image.0
    ));
    vm.process_immediate(r#"A$="" : SPRITE DEL 1 : SPRITE MOVE 2,3,1"#)
        .unwrap();
    assert_eq!(saved.strong_count(), 1);
    assert!(Arc::ptr_eq(
        &vm.graphics.sprites[&2].image.0,
        &saved.upgrade().unwrap()
    ));
    assert_eq!(vm.graphics.test(3.0, 1.0), 0xabcdef);
    vm.process_immediate("SPRITE DEL 2").unwrap();
    assert!(saved.upgrade().is_none());
}

#[test]
fn sprite_source_alpha_matches_the_original_floating_point_blend() {
    for alpha in 0..=255u8 {
        for i in 0..=255u32 {
            let src = (i << 16) | ((255 - i) << 8) | 255;
            let dst = ((255 - i) << 16) | (i << 8) | i;
            assert_eq!(
                alpha::blend_rgba_pixel(src, dst, alpha),
                alpha::blend_rgb(src, dst, f64::from(alpha) / 255.0)
            );
        }
    }
}

#[test]
fn clipping_large_sprite_coordinates_preserves_the_registered_image() {
    let mut graphics = Graphics::new_canvas(8, 4);
    graphics
        .draw_sprite(BAR, 1.0, 0.0, None, Some(1), false)
        .unwrap();
    graphics.sprite_move(1, 1e15, 0.0, None).unwrap();
    assert!(graphics.owner.iter().all(|&id| id == 0));
    graphics.sprite_move(1, -2.0, 1.0, None).unwrap();
    assert_eq!(owners_at_y(&graphics, 1), [1, 1, 0, 0, 0, 0, 0, 0]);
    graphics
        .draw_sprite("0x1:", 1.0, 1.0, None, Some(1), false)
        .unwrap();
    assert!(graphics.owner.iter().all(|&id| id == 0));
}

#[test]
fn sprite_move_replaces_the_key_and_remembers_it_across_clipping() {
    let mut graphics = Graphics::new_canvas(8, 4);
    graphics
        .draw_sprite("3x1:ff00000000ff00ff00", 0.0, 0.0, Some(2), Some(1), false)
        .unwrap();
    assert_eq!(owners_at_y(&graphics, 0), [0, 1, 1, 0, 0, 0, 0, 0]);
    graphics.sprite_move(1, -20.0, 0.0, Some(4)).unwrap();
    graphics.sprite_move(1, 1.0, 1.0, None).unwrap();
    assert_eq!(owners_at_y(&graphics, 1), [0, 1, 0, 1, 0, 0, 0, 0]);
    assert_eq!(graphics.test(1.0, 1.0), 0xff0000);
    assert_eq!(graphics.test(2.0, 1.0), 0);
}

#[test]
fn clipped_rgba_rows_leave_holes_and_keep_newer_owners_when_the_view_changes() {
    let mut graphics = Graphics::new_canvas(12, 6);
    let mut sprite = String::from("16x3@RGBA:");
    for row in 0..3 {
        for col in 0..16 {
            sprite.push_str(match (row, col) {
                (0, 3..=9) | (2, 10..=14) => "aabbccff",
                (0, 11) => "11223301",
                _ => "01020300",
            });
        }
    }
    graphics.set_origin(0, 0, Some((2, 8, 5, 0))).unwrap();
    graphics
        .draw_sprite(&sprite, -4.0, 1.0, None, Some(1), false)
        .unwrap();
    assert_eq!(
        owners_at_y(&graphics, 3),
        [0, 0, 1, 1, 1, 1, 0, 1, 0, 0, 0, 0]
    );
    assert_eq!(owners_at_y(&graphics, 2), [0; 12]);
    assert_eq!(
        owners_at_y(&graphics, 1),
        [0, 0, 0, 0, 0, 0, 1, 1, 1, 0, 0, 0]
    );
    graphics
        .draw_sprite(BAR, 4.0, 3.0, None, Some(2), false)
        .unwrap();
    graphics.set_origin(0, 0, Some((0, 2, 5, 0))).unwrap();
    graphics.sprite_move(1, 12.0, 1.0, None).unwrap();
    assert_eq!(
        owners_at_y(&graphics, 3),
        [0, 0, 0, 0, 2, 2, 2, 2, 0, 0, 0, 0]
    );
    assert_eq!(owners_at_y(&graphics, 1), [0; 12]);
    graphics.sprite_delete(2);
    assert!(graphics.owner.iter().all(|&id| id == 0));
}

fn owners_at_y(graphics: &Graphics, y: usize) -> &[i32] {
    let start = (graphics.height - 1 - y) * graphics.width;
    &graphics.owner[start..start + graphics.width]
}

#[test]
fn moving_and_replacing_a_sprite_only_clear_pixels_it_still_owns() {
    let mut graphics = Graphics::new_canvas(8, 4);
    graphics
        .draw_sprite(BAR, -1.0, 2.0, None, Some(1), false)
        .unwrap();
    graphics
        .draw_sprite(DOT, 1.0, 2.0, None, Some(2), false)
        .unwrap();
    graphics.colmode(2).unwrap();
    graphics
        .draw_sprite(BAR, 0.0, 2.0, None, Some(1), true)
        .unwrap();
    assert_eq!(graphics.hitid(), 2);
    assert_eq!(owners_at_y(&graphics, 2), [1, 2, 1, 0, 0, 0, 0, 0]);

    // Releasing the first footprint must preserve the newer sprite at x=1;
    // collision mode also prevents the moved sprite from reclaiming that pixel.
    graphics.sprite_move(1, 1.0, 2.0, None).unwrap();
    assert_eq!(graphics.hitid(), 2);
    assert_eq!(owners_at_y(&graphics, 2), [0, 2, 1, 1, 1, 0, 0, 0]);
    assert_eq!(graphics.test(0.0, 2.0), 0x112233);
    assert_eq!(graphics.test(1.0, 2.0), 0xabcdef);

    graphics
        .draw_sprite(DOT, 7.0, 2.0, None, Some(1), false)
        .unwrap();
    assert_eq!(owners_at_y(&graphics, 2), [0, 2, 0, 0, 0, 0, 0, 1]);
    graphics.sprite_move(1, 20.0, 2.0, None).unwrap();
    assert_eq!(owners_at_y(&graphics, 2), [0, 2, 0, 0, 0, 0, 0, 0]);
    graphics.sprite_move(1, 2.0, 2.0, None).unwrap();
    assert_eq!(graphics.test(2.0, 2.0), 0xabcdef);
    graphics.sprite_delete(1);
    assert_eq!(owners_at_y(&graphics, 2), [0, 2, 0, 0, 0, 0, 0, 0]);
    assert!(graphics.sprite_move(1, 2.0, 2.0, None).is_err());
}

#[test]
fn partial_clear_and_delete_preserve_reassigned_pixels() {
    let mut graphics = Graphics::new_canvas(8, 4);
    graphics
        .draw_sprite(BAR, 1.0, 1.0, None, Some(1), false)
        .unwrap();
    graphics.set_origin(0, 0, Some((3, 7, 3, 0))).unwrap();
    graphics.clg();
    assert_eq!(owners_at_y(&graphics, 1), [0, 1, 1, 0, 0, 0, 0, 0]);
    graphics
        .draw_sprite(BAR, 2.0, 1.0, None, Some(2), false)
        .unwrap();
    graphics.sprite_delete(1);
    assert_eq!(owners_at_y(&graphics, 1), [0, 0, 0, 2, 2, 2, 0, 0]);
}

#[test]
fn moving_after_a_collision_reset_keeps_the_new_owners_and_the_old_mask() {
    for restore in [false, true] {
        let mut graphics = Graphics::new_canvas(8, 4);
        // Invisible uniform alpha still owns the first pixel. Source alpha
        // zero and the magenta color key leave holes in the other two.
        let masked = "3x1@RGBA:112233ff44556600ff00ffff";
        graphics
            .draw_sprite_with_alpha(masked, 1.0, 1.0, Some(6), Some(1), false, 0.0)
            .unwrap();
        assert_eq!(owners_at_y(&graphics, 1), [0, 1, 0, 0, 0, 0, 0, 0]);
        if restore {
            graphics.restore_screen(&graphics.capture_screen()).unwrap();
        } else {
            graphics.colreset();
        }
        graphics
            .draw_sprite(DOT, 1.0, 1.0, None, Some(2), false)
            .unwrap();
        graphics.sprite_move(1, 4.0, 1.0, None).unwrap();
        assert_eq!(owners_at_y(&graphics, 1), [0, 2, 0, 0, 1, 0, 0, 0]);
        assert_eq!(graphics.test(4.0, 1.0), 0);
    }
}
