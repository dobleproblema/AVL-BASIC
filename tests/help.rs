use avl_basic::{ErrorCode, Interpreter};

#[test]
fn help_describes_matrix_colors_and_graphics_string_dimensions() {
    let mut vm = Interpreter::new();
    for (topic, usage, detail) in [
        (
            "mat plot",
            "MAT PLOT A,palette,x,y,width,height[,low,high]",
            "MAT BASE",
        ),
        (
            "imgwidth",
            "IMGWIDTH(graphics$)",
            "width of the image in pixels",
        ),
        (
            "imgheight",
            "IMGHEIGHT(graphics$)",
            "height of the image in pixels",
        ),
    ] {
        vm.process_immediate(&format!("HELP {topic}")).unwrap();
        let output = vm
            .take_output()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(output.starts_with(usage), "{output}");
        assert!(output.contains(detail), "{output}");
    }
}

#[test]
fn help_describes_mat_print_modifiers_between_arrays() {
    let mut interpreter = Interpreter::new();
    for (topic, detail) in [
        ("MAT PRINT", "may appear between arrays"),
        ("MAT PRINT USING", "subsequent arrays"),
        ("MAT PRINT COLOR", "COLOR() selects terminal defaults"),
        ("COLOR", "PRINT or MAT PRINT items"),
    ] {
        interpreter
            .process_immediate(&format!("HELP {topic}"))
            .unwrap();
        assert!(interpreter.take_output().contains(detail), "{topic}");
    }
}

#[test]
fn help_exposes_hadamard_symbol_without_word_aliases() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate("HELP @").unwrap();
    let output = interpreter.take_output();
    assert!(output.starts_with("MAT destination = left @ right\n"));
    assert!(output.contains("Multiplies corresponding elements"));

    for alias in ["HAD", "HADAMARD"] {
        interpreter
            .process_immediate(&format!("HELP {alias}"))
            .unwrap();
        assert!(interpreter
            .take_output()
            .starts_with(&format!("No HELP entry for {alias}\n")));
    }
}

#[test]
fn help_describes_three_independent_screen_filters() {
    let mut interpreter = Interpreter::new();
    for (name, example) in [
        ("ANTIALIAS", "DRAW"),
        ("BILINEAR", "TQUAD"),
        ("MIPMAP", "SCREEN BILINEAR"),
    ] {
        interpreter
            .process_immediate(&format!("HELP SCREEN {name}"))
            .unwrap();
        let text = interpreter
            .take_output()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.starts_with(&format!("SCREEN {name} ON SCREEN {name} OFF")),
            "{text}"
        );
        assert!(text.contains("default") && text.contains(example), "{text}");
        assert!(
            text.contains("SCREEN CLOSE") && text.contains("RUN"),
            "{text}"
        );
    }
}

#[test]
fn help_describes_canvas_fullscreen_and_sync_separately() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate("HELP MODE").unwrap();
    let mode = interpreter.take_output();
    assert!(mode.contains("MODE width[,height]"));
    assert!(mode.contains("640x360"));
    interpreter.process_immediate("HELP SCREEN FULL").unwrap();
    let full = interpreter
        .take_output()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(full.starts_with("SCREEN FULL ON SCREEN FULL OFF"));
    assert!(full.contains("SCREEN FULL OFF"));
    assert!(full.contains("Alt+Enter"));
    assert!(full.contains("XWayland"));
    assert!(full.contains("physical display mode"));

    interpreter.process_immediate("HELP SCREEN GPU").unwrap();
    assert!(interpreter
        .take_output()
        .starts_with("No HELP entry for SCREEN GPU\n"));

    interpreter.process_immediate("HELP SCREEN SYNC").unwrap();
    let sync = interpreter
        .take_output()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(sync.contains("SCREEN SYNC ON"));
    assert!(sync.contains("SCREEN SYNC OFF"));
    assert!(sync.contains("default"));
    assert!(sync.contains("FRAME fps"));
    assert!(sync.contains("latency"));
    assert!(sync.contains("SCREEN CLOSE resets it"));

    interpreter.process_immediate("HELP FRAME").unwrap();
    let frame = interpreter
        .take_output()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(frame.contains("FRAME [fps]"));
    assert!(frame.contains("SCREEN SYNC"));
    assert!(frame.contains("removes the explicit FPS cap"));
}

