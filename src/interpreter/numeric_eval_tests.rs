//! Regression cases for prepared numeric expressions and their general fallbacks.
use super::*;

fn prepare(source: &str) -> Interpreter {
    let mut vm = Interpreter::new();
    vm.program.load_text(source).unwrap();
    vm.rebuild_command_cache();
    vm
}

fn block_len(vm: &Interpreter, line: i32) -> Option<u8> {
    let first = &vm.compiled_line_cache[vm.line_index_cache[&line]][0];
    match first.as_ref() {
        CachedCommand::NumericBlock { plan, .. } => Some(plan.statements),
        CachedCommand::NumericAssignment(_) => None,
        _ => panic!("expected numeric assignment on line {line}"),
    }
}

#[test]
fn isolated_assignment_requires_enough_operations_to_pay_for_a_block() {
    let mut vm = prepare(
        "10 X=2:Y=3:Z=1:Q=4:S=0\n\
         20 FOR I=1 TO 5\n\
         30 S=S+X*Y-Z+Q\n\
         40 NEXT I\n\
         50 PRINT S\n\
         60 S=S+X*Y-Z\n\
         70 PRINT S\n\
         80 END",
    );
    assert_eq!(block_len(&vm, 30), Some(1));
    assert_eq!(block_len(&vm, 60), None);
    vm.run_loaded().unwrap();
    assert_eq!(vm.take_output(), " 45\n 50\n");
}

#[test]
fn scalar_inputs_and_results_share_the_register_limit() {
    // Two inputs and 30 sums exactly fill the register file. A longer
    // expression falls back without clobbering either of the inputs.
    for (count, block) in [(30, Some(1)), (31, None)] {
        let mut vm = prepare(&format!(
            "10 S=1:I=2\n20 PRINT S\n30 S=S{}\n40 PRINT S",
            "+I".repeat(count)
        ));
        assert_eq!(block_len(&vm, 30), block);
        vm.run_loaded().unwrap();
        assert_eq!(
            vm.numeric_variables.get("S"),
            Some(&((1 + 2 * count) as f64))
        );
    }
}

#[test]
fn same_block_reads_updated_scalars_and_two_dimensional_cells() {
    let mut vm = prepare(
        "10 DIM A(2,2):X=2:Y=5\n\
         20 FOR I=1 TO 2\n\
         30 X=X+Y:Y=X*2:A(I,1)=Y:Z=A(I,1)+X:X=X+Z\n\
         40 NEXT I\n\
         50 PRINT X;Y;Z;A(1,1);A(2,1)",
    );
    assert_eq!(block_len(&vm, 30), Some(5));
    for _ in 0..2 {
        vm.run_loaded().unwrap();
        assert_eq!(vm.take_output(), " 168  84  126  14  84\n");
    }
}

#[test]
fn failed_index_or_rhs_preserves_error_order_cursor_and_destination() {
    // A bad row prevents the column from dividing by zero or creating UNUSED.
    // Assignment indexes retain BASIC's truncation rules.
    let mut vm = prepare(
        "10 ON ERROR GOTO 900\n\
         20 DIM A(2,2)\n\
         30 S=3:X=8:Y=7:Z=9\n\
         40 A(1.9,1)=S+X+Y+Z : X=A(.5,1/0) : Y=A(1,1)\n\
         50 PRINT X;Y;A(1,1)\n\
         60 A(1,1)=S+X+Y+Z/0\n\
         70 PRINT A(1,1)\n\
         80 X=A(.25,UNUSED(1)) : Z=Y+1\n\
         90 PRINT X;Z\n\
         100 END\n\
         900 PRINT ERR;ERL : RESUME NEXT",
    );
    assert_eq!(block_len(&vm, 40), Some(3));
    assert_eq!(block_len(&vm, 60), Some(1));
    vm.run_loaded().unwrap();
    assert_eq!(
        vm.take_output(),
        " 32  40\n 8  27  27\n 6  60\n 27\n 32  80\n 8  28\n"
    );
    assert!(!vm.array_exists("UNUSED"));
}

#[test]
fn cached_numeric_writes_still_notify_the_debugger() {
    let mut vm = Interpreter::new();
    let slot = CachedArraySlot::default();
    vm.assign_compiled_numeric_array_value("A", &slot, &[1, 1], 1.0)
        .unwrap();
    vm.set_debugger(Debugger::scripted([]));
    vm.assign_compiled_numeric_array_value("A", &slot, &[1, 2], 2.0)
        .unwrap();
    let err = vm
        .assign_compiled_numeric_array_value("A", &slot, &[1, 11], 3.0)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::IndexOutOfRange);
    let last = vm
        .array_ref("A")
        .unwrap()
        .last_debug_write
        .as_ref()
        .unwrap();
    assert_eq!(last.written_as, "A");
    assert_eq!(last.indexes, [1, 2]);
}