#[test]
fn help_right_dollar_is_brief_and_complete() {
    let mut interpreter = Interpreter::new();

    interpreter.process_immediate("help right$").unwrap();

    assert_eq!(
        interpreter.take_output(),
        concat!(
            "RIGHT$(text$, length)\n",
            "  text$: string expression\n",
            "  length: nonnegative character count\n",
            "Returns the rightmost characters; zero returns an empty string.\n",
            "Related: LEFT$, MID$\n",
        )
    );
}

#[test]
fn help_fill_lists_the_cursor_color_form() {
    let mut interpreter = Interpreter::new();

    interpreter.process_immediate("HELP FILL").unwrap();

    assert!(interpreter.take_output().contains("FILL color\n"));
}

#[test]
fn help_distinguishes_data_file_channels_from_console_and_graphics() {
    let mut interpreter = Interpreter::new();

    for (topic, syntax, detail) in [
        (
            "OPEN",
            "OPEN filename$ FOR INPUT|OUTPUT|APPEND AS #channel",
            "UTF-8",
        ),
        ("CLOSE", "CLOSE [#channel[,#channel...]]", "data files"),
        ("PRINT #", "PRINT #channel,", "channel's own print column"),
        (
            "WRITE",
            "WRITE #channel[,expression...]",
            "doubled embedded quotes",
        ),
        (
            "INPUT #",
            "INPUT #channel, target1[,target2...]",
            "not BASIC expressions",
        ),
        (
            "LINE INPUT #",
            "LINE INPUT #channel, target$",
            "physical text line",
        ),
        ("EOF", "EOF(channel)", "without consuming input"),
    ] {
        interpreter
            .process_immediate(&format!("HELP {topic}"))
            .unwrap();
        let output = interpreter.take_output();
        assert!(output.starts_with(syntax), "{topic}: {output}");
        assert!(output.contains(detail), "{topic}: {output}");
    }

    interpreter.process_immediate("HELP SCREEN CLOSE").unwrap();
    assert!(interpreter.take_output().contains("graphics window"));
    interpreter.process_immediate("HELP INPUT").unwrap();
    assert!(interpreter.take_output().contains("from the console"));
    interpreter.process_immediate("HELP WRITE #").unwrap();
    assert!(interpreter.take_output().starts_with("WRITE #channel"));
}

#[test]
fn help_keeps_edit_and_debug_separate_without_becoming_a_manual() {
    let mut interpreter = Interpreter::new();

    interpreter.process_immediate("HELP EDIT").unwrap();
    let output = interpreter.take_output();

    assert!(output.starts_with("EDIT\nEDIT line\n"), "{output:?}");
    assert!(output.contains("full-screen program editor"));
    assert!(!output.contains("debugger"));
    assert!(output.contains("Related: DEBUG, LIST, RENUM\n"));
    assert!(output.lines().count() <= 6);

    interpreter.process_immediate("HELP DEBUG").unwrap();
    let output = interpreter.take_output();

    assert!(output.starts_with("DEBUG\n"), "{output:?}");
    assert!(output.contains("full-screen debugger"));
    assert!(output.contains("before the first statement"));
    assert!(!output.contains("block_size"));
    assert!(!output.contains("dirty-block"));
    assert!(output.contains("Related: EDIT, RUN\n"));
    assert!(output.lines().count() <= 4);
}

#[test]
fn help_covers_optional_routine_parameters_local_arrays_and_exact_radix_widths() {
    let mut interpreter = Interpreter::new();

    interpreter.process_immediate("HELP DEF FN").unwrap();
    assert!(interpreter
        .take_output()
        .contains("DEF FNname[(parameter,...)]"));

    interpreter.process_immediate("HELP LOCAL").unwrap();
    assert!(interpreter
        .take_output()
        .contains("LOCAL name[(bound1[,bound2...])]"));

    interpreter.process_immediate("HELP BIN$").unwrap();
    assert!(interpreter
        .take_output()
        .contains("width: optional exact bit width, truncating higher bits"));
}

#[test]
fn help_lookup_ignores_case_and_normalizes_spaces_and_aliases() {
    let mut canonical = Interpreter::new();
    canonical.process_immediate("HELP ELSEIF").unwrap();

    let mut variant = Interpreter::new();
    variant.process_immediate("hElP   else    if").unwrap();
    assert_eq!(variant.take_output(), canonical.take_output());

    let mut files = Interpreter::new();
    files.process_immediate("HELP FILES").unwrap();
    let mut alias = Interpreter::new();
    alias.process_immediate("HELP cat").unwrap();
    assert_eq!(alias.take_output(), files.take_output());

    let mut rem = Interpreter::new();
    rem.process_immediate("HELP REM").unwrap();
    let mut quote_alias = Interpreter::new();
    quote_alias.process_immediate("HELP '").unwrap();
    assert_eq!(quote_alias.take_output(), rem.take_output());
}

#[test]
fn bare_and_unknown_help_topics_have_short_guidance() {
    let mut interpreter = Interpreter::new();
    interpreter.process_immediate("HELP").unwrap();
    assert_eq!(
        interpreter.take_output(),
        concat!(
            "HELP [topic]\n",
            "Shows syntax, parameters and a short description.\n",
        )
    );

    interpreter
        .process_immediate("HELP DOES-NOT-EXIST")
        .unwrap();
    let output = interpreter.take_output();
    assert!(output.starts_with("No HELP entry for DOES-NOT-EXIST\n"));
    assert!(output.contains("Use HELP with an instruction or function name.\n"));
}

#[test]
fn banner_advertises_only_the_self_contained_help() {
    let mut interpreter = Interpreter::new();
    interpreter.print_banner();
    let banner = interpreter.take_output();
    assert!(banner.contains("Type HELP <topic> for syntax and parameters.\n"));
    assert!(!banner.contains("TOUR"));
    assert!(!banner.contains("SAMPLES"));
}

#[test]
fn help_name_remains_a_valid_variable() {
    let mut interpreter = Interpreter::new();

    interpreter.process_immediate("HELP=1").unwrap();
    interpreter.process_immediate("HELP = HELP + 1").unwrap();
    interpreter.process_immediate("PRINT HELP").unwrap();
    assert_eq!(interpreter.take_output(), " 2\n");

    interpreter.process_immediate("10 HELP = 7").unwrap();
    interpreter.process_immediate("20 PRINT HELP").unwrap();
    interpreter.process_immediate("RUN").unwrap();
    assert_eq!(interpreter.take_output(), " 7\n");
}

#[test]
fn removed_showcase_commands_are_unknown_topics_and_valid_variables() {
    for name in ["TOUR", "SAMPLES"] {
        let mut interpreter = Interpreter::new();
        let error = interpreter.process_immediate(name).unwrap_err();
        assert_eq!(error.code, ErrorCode::Syntax, "{name}");

        interpreter.process_immediate(&format!("{name}=7")).unwrap();
        interpreter
            .process_immediate(&format!("PRINT {name}"))
            .unwrap();
        assert_eq!(interpreter.take_output(), " 7\n", "{name}");

        interpreter
            .process_immediate(&format!("HELP {name}"))
            .unwrap();
        assert!(interpreter
            .take_output()
            .starts_with(&format!("No HELP entry for {name}\n")));
    }
}

#[test]
fn help_is_forbidden_inside_a_program() {
    for source in ["10 HELP", "10 HELP RIGHT$"] {
        let mut interpreter = Interpreter::new();
        interpreter.process_immediate(source).unwrap();
        let error = interpreter.process_immediate("RUN").unwrap_err();
        assert_eq!(error.code, ErrorCode::ImmediateCommand, "{source}");
    }
}

#[test]
fn help_preserves_a_stopped_program_continuation() {
    let mut interpreter = Interpreter::new();
    interpreter
        .process_immediate("10 PRINT \"BEFORE\"")
        .unwrap();
    interpreter.process_immediate("20 STOP").unwrap();
    interpreter
        .process_immediate("30 PRINT \"RESUMED\"")
        .unwrap();

    interpreter.process_immediate("RUN").unwrap();
    assert_eq!(
        interpreter.take_output(),
        "BEFORE\nLine 20. Program stopped.\n"
    );

    interpreter.process_immediate("HELP RIGHT$").unwrap();
    assert!(interpreter
        .take_output()
        .starts_with("RIGHT$(text$, length)\n"));

    interpreter.process_immediate("CONT").unwrap();
    assert_eq!(interpreter.take_output(), "RESUMED\n");
}