#[test]
fn prepared_subscripts_stop_at_eight_without_limiting_basic_arrays() {
    for rank in 3..=9 {
        let indexes = vec!["1"; rank].join(",");
        let cell = format!("A({indexes})");
        let expr = compile_expression(&cell).unwrap();
        assert_eq!(
            matches!(
                compile_fast_number_expr(&expr, true),
                Some(FastNumberExpr::ArrayN { .. })
            ),
            rank <= 8
        );
        let mut vm = prepare(&format!(
            "10 DIM {cell}\n20 {cell}=41\n30 S={cell}+1\n40 PRINT S"
        ));
        vm.run_loaded().unwrap();
        assert_eq!(vm.take_output(), " 42\n");
    }
    let mut vm = prepare(
        "10 ON ERROR GOTO 800\n\
         20 A(1,1,1)=44\n\
         30 FOR I=1 TO 2\n\
         40 X=A(1,.5,1/0) : Y=A(I,1,1)\n\
         50 PRINT X;Y\n\
         60 NEXT I\n\
         70 END\n\
         800 PRINT ERR;ERL:RESUME NEXT",
    );
    vm.run_loaded().unwrap();
    assert_eq!(vm.take_output(), " 32  40\n 0  44\n 32  40\n 0  0\n");
}

#[test]
fn multidimensional_slots_follow_repeated_parameter_alias_changes() {
    let mut vm = prepare(
        "10 DIM A(1,1,1),B(1,1,1)\n\
         20 A(1,1,1)=3 : B(1,1,1)=6\n\
         30 DEF SUB CHANGE(P,Q)\n\
         40 J=1 : Y=P(1,1,1) : Q(1,1,1)=Y*2 : X=P(1,1,1) : T=Q(1,1,1)+X\n\
         50 PRINT Y;X;T\n\
         60 SUBEND\n\
         70 CALL CHANGE(A,A) : CALL CHANGE(A,B) : CALL CHANGE(B,A)\n\
         80 PRINT A(1,1,1);B(1,1,1)\n\
         90 END",
    );
    vm.run_loaded().unwrap();
    assert_eq!(
        vm.take_output(),
        " 3  6  12\n 6  6  18\n 12  12  36\n 24  12\n"
    );
}

#[test]
fn cached_fn_restores_duplicate_and_absent_parameters_even_after_error() {
    let mut vm = prepare(
        "10 ON ERROR GOTO 900\n\
         20 X=99 : Z=101\n\
         30 DEF FNMIX(X,U,X,Z)=X+U/Z\n\
         40 A=FNMIX(1,6,2,3) : B=FNMIX(1,6,3,2)\n\
         50 C=FNMIX(7,9,8,0) : D=FNMIX(1,8,4,4)\n\
         60 PRINT A;B;C;D;X;Z\n\
         70 END\n\
         900 PRINT ERR;ERL;X;Z:RESUME NEXT",
    );
    vm.run_loaded().unwrap();
    assert_eq!(vm.take_output(), " 6  50  99  101\n 4  6  0  6  99  101\n");
    assert_eq!(vm.numeric_variables.get("U"), None);
    assert!(vm.function_call_stack.is_empty());
}

#[test]
fn numeric_string_calls_preserve_unicode_evaluation_order_and_errors() {
    // The computed needle changes B$. The search must use its earlier value.
    let mut vm = prepare(
        r#"10 ON ERROR GOTO 900
20 A$="é🍊水":B$=A$:C$="12.5"
30 L=LEN(A$):N=ASC(B$):P=INSTR(A$,"水"):V=VAL(C$)
40 PRINT L;N;P;V
50 H=INSTR(B$,FNCHANGE$) : PRINT H;B$
60 E=ASC("") : F=LEN(1/0,0) : G=VAL(42)
70 PRINT LEN(A$);INSTR(A$,"🍊")
80 END
100 DEF FNCHANGE$
110 B$="changed" : FNCHANGE$="水"
120 FNEND
900 PRINT ERR;ERL : RESUME NEXT"#,
    );
    vm.run_loaded().unwrap();
    assert_eq!(
        vm.take_output(),
        " 3  233  3  12.5\n 3 changed\n 26  60\n 6  60\n 5  60\n 3  2\n"
    );
}

#[test]
fn logical_conversion_matches_basic_rounding_at_half_steps_and_extremes() {
    use crate::value::{logical_round, round_half_away};
    for v in [
        0.0,
        0.5,
        1.5,
        42.5,
        2f64.powi(52),
        i64::MAX as f64,
        f64::MAX,
        f64::INFINITY,
        f64::NAN,
    ] {
        for x in [v.next_down(), v, v.next_up()] {
            for number in [x, -x] {
                assert_eq!(
                    logical_round(number),
                    round_half_away(number, 0) as i64,
                    "{number:?}"
                );
            }
        }
    }
}
