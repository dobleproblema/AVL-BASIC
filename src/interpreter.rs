mod alpha_ops;
mod array_expr;
mod audio_commands;
mod color_lut;
mod debug_arrays;
mod fused_leaves;
pub(crate) mod profile;
mod gouraud_ops;
mod imports;
mod local_array_pool;
mod mat_blocked;
mod mat_elimination;
#[cfg(test)]
mod mat_blocked_tests;
mod mat_compiled;
#[cfg(test)]
mod mat_compiled_tests;
mod mat_divide;
mod mat_plot;
mod mat_product;
#[cfg(target_arch = "x86_64")]
mod mat_rng_avx2;
mod mat_solve;
mod mat_stats;
mod mat_subarrays;
mod mat_transpose;
mod mesh_ops;
#[cfg(test)]
mod mouse_wheel_tests;
mod numeric_block;
#[cfg(test)]
mod numeric_eval_tests;
#[cfg(any(test, all(target_os = "windows", target_arch = "x86_64")))]
mod pack_validation;
mod packed_files;
#[cfg(test)]
mod presentation_tests;
mod string_array;
mod string_variables;
mod sub_bindings;
#[cfg(test)]
mod sub_call_cache_tests;
#[cfg(test)]
mod symbolic_jump_tests;
mod texture_ops;
#[cfg(test)]
mod texture_ops_tests;
#[cfg(test)]
mod texture_transparency_tests;

use alpha_ops::compile_alpha_clause;
pub(crate) use alpha_ops::can_end_expression;
pub(crate) use mesh_ops::mesh_light_modifier;
use gouraud_ops::{CompiledFlatTriangle, CompiledGouraud, CompiledGouraudLine};
use imports::{import_argument, is_import_alias, ActiveModule, ImportDeclaration, ImportedModule};
use local_array_pool::LocalArrayPool;
use mat_compiled::CompiledMatAssignment;
use mat_plot::CompiledMatPlot;
use mat_subarrays::{CopyReference, MatPrintSource};
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub(crate) use pack_validation::validate_pack;
use string_variables::StringVariables;
use sub_bindings::{SubBindingPlan, SubCallBindings};
use mesh_ops::{
    CompiledMeshEffect, CompiledMeshQuery, CompiledMeshShadow, MeshShadowMap, ActiveMeshScene,
    CompiledFlatMesh, CompiledGouraudMesh, CompiledMeshSettings, CompiledTexturedMesh,
    MeshSettingsKind,
};
use texture_ops::{
    compile_textured_quad_statement, compile_textured_triangle_statement, CompiledTexturedQuad,
    CompiledTexturedTriangle,
};

use crate::audio::{cpc::Note as SoundNote, AudioSystem};
use crate::console;
use crate::data_files::{self, DataFiles, FileMode};
use crate::debugger::{
    DebugAction, DebugArrayKind, DebugArrayPin, DebugArraySummary, DebugArrayWindow,
    DebugArrayWindowRequest, DebugDataSnapshot, DebugEditTarget, DebugFrameKind, DebugLocation,
    DebugPauseAccess, DebugPauseReason, DebugSnapshot, DebugStackFrame, DebugStatementTarget,
    DebugTimerSnapshot, DebugValue, DebugVariable, Debugger,
};
use crate::error::{BasicError, BasicResult, ErrorCode, StaticErrorDetail};
use crate::expr::{
    call_pure_function, checked_number, compile_expression, eval_compiled, eval_compiled_number,
    is_pi_constant_name, is_zero_arg_function, split_arguments, ArrayOrCallKind, BinaryOp,
    EvalContext, Expr, UnaryOp,
};
use crate::fonts::FontKind;
use crate::graphics::{rgb_number, GraphStroke, Graphics, SpriteImage, Texture};
use crate::help;
use crate::keyboard::{BACKSPACE, DELETE, END, ENTER, ESCAPE, HOME, LEFT, RIGHT};
use crate::language;
use crate::lexer::{split_command_ranges, split_commands, split_top_level, strip_comment};
use crate::program::Program;
use crate::reserved::{
    is_reserved_identifier_name, is_reserved_uppercase_identifier_name, uppercase_name,
};
use crate::using_format::{format_using, valid_using_format};
use crate::value::{format_basic_number, logical_round, round_half_away, Value};
use crate::window::{
    focus_console_window, focus_console_window_for_debugger, GraphicsInputEvent, GraphicsWindow,
    MouseSnapshot, MouseWheelEvent,
};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::fs;
use std::hash::{BuildHasherDefault, Hasher};
use std::io::{self, BufRead, IsTerminal, Write};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type FastHashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<FastHasher>>;

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const PRINT_ZONE_DEFAULT_ENV: &str = "AVL_BASIC_PRINT_ZONE_DEFAULT";
const PRINT_ZONE_DEFAULT: usize = 22;
const PRINT_ZONE_MIN: usize = 1;
const PRINT_ZONE_MAX: usize = 255;
const MAT_PRINT_CELL_GAP: &str = "  ";
const DEBUG_ABORT_DETAIL: &str = "__AVL_DEBUG_ABORT__";
const DEBUG_RESTART_DETAIL: &str = "__AVL_DEBUG_RESTART__";

mod debug_navigation;

#[derive(Debug, Clone)]
struct FastHasher(u64);

impl Default for FastHasher {
    fn default() -> Self {
        Self(FNV_OFFSET_BASIS)
    }
}

impl Hasher for FastHasher {
    fn write(&mut self, bytes: &[u8]) {
        let mut hash = self.0;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        self.0 = hash;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

const UNRESOLVED_NUMERIC_SLOT: usize = usize::MAX;
static NEXT_NUMERIC_TABLE_ID: AtomicU64 = AtomicU64::new(1);
const UNRESOLVED_ARRAY_SLOT: usize = usize::MAX;
static NEXT_ARRAY_TABLE_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_SUB_CATALOG_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
struct CachedNumericSlot {
    table_id: Cell<u64>,
    index: Cell<usize>,
}

impl Default for CachedNumericSlot {
    fn default() -> Self {
        Self {
            table_id: Cell::new(0),
            index: Cell::new(UNRESOLVED_NUMERIC_SLOT),
        }
    }
}

#[derive(Debug)]
struct NumericSlot {
    value: f64,
    present: bool,
}

#[derive(Debug)]
struct NumericVariables {
    table_id: u64,
    names: FastHashMap<String, usize>,
    slots: Vec<NumericSlot>,
}

impl Default for NumericVariables {
    fn default() -> Self {
        Self {
            table_id: NEXT_NUMERIC_TABLE_ID.fetch_add(1, Ordering::Relaxed),
            names: FastHashMap::default(),
            slots: Vec::new(),
        }
    }
}

impl NumericVariables {
    #[inline]
    fn slot_for_name(&mut self, name: &str) -> usize {
        if let Some(index) = self.names.get(name).copied() {
            return index;
        }
        let index = self.slots.len();
        self.names.insert(name.to_string(), index);
        self.slots.push(NumericSlot {
            value: 0.0,
            present: false,
        });
        index
    }

    #[inline(always)]
    fn resolve_cached_slot(&mut self, name: &str, cache: &CachedNumericSlot) -> usize {
        if cache.table_id.get() == self.table_id {
            let index = cache.index.get();
            if index != UNRESOLVED_NUMERIC_SLOT {
                return index;
            }
        }
        let index = self.slot_for_name(name);
        cache.table_id.set(self.table_id);
        cache.index.set(index);
        index
    }

    #[inline(always)]
    fn get_cached(&mut self, name: &str, cache: &CachedNumericSlot) -> Option<f64> {
        let index = self.resolve_cached_slot(name, cache);
        let slot = &self.slots[index];
        slot.present.then_some(slot.value)
    }

    #[inline(always)]
    fn get_cached_or_zero(&mut self, name: &str, cache: &CachedNumericSlot) -> f64 {
        let index = self.resolve_cached_slot(name, cache);
        self.slots[index].value
    }

    #[inline(always)]
    fn insert_cached(&mut self, name: &str, cache: &CachedNumericSlot, value: f64) -> usize {
        let index = self.resolve_cached_slot(name, cache);
        let slot = &mut self.slots[index];
        slot.value = value;
        slot.present = true;
        index
    }

    #[inline(always)]
    fn get_resolved_or_zero(&self, index: usize) -> f64 {
        self.slots[index].value
    }

    #[inline(always)]
    fn insert_resolved(&mut self, index: usize, value: f64) {
        let slot = &mut self.slots[index];
        slot.value = value;
        slot.present = true;
    }

    #[inline(always)]
    fn add_to_slot(&mut self, index: usize, delta: f64) -> f64 {
        let slot = &mut self.slots[index];
        if slot.present {
            slot.value += delta;
        } else {
            slot.value = delta;
            slot.present = true;
        }
        slot.value
    }

    #[inline]
    fn get(&self, name: &str) -> Option<&f64> {
        let index = self.names.get(name).copied()?;
        let slot = &self.slots[index];
        slot.present.then_some(&slot.value)
    }

    #[inline]
    fn get_mut(&mut self, name: &str) -> Option<&mut f64> {
        let index = self.names.get(name).copied()?;
        let slot = &mut self.slots[index];
        slot.present.then_some(&mut slot.value)
    }

    #[inline]
    fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    fn insert(&mut self, name: String, value: f64) -> Option<f64> {
        let index = self.slot_for_name(&name);
        let slot = &mut self.slots[index];
        let previous = slot.present.then_some(slot.value);
        slot.value = value;
        slot.present = true;
        previous
    }

    fn remove(&mut self, name: &str) -> Option<f64> {
        let index = self.names.get(name).copied()?;
        let slot = &mut self.slots[index];
        let previous = slot.present.then_some(slot.value);
        // Ordinary numeric reads return the stored value directly. Keep an
        // absent slot at +0 while retaining presence for FN and LOCAL checks.
        slot.value = 0.0;
        slot.present = false;
        previous
    }

    fn clear(&mut self) {
        self.table_id = NEXT_NUMERIC_TABLE_ID.fetch_add(1, Ordering::Relaxed);
        self.names.clear();
        self.slots.clear();
    }

    fn iter(&self) -> impl Iterator<Item = (&str, f64)> {
        self.names.iter().filter_map(|(name, index)| {
            let slot = &self.slots[*index];
            slot.present.then_some((name.as_str(), slot.value))
        })
    }
}

#[derive(Debug, Clone)]
struct CachedArraySlot {
    table_id: Cell<u64>,
    index: Cell<usize>,
}

impl Default for CachedArraySlot {
    fn default() -> Self {
        Self {
            table_id: Cell::new(0),
            index: Cell::new(UNRESOLVED_ARRAY_SLOT),
        }
    }
}

#[derive(Debug)]
struct ArrayVariables {
    table_id: u64,
    names: FastHashMap<String, usize>,
    slots: Vec<Option<ArrayValue>>,
}

impl Default for ArrayVariables {
    fn default() -> Self {
        Self {
            table_id: NEXT_ARRAY_TABLE_ID.fetch_add(1, Ordering::Relaxed),
            names: FastHashMap::default(),
            slots: Vec::new(),
        }
    }
}

impl ArrayVariables {
    #[inline]
    fn slot_for_name(&mut self, name: &str) -> usize {
        if let Some(index) = self.names.get(name).copied() {
            return index;
        }
        let index = self.slots.len();
        self.names.insert(name.to_string(), index);
        self.slots.push(None);
        index
    }

    #[inline(always)]
    fn cached_slot_index(&self, cache: &CachedArraySlot) -> Option<usize> {
        if cache.table_id.get() == self.table_id {
            let index = cache.index.get();
            if index != UNRESOLVED_ARRAY_SLOT {
                return Some(index);
            }
        }
        None
    }

    #[inline(always)]
    fn bind_cached_slot(&mut self, name: &str, cache: &CachedArraySlot) -> usize {
        let index = self.slot_for_name(name);
        cache.table_id.set(self.table_id);
        cache.index.set(index);
        index
    }

    #[inline(always)]
    fn resolve_cached_slot(&mut self, name: &str, cache: &CachedArraySlot) -> usize {
        if let Some(index) = self.cached_slot_index(cache) {
            index
        } else {
            self.bind_cached_slot(name, cache)
        }
    }

    #[cfg(test)]
    #[inline(always)]
    fn get_cached(&mut self, name: &str, cache: &CachedArraySlot) -> Option<&ArrayValue> {
        let index = self.resolve_cached_slot(name, cache);
        self.slots[index].as_ref()
    }

    #[cfg(test)]
    #[inline(always)]
    fn insert_cached(
        &mut self,
        name: &str,
        cache: &CachedArraySlot,
        value: ArrayValue,
    ) -> Option<ArrayValue> {
        let index = self.resolve_cached_slot(name, cache);
        self.slots[index].replace(value)
    }

    #[inline(always)]
    fn get_resolved(&self, index: usize) -> Option<&ArrayValue> {
        self.slots[index].as_ref()
    }

    #[inline(always)]
    fn get_resolved_mut(&mut self, index: usize) -> Option<&mut ArrayValue> {
        self.slots[index].as_mut()
    }

    #[inline(always)]
    fn insert_resolved(&mut self, index: usize, value: ArrayValue) -> Option<ArrayValue> {
        let mut value = value;
        if let Some(previous) = &mut self.slots[index] {
            value.debug_binding_id.set(previous.debug_binding_id.get());
            previous.remember_debug_array_before();
            value.debug_before = std::mem::take(&mut previous.debug_before);
        }
        self.slots[index].replace(value)
    }

    #[inline]
    fn get(&self, name: &str) -> Option<&ArrayValue> {
        let index = self.names.get(name).copied()?;
        self.slots[index].as_ref()
    }

    #[inline]
    fn get_mut(&mut self, name: &str) -> Option<&mut ArrayValue> {
        let array = self.get_cell_mut(name)?;
        array.remember_debug_array_before();
        Some(array)
    }

    #[inline]
    fn get_cell_mut(&mut self, name: &str) -> Option<&mut ArrayValue> {
        let index = self.names.get(name).copied()?;
        self.slots[index].as_mut()
    }

    #[inline]
    fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    fn insert(&mut self, name: String, value: ArrayValue) -> Option<ArrayValue> {
        let index = self.slot_for_name(&name);
        self.insert_resolved(index, value)
    }

    fn remove(&mut self, name: &str) -> Option<ArrayValue> {
        let index = self.names.get(name).copied()?;
        self.slots[index].take()
    }

    fn clear(&mut self) {
        self.table_id = NEXT_ARRAY_TABLE_ID.fetch_add(1, Ordering::Relaxed);
        self.names.clear();
        self.slots.clear();
    }

    fn invalidate_cached_slots(&mut self) {
        // Alias changes can make a source name point at a different existing slot.
        self.table_id = NEXT_ARRAY_TABLE_ID.fetch_add(1, Ordering::Relaxed);
    }

    fn iter(&self) -> impl Iterator<Item = (&str, &ArrayValue)> {
        self.names.iter().filter_map(|(name, index)| {
            self.slots[*index]
                .as_ref()
                .map(|array| (name.as_str(), array))
        })
    }
}

fn default_print_zone() -> usize {
    std::env::var(PRINT_ZONE_DEFAULT_ENV)
        .ok()
        .and_then(|raw| raw.parse::<usize>().ok())
        .filter(|zone| (PRINT_ZONE_MIN..=PRINT_ZONE_MAX).contains(zone))
        .unwrap_or(PRINT_ZONE_DEFAULT)
}

const AVL_BASIC_LANGUAGE_VERSION: &str = env!("CARGO_PKG_VERSION");
const ACTIVE_GRAPHICS_WINDOW_PUMP_INTERVAL: Duration = Duration::from_millis(2);
const STALE_GRAPHICS_WINDOW_PUMP_INTERVAL: Duration = Duration::from_secs(1);
const FRAME_DRIVEN_PUMP_CHECK_SKIP: u8 = 64;
const RUNTIME_POLL_COMMAND_SKIP: u8 = 31;
const SOUND_EVENT_POLL_INTERVAL: Duration = Duration::from_millis(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    End,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DebugHookControl {
    Run,
    Relocate(Cursor),
    Abort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DebugWaitCommand {
    Pause,
    Frame,
}

fn debug_abort_error() -> BasicError {
    BasicError::new(ErrorCode::KeyboardInterrupt).with_detail(DEBUG_ABORT_DETAIL)
}

fn is_debug_abort_error(error: &BasicError) -> bool {
    error.detail.as_deref() == Some(DEBUG_ABORT_DETAIL)
}

fn normalize_debug_abort(result: BasicResult<RunOutcome>) -> BasicResult<RunOutcome> {
    if result.as_ref().err().is_some_and(is_debug_abort_error) {
        Ok(RunOutcome::End)
    } else {
        result
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrintDestination<'a> {
    Console(Option<PrintStyle<'a>>),
    Graphics,
    File(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PrintStyle<'a> {
    sequence: &'a str,
    has_background: bool,
    escape_generation: u64,
}

#[derive(Default)]
struct PrintModifiers {
    using_format: Option<String>,
    color_sequence: Option<String>,
    background: Option<String>,
    escape_generation: u64,
}

struct MatPrintBlock {
    rows: Vec<String>,
    has_columns: bool,
    wide: bool,
    color_sequence: Option<String>,
    has_background: bool,
    separator: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputDestination {
    Console,
    Graphics,
}

#[derive(Debug, Default)]
struct GraphicsLineEditor {
    characters: Vec<char>,
    cursor: usize,
}

impl GraphicsLineEditor {
    fn apply(&mut self, event: GraphicsInputEvent) -> bool {
        match event {
            GraphicsInputEvent::Character(ch) => {
                self.characters.insert(self.cursor, ch);
                self.cursor += 1;
            }
            GraphicsInputEvent::Special(ENTER) => return true,
            GraphicsInputEvent::Special(ESCAPE) => {
                self.characters.clear();
                self.cursor = 0;
            }
            GraphicsInputEvent::Special(BACKSPACE) => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.characters.remove(self.cursor);
                }
            }
            GraphicsInputEvent::Special(DELETE) => {
                if self.cursor < self.characters.len() {
                    self.characters.remove(self.cursor);
                }
            }
            GraphicsInputEvent::Special(LEFT) => {
                self.cursor = self.cursor.saturating_sub(1);
            }
            GraphicsInputEvent::Special(RIGHT) => {
                self.cursor = (self.cursor + 1).min(self.characters.len());
            }
            GraphicsInputEvent::Special(HOME) => self.cursor = 0,
            GraphicsInputEvent::Special(END) => self.cursor = self.characters.len(),
            GraphicsInputEvent::Special(_) => {}
        }
        false
    }

    fn viewport(&self, width: usize, show_cursor: bool) -> (String, usize) {
        let width = width.max(1);
        let required = self.cursor + usize::from(show_cursor);
        let start = required.saturating_sub(width);
        let text = self
            .characters
            .iter()
            .skip(start)
            .take(width)
            .collect::<String>();
        (text, self.cursor - start)
    }

    fn into_string(self) -> String {
        self.characters.into_iter().collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Cursor {
    line_idx: usize,
    cmd_idx: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GosubFrame {
    return_cursor: Cursor,
    return_plan: Option<Rc<RetainedLinePlan>>,
    // IF frames below this depth belong to suspended callers. Source ranges
    // alone cannot identify them when calls are nested or recursive.
    if_depth: usize,
    for_depth: usize,
    while_depth: usize,
}

#[derive(Debug)]
struct RetainedLinePlan {
    line: i32,
    source: Rc<str>,
    commands: Rc<[Rc<CachedCommand>]>,
    metadata: Vec<ExecutionMetadata>,
}

impl PartialEq for RetainedLinePlan {
    fn eq(&self, other: &Self) -> bool {
        self.line == other.line && Rc::ptr_eq(&self.commands, &other.commands)
    }
}

impl Eq for RetainedLinePlan {}

#[derive(Debug)]
struct CachedExecutionFailure {
    error: BasicError,
    retry: Cursor,
    next: Cursor,
}

#[derive(Debug, Clone)]
struct ForFrame {
    var: Rc<str>,
    var_slot: usize,
    end: f64,
    step: f64,
    resume: Cursor,
    call_depth: usize,
}

#[derive(Debug, Clone)]
struct WhileFrame {
    expr: Rc<CompiledNumberExpr>,
    header: Cursor,
    resume: Cursor,
    call_depth: usize,
}

#[derive(Debug, Clone)]
struct CompiledFor {
    var: Rc<str>,
    var_slot: CachedNumericSlot,
    start: CompiledNumberExpr,
    end: CompiledNumberExpr,
    step: Option<CompiledNumberExpr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MatOrientation {
    Normal,
    Row,
    Col,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IfBranchKind {
    ElseIf,
    Else,
    EndIf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CachedStructureKind {
    IfStart,
    ElseIf,
    Else,
    EndIf,
    For,
    Next,
    While,
    Wend,
}

#[derive(Debug, Clone)]
struct IfBranch {
    cursor: Cursor,
    kind: IfBranchKind,
}

#[derive(Debug, Clone)]
enum MatExprValue {
    Scalar(Value),
    Matrix(ArrayValue),
}

#[derive(Debug, Clone)]
struct NumericMatrix {
    rows: usize,
    cols: usize,
    data: Vec<f64>,
}

#[derive(Debug, Clone)]
struct BasicTimer {
    number: i32,
    interval: Duration,
    next_fire: Instant,
    target: i32,
    repeat: bool,
    active: bool,
}

#[derive(Debug, Clone, Copy)]
struct TimerInterruptState {
    priority: i32,
    interrupts_enabled: bool,
}

#[derive(Debug)]
struct ArrayValue {
    dims: Vec<usize>,
    data: ArrayData,
    last_debug_write: Option<DebugArrayWrite>,
    debug_before: std::rc::Weak<RefCell<debug_arrays::DebugArrayBefore>>,
    // Assigned lazily when a paused debugger pins this storage.
    debug_binding_id: Cell<u64>,
}

impl Clone for ArrayValue {
    fn clone(&self) -> Self {
        Self {
            dims: self.dims.clone(),
            data: self.data.clone(),
            last_debug_write: self.last_debug_write.clone(),
            debug_before: Default::default(),
            debug_binding_id: Cell::new(0),
        }
    }
}

#[derive(Debug, Clone)]
struct DebugArrayWrite {
    written_as: String,
    indexes: Vec<i32>,
}

#[derive(Debug, Clone)]
enum ArrayData {
    Number(Vec<f64>),
    Str(string_array::StringArray),
}

impl ArrayValue {
    fn new(name: &str, dims: Vec<usize>) -> Self {
        let len = dims.iter().map(|d| d + 1).product();
        let data = if name.ends_with('$') {
            ArrayData::Str(vec![String::new(); len].into())
        } else {
            ArrayData::Number(vec![0.0; len])
        };
        Self {
            dims,
            data,
            last_debug_write: None,
            debug_before: Default::default(),
            debug_binding_id: Cell::new(0),
        }
    }

    // Validate allocation once when creating an array. Existing indexed reads
    // and writes do not repeat these dimension or capacity checks.
    fn try_new(name: &str, dims: Vec<usize>) -> BasicResult<Self> {
        let len = Self::checked_data_len(&dims)?;
        let data = if name.ends_with('$') {
            len.checked_mul(std::mem::size_of::<String>())
                .filter(|bytes| *bytes <= isize::MAX as usize)
                .ok_or_else(|| BasicError::new(ErrorCode::Overflow))?;
            let mut values = Vec::new();
            values
                .try_reserve_exact(len)
                .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
            values.resize_with(len, String::new);
            ArrayData::Str(values.into())
        } else {
            ArrayData::Number(checked_zeroed_numeric_buffer(1, len)?)
        };
        Ok(Self {
            dims,
            data,
            last_debug_write: None,
            debug_before: Default::default(),
            debug_binding_id: Cell::new(0),
        })
    }

    fn checked_data_len(dims: &[usize]) -> BasicResult<usize> {
        dims.iter().try_fold(1usize, |len, bound| {
            if *bound > i32::MAX as usize {
                return Err(BasicError::new(ErrorCode::Overflow));
            }
            bound
                .checked_add(1)
                .and_then(|span| len.checked_mul(span))
                .ok_or_else(|| BasicError::new(ErrorCode::Overflow))
        })
    }

    fn flat_index(&self, indexes: &[i32]) -> BasicResult<usize> {
        if indexes.len() != self.dims.len() {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        let mut multiplier = 1usize;
        let mut flat = 0usize;
        for (idx, bound) in indexes.iter().rev().zip(self.dims.iter().rev()) {
            if *idx < 0 || *idx as usize > *bound {
                return Err(BasicError::new(ErrorCode::IndexOutOfRange));
            }
            flat += *idx as usize * multiplier;
            multiplier *= bound + 1;
        }
        Ok(flat)
    }

    fn is_string(&self) -> bool {
        matches!(self.data, ArrayData::Str(_))
    }

    fn fill(&mut self, value: Value) -> BasicResult<()> {
        let result = match (&mut self.data, value) {
            (ArrayData::Number(values), Value::Number(n)) => {
                values.fill(n);
                Ok(())
            }
            (ArrayData::Str(values), Value::Str(s)) => {
                values.fill(s);
                Ok(())
            }
            _ => Err(BasicError::new(ErrorCode::TypeMismatch)),
        };
        if result.is_ok() {
            self.clear_debug_write();
        }
        result
    }

    fn remember_debug_write(&mut self, written_as: &str, indexes: &[i32]) {
        self.last_debug_write = Some(DebugArrayWrite {
            written_as: written_as.to_string(),
            indexes: indexes.to_vec(),
        });
    }

    fn clear_debug_write(&mut self) {
        self.last_debug_write = None;
    }

    fn data_len(&self) -> usize {
        match &self.data {
            ArrayData::Number(values) => values.len(),
            ArrayData::Str(values) => values.len(),
        }
    }

    fn get(&self, indexes: &[i32]) -> BasicResult<Value> {
        if indexes.len() == 2 && self.dims.len() == 2 {
            return self.get_direct_2d(indexes[0], indexes[1]);
        }
        let idx = self.flat_index(indexes)?;
        Ok(match &self.data {
            ArrayData::Number(values) => Value::number(values[idx]),
            ArrayData::Str(values) => Value::string(values[idx].clone()),
        })
    }

    fn get_direct_1d(&self, index: i32) -> BasicResult<Value> {
        if self.dims.len() != 1 {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        if index < 0 || index as usize > self.dims[0] {
            return Err(BasicError::new(ErrorCode::IndexOutOfRange));
        }
        Ok(match &self.data {
            ArrayData::Number(values) => Value::number(values[index as usize]),
            ArrayData::Str(values) => Value::string(values[index as usize].clone()),
        })
    }

    fn get_direct_2d(&self, index0: i32, index1: i32) -> BasicResult<Value> {
        let idx = self.flat_index_direct_2d(index0, index1)?;
        Ok(match &self.data {
            ArrayData::Number(values) => Value::number(values[idx]),
            ArrayData::Str(values) => Value::string(values[idx].clone()),
        })
    }

    fn get_number(&self, indexes: &[i32]) -> BasicResult<f64> {
        if indexes.len() == 2 && self.dims.len() == 2 {
            return self.get_number_direct_2d(indexes[0], indexes[1]);
        }
        let idx = self.flat_index(indexes)?;
        match &self.data {
            ArrayData::Number(values) => Ok(values[idx]),
            ArrayData::Str(_) => Err(BasicError::new(ErrorCode::TypeMismatch)),
        }
    }

    fn get_number_direct_1d(&self, index: i32) -> BasicResult<f64> {
        if self.dims.len() != 1 {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        match &self.data {
            ArrayData::Number(values) => values
                .get(index as usize)
                .copied()
                .ok_or_else(|| BasicError::new(ErrorCode::IndexOutOfRange)),
            ArrayData::Str(_) => {
                if index < 0 || index as usize > self.dims[0] {
                    return Err(BasicError::new(ErrorCode::IndexOutOfRange));
                }
                Err(BasicError::new(ErrorCode::TypeMismatch))
            }
        }
    }

    fn get_number_direct_2d(&self, index0: i32, index1: i32) -> BasicResult<f64> {
        let idx = self.flat_index_direct_2d(index0, index1)?;
        match &self.data {
            ArrayData::Number(values) => Ok(values[idx]),
            ArrayData::Str(_) => Err(BasicError::new(ErrorCode::TypeMismatch)),
        }
    }

    fn set_number(&mut self, indexes: &[i32], value: f64) -> BasicResult<()> {
        if indexes.len() == 2 && self.dims.len() == 2 {
            return self.set_number_direct_2d(indexes[0], indexes[1], value);
        }
        let idx = self.flat_index(indexes)?;
        self.set_number_at(idx, value)
    }

    fn set_number_direct_1d(&mut self, index: i32, value: f64) -> BasicResult<()> {
        if self.dims.len() != 1 {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        if index < 0 || index as usize > self.dims[0] {
            return Err(BasicError::new(ErrorCode::IndexOutOfRange));
        }
        self.set_number_at(index as usize, value)
    }

    fn set_number_direct_2d(&mut self, index0: i32, index1: i32, value: f64) -> BasicResult<()> {
        let idx = self.flat_index_direct_2d(index0, index1)?;
        self.set_number_at(idx, value)
    }

    #[inline]
    fn set_number_at(&mut self, idx: usize, value: f64) -> BasicResult<()> {
        self.remember_debug_cell_before(idx);
        match &mut self.data {
            ArrayData::Number(values) => {
                values[idx] = value;
                Ok(())
            }
            ArrayData::Str(_) => Err(BasicError::new(ErrorCode::TypeMismatch)),
        }
    }

    fn flat_index_direct_2d(&self, index0: i32, index1: i32) -> BasicResult<usize> {
        if self.dims.len() != 2 {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        if index0 < 0
            || index1 < 0
            || index0 as usize > self.dims[0]
            || index1 as usize > self.dims[1]
        {
            return Err(BasicError::new(ErrorCode::IndexOutOfRange));
        }
        Ok(index0 as usize * (self.dims[1] + 1) + index1 as usize)
    }

    fn set(&mut self, indexes: &[i32], value: Value) -> BasicResult<()> {
        if indexes.len() == 2 && self.dims.len() == 2 {
            return self.set_direct_2d(indexes[0], indexes[1], value);
        }
        let idx = self.flat_index(indexes)?;
        self.set_value_at(idx, value)
    }

    fn set_direct_1d(&mut self, index: i32, value: Value) -> BasicResult<()> {
        if self.dims.len() != 1 {
            return Err(BasicError::new(ErrorCode::InvalidIndex));
        }
        if index < 0 || index as usize > self.dims[0] {
            return Err(BasicError::new(ErrorCode::IndexOutOfRange));
        }
        self.set_value_at(index as usize, value)
    }

    fn set_direct_2d(&mut self, index0: i32, index1: i32, value: Value) -> BasicResult<()> {
        let idx = self.flat_index_direct_2d(index0, index1)?;
        self.set_value_at(idx, value)
    }

    #[inline]
    fn set_value_at(&mut self, idx: usize, value: Value) -> BasicResult<()> {
        self.remember_debug_cell_before(idx);
        match (&mut self.data, value) {
            (ArrayData::Number(values), Value::Number(n)) => {
                values[idx] = n;
                Ok(())
            }
            (ArrayData::Str(values), Value::Str(s)) => {
                values.set(idx, s);
                Ok(())
            }
            _ => Err(BasicError::new(ErrorCode::TypeMismatch)),
        }
    }

    fn indexes_for_flat(&self, mut flat: usize) -> Vec<i32> {
        let mut indexes = vec![0; self.dims.len()];
        for (slot, bound) in indexes.iter_mut().rev().zip(self.dims.iter().rev()) {
            let span = bound + 1;
            *slot = (flat % span) as i32;
            flat /= span;
        }
        indexes
    }

    fn from_numeric_matrix(
        name: &str,
        base: i32,
        rows: usize,
        cols: usize,
        mut data: Vec<f64>,
    ) -> BasicResult<Self> {
        let active_len = rows
            .checked_mul(cols)
            .ok_or_else(|| BasicError::new(ErrorCode::Overflow))?;
        if data.len() != active_len {
            return Err(BasicError::new(ErrorCode::InvalidDimensions));
        }
        let upper = |count: usize| {
            if base == 1 {
                count
            } else {
                count.saturating_sub(1)
            }
        };
        let dims = vec![upper(rows), upper(cols)];
        let lower = base.max(0) as usize;
        if lower == 0 && !name.ends_with('$') && rows > 0 && cols > 0 {
            Self::checked_data_len(&dims)?;
            return Ok(Self {
                dims,
                data: ArrayData::Number(data),
                last_debug_write: None,
                debug_before: Default::default(),
                debug_binding_id: Cell::new(0),
            });
        }
        if base == 1 && !name.ends_with('$') {
            let stored_len = Self::checked_data_len(&dims)?;
            data.try_reserve_exact(stored_len - active_len)
                .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
            data.resize(stored_len, 0.0);
            let stride = cols + 1;
            // Move rows backwards so padding cannot overwrite an unread row.
            // Only borders need clearing; every active f64 keeps its bits.
            if cols != 0 {
                for row in (0..rows).rev() {
                    data.copy_within(row * cols..(row + 1) * cols, (row + 1) * stride + 1);
                    data[(row + 1) * stride] = 0.0;
                }
            }
            data[..stride].fill(0.0);
            return Ok(Self {
                dims,
                data: ArrayData::Number(data),
                last_debug_write: None,
                debug_before: Default::default(),
                debug_binding_id: Cell::new(0),
            });
        }
        let mut array = ArrayValue::try_new(name, dims)?;
        let ArrayData::Number(values) = &mut array.data else {
            return Ok(array);
        };
        let stride = array.dims[1] + 1;
        for r in 0..rows {
            let start = (lower + r) * stride + lower;
            values[start..start + cols].copy_from_slice(&data[r * cols..(r + 1) * cols]);
        }
        Ok(array)
    }
}

fn checked_zeroed_numeric_buffer(rows: usize, cols: usize) -> BasicResult<Vec<f64>> {
    let len = rows
        .checked_mul(cols)
        .ok_or_else(|| BasicError::new(ErrorCode::Overflow))?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(len)
        .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
    values.resize(len, 0.0);
    Ok(values)
}

fn checked_zeroed_numeric_matrix_buffer(
    base: i32,
    rows: usize,
    cols: usize,
) -> BasicResult<Vec<f64>> {
    if base != 1 {
        return checked_zeroed_numeric_buffer(rows, cols);
    }
    // Keep a compact active block for the kernel, but reserve the final BASE1
    // layout once. The factory can then add borders without another allocation.
    let capacity = ArrayValue::checked_data_len(&[rows, cols])?;
    let len = rows
        .checked_mul(cols)
        .ok_or_else(|| BasicError::new(ErrorCode::Overflow))?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(capacity)
        .map_err(|_| BasicError::new(ErrorCode::Overflow))?;
    values.resize(len, 0.0);
    Ok(values)
}

#[cfg(test)]
mod array_allocation_safety_tests {
    use super::*;

    #[test]
    fn numeric_output_buffers_check_product_and_byte_capacity_before_reserving() {
        assert_eq!(
            checked_zeroed_numeric_buffer(usize::MAX, 2)
                .unwrap_err()
                .code,
            ErrorCode::Overflow
        );
        let too_many_values = isize::MAX as usize / std::mem::size_of::<f64>() + 1;
        assert_eq!(
            checked_zeroed_numeric_buffer(too_many_values, 1)
                .unwrap_err()
                .code,
            ErrorCode::Overflow
        );
        assert_eq!(checked_zeroed_numeric_buffer(2, 3).unwrap(), vec![0.0; 6]);
        assert!(checked_zeroed_numeric_buffer(0, usize::MAX)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn internal_array_creation_rejects_bounds_outside_the_index_type() {
        for name in ["A", "A$"] {
            assert_eq!(
                ArrayValue::try_new(name, vec![i32::MAX as usize + 1])
                    .unwrap_err()
                    .code,
                ErrorCode::Overflow
            );
            assert_eq!(
                ArrayValue::try_new(name, vec![usize::MAX])
                    .unwrap_err()
                    .code,
                ErrorCode::Overflow
            );
        }
        assert_eq!(
            ArrayValue::checked_data_len(&[i32::MAX as usize; 3])
                .unwrap_err()
                .code,
            ErrorCode::Overflow
        );
    }

    #[test]
    fn numeric_matrix_factory_reuses_base_zero_storage_and_pads_base_one() {
        let data = vec![1.0, 2.0, 3.0, 4.0];
        let original_buffer = data.as_ptr();
        let matrix = ArrayValue::from_numeric_matrix("A", 0, 2, 2, data).unwrap();
        assert_eq!(matrix.dims, vec![1, 1]);
        let ArrayData::Number(values) = matrix.data else {
            unreachable!();
        };
        assert_eq!(values.as_ptr(), original_buffer);
        assert_eq!(values, vec![1.0, 2.0, 3.0, 4.0]);

        let matrix =
            ArrayValue::from_numeric_matrix("A", 1, 2, 2, vec![1.0, 2.0, 3.0, 4.0]).unwrap();
        assert_eq!(matrix.dims, vec![2, 2]);
        let ArrayData::Number(values) = matrix.data else {
            unreachable!();
        };
        assert_eq!(values, vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 3.0, 4.0]);
    }

    #[test]
    fn numeric_matrix_factory_checks_rebased_bounds_without_large_allocations() {
        let count = i32::MAX as usize + 1;
        assert_eq!(
            ArrayValue::from_numeric_matrix("A", 1, count, 0, Vec::new())
                .unwrap_err()
                .code,
            ErrorCode::Overflow
        );
        assert_eq!(
            ArrayValue::from_numeric_matrix("A", 0, count + 1, 0, Vec::new())
                .unwrap_err()
                .code,
            ErrorCode::Overflow
        );
        assert_eq!(
            ArrayValue::from_numeric_matrix("A", 0, usize::MAX, 2, Vec::new())
                .unwrap_err()
                .code,
            ErrorCode::Overflow
        );
        assert_eq!(
            ArrayValue::from_numeric_matrix("A", 0, 2, 2, vec![1.0])
                .unwrap_err()
                .code,
            ErrorCode::InvalidDimensions
        );
    }

    #[test]
    fn base_one_rebase_preserves_rectangular_ieee_data_and_zero_borders() {
        let pattern = [
            (-0.0_f64).to_bits(),
            0x7ff8000000000042,
            f64::INFINITY.to_bits(),
            f64::NEG_INFINITY.to_bits(),
            1,
            (-3.25_f64).to_bits(),
        ];
        for (rows, cols) in [(2, 3), (3, 2), (1, 5), (5, 1)] {
            let len = rows * cols;
            let padded_len = (rows + 1) * (cols + 1);
            for padded_capacity in [false, true] {
                let mut data = Vec::with_capacity(if padded_capacity { padded_len } else { len });
                for index in 0..len {
                    data.push(f64::from_bits(pattern[index % pattern.len()]));
                }
                let original_buffer = data.as_ptr();
                if !padded_capacity {
                    assert!(data.capacity() < padded_len);
                }
                let matrix = ArrayValue::from_numeric_matrix("A", 1, rows, cols, data).unwrap();
                assert_eq!(matrix.dims, vec![rows, cols]);
                let ArrayData::Number(values) = matrix.data else {
                    unreachable!();
                };
                assert_eq!(values.len(), padded_len);
                if padded_capacity {
                    assert_eq!(values.as_ptr(), original_buffer);
                }
                for row in 0..=rows {
                    for col in 0..=cols {
                        let bits = values[row * (cols + 1) + col].to_bits();
                        if row == 0 || col == 0 {
                            assert_eq!(bits, 0.0_f64.to_bits());
                        } else {
                            assert_eq!(bits, pattern[((row - 1) * cols + col - 1) % pattern.len()]);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn numeric_matrix_reservation_reuses_padding_and_checks_capacity() {
        for (rows, cols) in [(2, 3), (0, 3), (3, 0), (0, 0)] {
            let data = checked_zeroed_numeric_matrix_buffer(1, rows, cols).unwrap();
            let original_buffer = data.as_ptr();
            assert_eq!(data.len(), rows * cols);
            assert!(data.capacity() >= (rows + 1) * (cols + 1));
            let matrix = ArrayValue::from_numeric_matrix("A", 1, rows, cols, data).unwrap();
            let ArrayData::Number(values) = matrix.data else {
                unreachable!();
            };
            assert_eq!(values.as_ptr(), original_buffer);
            assert_eq!(values.len(), (rows + 1) * (cols + 1));
            assert!(values
                .iter()
                .all(|value| value.to_bits() == 0.0_f64.to_bits()));
        }
        assert_eq!(
            checked_zeroed_numeric_matrix_buffer(1, i32::MAX as usize + 1, 0)
                .unwrap_err()
                .code,
            ErrorCode::Overflow
        );
        assert_eq!(
            checked_zeroed_numeric_matrix_buffer(1, i32::MAX as usize, i32::MAX as usize)
                .unwrap_err()
                .code,
            ErrorCode::Overflow
        );
        assert!(checked_zeroed_numeric_matrix_buffer(0, 0, usize::MAX)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn numeric_matrix_factory_keeps_empty_and_string_layouts() {
        for base in [0, 1] {
            for (rows, cols) in [(0_usize, 3_usize), (3, 0), (0, 0)] {
                let matrix =
                    ArrayValue::from_numeric_matrix("A", base, rows, cols, Vec::new()).unwrap();
                let upper = |count: usize| {
                    if base == 1 {
                        count
                    } else {
                        count.saturating_sub(1)
                    }
                };
                assert_eq!(matrix.dims, vec![upper(rows), upper(cols)]);
                let ArrayData::Number(values) = matrix.data else {
                    unreachable!();
                };
                assert_eq!(values.len(), (upper(rows) + 1) * (upper(cols) + 1));
                assert!(values
                    .iter()
                    .all(|value| value.to_bits() == 0.0_f64.to_bits()));
            }
            let matrix = ArrayValue::from_numeric_matrix("A$", base, 2, 3, vec![9.0; 6]).unwrap();
            let ArrayData::Str(values) = matrix.data else {
                unreachable!();
            };
            assert_eq!(values.len(), if base == 1 { 12 } else { 6 });
            assert!(values.iter().all(String::is_empty));
        }
    }
}

#[derive(Debug, Clone)]
enum UserFunction {
    Single {
        name: Rc<str>,
        params: Rc<[String]>,
        expr: String,
    },
    Multi {
        name: Rc<str>,
        params: Rc<[String]>,
        local_specs: Rc<[LocalSpec]>,
        start: Cursor,
        end: Cursor,
        uses_error_handling: bool,
    },
}

#[derive(Debug)]
struct CompiledSingleLineFunctionBody {
    expr: Expr,
    fast_numeric: Option<FastNumberExpr>,
}

enum SingleLineFunctionBody {
    Source(String),
    Compiled(Rc<CompiledSingleLineFunctionBody>),
}

#[derive(Debug, Clone)]
struct ActiveFunctionFrame {
    name: Rc<str>,
    return_value: Option<Value>,
}

#[derive(Debug)]
struct SubRuntimeState {
    local_array_pool: LocalArrayPool,
    sub_catalog_id: u64,
}

impl Default for SubRuntimeState {
    fn default() -> Self {
        Self {
            local_array_pool: LocalArrayPool::default(),
            sub_catalog_id: NEXT_SUB_CATALOG_ID.fetch_add(1, Ordering::Relaxed),
        }
    }
}

#[derive(Debug)]
struct UserSub {
    name: Rc<str>,
    params: Vec<String>,
    binding_plan: SubBindingPlan,
    start: Cursor,
    end: Cursor,
    uses_error_handling: bool,
}

#[derive(Debug, Clone)]
struct ActiveSubFrame {
    name: Rc<str>,
}

#[derive(Debug, Clone)]
struct ActiveDebugRoutineFrame {
    kind: DebugFrameKind,
    name: Rc<str>,
    gosub_base: usize,
    for_base: usize,
    while_base: usize,
}

#[derive(Debug, Default)]
struct InterpreterDebuggerState {
    observer: Option<ExecutionObserver>,
    array_baselines: Option<Vec<Rc<RefCell<debug_arrays::DebugArrayBefore>>>>,
    terminal: Option<console::DebugTerminalSession>,
    resume_guards: Vec<(Cursor, usize)>,
    resume_relocated: Option<(Cursor, usize)>,
    editor_breakpoints: HashSet<i32>,
    mouse_isr_markers: Vec<usize>,
    active_routines: Vec<ActiveDebugRoutineFrame>,
    control_scopes: Vec<debug_navigation::DebugControlScope>,
    refocus_graphics_on_use: bool,
    // Stepping and inspection keep drawing passive, without blocking input focus.
    graphics_focus_on_input_only: bool,
}

#[derive(Debug)]
enum ExecutionObserver {
    Debug(Debugger),
    Profile(Rc<profile::Session>),
}

impl InterpreterDebuggerState {
    fn debugger(&self) -> Option<&Debugger> {
        match self.observer.as_ref()? {
            ExecutionObserver::Debug(debugger) => Some(debugger),
            ExecutionObserver::Profile(_) => None,
        }
    }
    fn debugger_mut(&mut self) -> Option<&mut Debugger> {
        match self.observer.as_mut()? {
            ExecutionObserver::Debug(debugger) => Some(debugger),
            ExecutionObserver::Profile(_) => None,
        }
    }
    fn take_debugger(&mut self) -> Option<Debugger> {
        self.debugger()?;
        match self.observer.take()? {
            ExecutionObserver::Debug(debugger) => Some(debugger),
            ExecutionObserver::Profile(_) => unreachable!(),
        }
    }
}

struct InterpreterDebugPause<'a> {
    interpreter: &'a mut Interpreter,
    cursor: Cursor,
    line: i32,
    metadata: Option<ExecutionMetadata>,
    source_code: Option<&'a str>,
    initial_snapshot: &'a DebugSnapshot,
}

impl DebugPauseAccess for InterpreterDebugPause<'_> {
    fn idle(&mut self) -> io::Result<()> {
        self.interpreter.pump_graphics_window_for_editor()
    }

    fn array_window(
        &self,
        name: &str,
        request: &DebugArrayWindowRequest,
    ) -> Result<DebugArrayWindow, String> {
        self.interpreter.debug_array_window(name, request)
    }

    fn array_cell(&self, name: &str, indexes: &[i32]) -> Result<DebugValue, String> {
        self.interpreter.debug_array_cell(name, indexes)
    }

    fn last_array_write(&self, name: &str) -> Option<Vec<i32>> {
        self.interpreter.debug_nearest_array_change(name)
    }

    fn pin_array_cell(&self, name: &str, indexes: &[i32]) -> Result<DebugArrayPin, String> {
        self.interpreter.debug_pin_array_cell(name, indexes)
    }

    fn pinned_array_cell(&self, pin: &DebugArrayPin, preview_width: usize) -> Option<String> {
        self.interpreter.debug_pinned_array_cell(pin, preview_width)
    }

    fn set_variable(
        &mut self,
        target: &DebugEditTarget,
        value: DebugValue,
    ) -> Result<DebugSnapshot, String> {
        match target {
            DebugEditTarget::Scalar(name) => {
                self.interpreter.debug_set_existing_scalar(name, value)?
            }
            DebugEditTarget::ArrayElement { name, indexes } => {
                self.interpreter
                    .debug_set_displayed_array_element(name, indexes, value)?;
            }
        }
        Ok(self.snapshot())
    }

    fn statement_targets(&self) -> Vec<DebugStatementTarget> {
        self.interpreter.debug_statement_targets()
    }

    fn set_next(&mut self, target: &DebugStatementTarget) -> Result<DebugSnapshot, String> {
        if self
            .interpreter
            .line_numbers_cache
            .get(self.cursor.line_idx)
            .copied()
            != Some(self.line)
            || self
                .source_code
                .is_some_and(|source| self.interpreter.program.get(self.line) != Some(source))
        {
            return Err("Cannot move the next statement after its source has changed".into());
        }
        let cursor = self.interpreter.debug_validate_next(self.cursor, target)?;
        // All validation is read-only. Keep the new cursor inside this pause;
        // the execution loop receives it only when the callback resumes.
        self.cursor = cursor;
        self.line = target.line;
        self.metadata = self
            .interpreter
            .execution_source_cache
            .get(&self.line)
            .and_then(|entries| entries.get(cursor.cmd_idx))
            .copied();
        self.source_code = None;
        Ok(self.snapshot())
    }
}

impl InterpreterDebugPause<'_> {
    fn snapshot(&self) -> DebugSnapshot {
        let mut snapshot = self.interpreter.build_debug_snapshot_at(
            &self.cursor,
            self.line,
            self.metadata.as_ref(),
            self.source_code,
            self.initial_snapshot.reason,
        );
        // Deadlines are shifted once when this entire pause ends. Repainting
        // after an edit must keep the already displayed timer values frozen.
        snapshot.timers.clone_from(&self.initial_snapshot.timers);
        snapshot
    }
}

#[derive(Debug)]
enum SavedSubName {
    Numeric(Option<f64>),
    String(Option<String>),
}

#[derive(Debug)]
enum SavedArrayBinding {
    Value(Option<ArrayValue>),
    Referenced(String),
}

#[derive(Debug, Clone)]
enum LocalSpec {
    Scalar(String),
    Array { name: String, dims: Vec<String> },
}

#[derive(Debug, Clone)]
struct MatInputEntry {
    name: String,
    positions: Vec<Vec<i32>>,
    position: usize,
}

#[derive(Debug, Clone)]
struct RuntimeErrorState {
    number: i32,
    line: i32,
    retry: Cursor,
    next: Cursor,
    plan: Option<Rc<RetainedLinePlan>>,
}

#[derive(Debug, Clone)]
struct RoutineErrorFlow {
    for_stack: Vec<ForFrame>,
    while_stack: Vec<WhileFrame>,
    if_stack: Vec<Cursor>,
    gosub_stack: Vec<GosubFrame>,
    if_gosub_base: usize,
    pending_if_branch: Option<Cursor>,
}

#[derive(Debug)]
struct RoutineErrorScope {
    name: Rc<str>,
    is_function: bool,
    handler_line: Option<i32>,
    resume_next: bool,
    active: bool,
    used: bool,
    error: Option<RuntimeErrorState>,
    flow: Option<RoutineErrorFlow>,
    saved_visible_error: Option<RuntimeErrorState>,
}

#[derive(Debug, Default)]
struct ProceduralErrorState {
    // One ordered scope per call; functions and SUBs otherwise have separate stacks.
    scopes: Vec<RoutineErrorScope>,
    root_flow: Option<RoutineErrorFlow>,
}

#[derive(Debug, Clone)]
struct CompiledAssignment {
    targets: Vec<CompiledLValue>,
    rhs: Expr,
    rhs_is_string: bool,
    fast_numeric_rhs: Option<FastNumberExpr>,
}

#[derive(Debug, Clone)]
enum CompiledNumericAssignment {
    Scalar {
        target: String,
        target_slot: CachedNumericSlot,
        rhs: FastNumericScalarRhs,
        fallback: Rc<CompiledAssignment>,
    },
    Array {
        target: String,
        indexes: Vec<CompiledNumberExpr>,
        array_slot: CachedArraySlot,
        rhs: FastNumberExpr,
        pure_rhs: Option<Box<array_expr::CompiledArrayExpr>>,
        fallback: Rc<CompiledAssignment>,
    },
}

impl CompiledNumericAssignment {
    fn fallback(&self) -> &CompiledAssignment {
        match self {
            CompiledNumericAssignment::Scalar { fallback, .. }
            | CompiledNumericAssignment::Array { fallback, .. } => fallback.as_ref(),
        }
    }
}

#[derive(Debug, Clone)]
enum FastNumericScalarRhs {
    Expr(FastNumberExpr),
    SelfUpdate(FastNumericScalarUpdate),
}

#[derive(Debug, Clone)]
enum FastNumericScalarUpdate {
    Constant {
        op: BinaryOp,
        right: f64,
    },
    Expr {
        op: BinaryOp,
        right: Box<FastNumberExpr>,
    },
}

impl FastNumericScalarUpdate {
    #[inline(always)]
    fn eval_after_left(&self, interpreter: &mut Interpreter, left: f64) -> BasicResult<f64> {
        match self {
            FastNumericScalarUpdate::Constant { op, right } => eval_fast_binary(*op, left, *right),
            FastNumericScalarUpdate::Expr { op, right } => {
                let right = right.eval(interpreter)?;
                eval_fast_binary(*op, left, right)
            }
        }
    }
}

#[derive(Debug, Clone)]
struct CompiledNumberExpr {
    expr: Expr,
    fast: Option<FastNumberExpr>,
}

#[derive(Debug, Clone)]
struct CompiledColorExpr {
    expr: Expr,
    fast_numeric: Option<FastNumberExpr>,
    lut: Option<Box<color_lut::CompiledColorLutExpr>>,
    is_numeric: bool,
}

#[derive(Debug, Clone)]
struct CompiledMidAssignment {
    target: String,
    start: Expr,
    count: Option<Expr>,
    rhs: Expr,
    first_variable_char: bool,
}

#[derive(Debug, Clone)]
enum CompiledColorArguments {
    Single(CompiledColorExpr),
    Rgb(Box<[CompiledNumberExpr; 3]>),
}

#[derive(Debug, Clone, Copy)]
enum EvaluatedColorArguments {
    Single(i32),
    Rgb(i32, i32, i32),
}

#[derive(Debug, Clone)]
struct CompiledPlot {
    x: CompiledNumberExpr,
    y: CompiledNumberExpr,
    color: Option<CompiledColorExpr>,
    relative: bool,
}

#[derive(Debug, Clone)]
struct CompiledMove {
    x: CompiledNumberExpr,
    y: CompiledNumberExpr,
    relative: bool,
}

#[derive(Debug, Clone)]
struct CompiledCall {
    name: Rc<str>,
    args: Box<[CompiledSubCallArgument]>,
    target: RefCell<Option<(u64, Rc<UserSub>)>>,
}

#[derive(Debug, Clone)]
struct CompiledSubCallArgument {
    array_candidate: Option<Rc<str>>,
    expr: Expr,
    fast_numeric: Option<FastNumberExpr>,
}

#[derive(Debug, Clone)]
enum CompiledDraw {
    To {
        x: CompiledNumberExpr,
        y: CompiledNumberExpr,
        color: Option<CompiledColorExpr>,
        relative: bool,
    },
    Between {
        x1: CompiledNumberExpr,
        y1: CompiledNumberExpr,
        x2: CompiledNumberExpr,
        y2: CompiledNumberExpr,
        color: Option<CompiledColorExpr>,
    },
}

#[derive(Debug, Clone)]
struct CompiledRect {
    x1: CompiledNumberExpr,
    y1: CompiledNumberExpr,
    x2: CompiledNumberExpr,
    y2: CompiledNumberExpr,
    color: Option<CompiledColorExpr>,
    filled: bool,
    alpha: Option<CompiledNumberExpr>,
}

#[derive(Debug, Clone)]
struct CachedTexture {
    texture: Rc<Texture>,
    // Only RGBA images need a separate binary mask for TMESH. Keep the
    // original alpha and the two sets of mip levels independent of draw order.
    mesh_mask: Option<Rc<std::cell::OnceCell<Texture>>>,
}

impl CachedTexture {
    fn decode(text: &str) -> BasicResult<Self> {
        let (texture, rgba) = Texture::decode_image(text)?;
        Ok(Self {
            texture: Rc::new(texture),
            mesh_mask: rgba.then(Default::default),
        })
    }

    fn is_rgba(&self) -> bool {
        self.mesh_mask.is_some()
    }

    fn mesh(&self) -> (&Texture, bool) {
        match &self.mesh_mask {
            None => (&self.texture, false),
            Some(mask) => (mask.get_or_init(|| self.texture.mesh_cutout()), true),
        }
    }
}

// Higher ranks keep the general evaluator. This is not a BASIC dimension limit.
const MAX_FAST_ARRAY_RANK: usize = 8;

#[derive(Debug, Clone)]
enum FastNumberExpr {
    Number(f64),
    ArrayN {
        // A boxed name keeps this variant within the existing expression size.
        name: Box<str>,
        slot: CachedArraySlot,
        indexes: Box<[FastIndexExpr]>,
    },
    BinaryLeaves(Box<fused_leaves::BinaryLeaves>),
    BinaryConstVariable(Box<fused_leaves::BinaryConstVariable>),
    FunctionLeaf(Box<fused_leaves::FunctionLeaf>),
    UnaryLeaf(Box<fused_leaves::UnaryLeaf>),
    Var {
        name: String,
        slot: CachedNumericSlot,
    },
    Function0(FastZeroArgFunction),
    Array1 {
        name: String,
        slot: CachedArraySlot,
        index: Box<FastIndexExpr>,
    },
    Array2 {
        name: String,
        slot: CachedArraySlot,
        index0: Box<FastIndexExpr>,
        index1: Box<FastIndexExpr>,
    },
    Function1 {
        function: FastNumberFunction,
        arg: Box<FastNumberExpr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<FastNumberExpr>,
    },
    Min(Vec<FastNumberExpr>),
    Max(Vec<FastNumberExpr>),
    Binary {
        op: BinaryOp,
        left: Box<FastNumberExpr>,
        right: Box<FastNumberExpr>,
    },
    BinaryConst {
        op: BinaryOp,
        expr: Box<FastNumberExpr>,
        constant: f64,
        constant_left: bool,
    },
}

// Preserve the array-read node's boxed layout. On other platforms keep the
// existing evaluator: earlier index specializations regressed Linux workloads.
#[cfg(not(windows))]
type FastIndexExpr = FastNumberExpr;

#[cfg(windows)]
#[derive(Debug, Clone, Copy)]
enum FastIndexOperation {
    Add,
    Sub,
}

#[cfg(windows)]
impl FastIndexOperation {
    #[inline(always)]
    fn eval(self, left: f64, right: f64) -> BasicResult<f64> {
        match self {
            Self::Add => checked_number(left + right),
            Self::Sub => checked_number(left - right),
        }
    }
}

#[cfg(windows)]
#[derive(Debug, Clone)]
enum FastIndexExpr {
    Number(f64),
    Var {
        name: String,
        slot: CachedNumericSlot,
    },
    Offset {
        name: String,
        slot: CachedNumericSlot,
        op: FastIndexOperation,
        constant: f64,
        constant_left: bool,
    },
    Variables {
        left_name: String,
        left_slot: CachedNumericSlot,
        right_name: String,
        right_slot: CachedNumericSlot,
        op: FastIndexOperation,
    },
    General(FastNumberExpr),
}

#[derive(Debug, Clone, Copy)]
enum FastNumberFunction {
    Abs,
    Int,
    Sqr,
    Sin,
    Cos,
    Fix,
    Sgn,
    Frac,
    Log,
    Log10,
    Exp,
    Tan,
    Asn,
    Acs,
    Atn,
    Cot,
    Rtd,
    Dtr,
    Round,
}

impl FastNumberFunction {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "ABS" => Self::Abs,
            "INT" => Self::Int,
            "SQR" => Self::Sqr,
            "SIN" => Self::Sin,
            "COS" => Self::Cos,
            "FIX" => Self::Fix,
            "SGN" => Self::Sgn,
            "FRAC" => Self::Frac,
            "LOG" => Self::Log,
            "LOG10" => Self::Log10,
            "EXP" => Self::Exp,
            "TAN" => Self::Tan,
            "ASN" => Self::Asn,
            "ACS" => Self::Acs,
            "ATN" => Self::Atn,
            "COT" => Self::Cot,
            "RTD" => Self::Rtd,
            "DTR" => Self::Dtr,
            "ROUND" => Self::Round,
            _ => return None,
        })
    }
}

pub(crate) fn is_mat_map_function(name: &str) -> bool {
    FastNumberFunction::from_name(name).is_some()
}

#[derive(Debug, Clone, Copy)]
enum FastZeroArgFunction {
    Rnd,
    Time,
    Err,
    Erl,
    Width,
    Height,
    Xmin,
    Xmax,
    Ymin,
    Ymax,
    Border,
    Xpos,
    Ypos,
    Hpos,
    Vpos,
}

#[derive(Debug, Clone)]
struct CompiledTriangle {
    x0: CompiledNumberExpr,
    y0: CompiledNumberExpr,
    x1: CompiledNumberExpr,
    y1: CompiledNumberExpr,
    x2: CompiledNumberExpr,
    y2: CompiledNumberExpr,
    color: Option<CompiledColorExpr>,
    filled: bool,
    alpha: Option<CompiledNumberExpr>,
}

#[derive(Debug, Clone)]
struct CompiledCircle {
    x: CompiledNumberExpr,
    y: CompiledNumberExpr,
    radius: CompiledNumberExpr,
    color: Option<CompiledColorExpr>,
    start: Option<CompiledNumberExpr>,
    end: Option<CompiledNumberExpr>,
    aspect: Option<CompiledNumberExpr>,
    relative: bool,
    filled: bool,
    alpha: Option<CompiledNumberExpr>,
}

#[derive(Debug, Clone)]
enum CompiledFill {
    Current {
        color: Option<CompiledColorExpr>,
    },
    Position {
        x: CompiledNumberExpr,
        y: CompiledNumberExpr,
        color: Option<CompiledColorExpr>,
    },
}

#[derive(Debug, Clone)]
struct CompiledTextureSource {
    expr: Expr,
    var_name: Option<String>,
}

#[derive(Debug, Clone)]
struct CompiledTexturedRect {
    texture: CompiledTextureSource,
    x0: CompiledNumberExpr,
    y0: CompiledNumberExpr,
    x1: CompiledNumberExpr,
    y1: CompiledNumberExpr,
    uv: Option<(
        CompiledNumberExpr,
        CompiledNumberExpr,
        CompiledNumberExpr,
        CompiledNumberExpr,
    )>,
    transparent: Option<CompiledColorExpr>,
    alpha: Option<CompiledNumberExpr>,
}

#[derive(Debug, Clone)]
enum CompiledLValue {
    Scalar {
        name: String,
        is_string: bool,
        numeric_slot: CachedNumericSlot,
    },
    Array {
        name: String,
        indexes: Vec<CompiledNumberExpr>,
        is_string: bool,
        array_slot: CachedArraySlot,
    },
}

#[derive(Debug)]
struct SymbolicCommand {
    source: Rc<str>,
    line: i32,
    inline_sub_call: bool,
    // A retained MERGE tail keeps its spelling and rebinds after catalog changes.
    bound: RefCell<Option<(u64, String, Rc<CachedCommand>)>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum CallbackId {
    Timer(i32),
    Mouse(String),
    Sound(usize),
}

#[derive(Debug)]
enum QueuedMouseEvent {
    Pointer(String),
    Wheel(MouseWheelEvent),
}

impl QueuedMouseEvent {
    fn name(&self) -> &str {
        match self {
            Self::Pointer(name) => name,
            Self::Wheel(_) => "WHEEL",
        }
    }
}

#[derive(Debug, Clone)]
struct SymbolicCallback {
    name: String,
    line: i32,
    generation: u64,
}

struct TransferEntry {
    label: Option<String>,
    numeric: BasicResult<i32>,
}

#[derive(Debug, Clone)]
enum CachedCommand {
    Noop,
    Symbolic(Rc<SymbolicCommand>),
    Raw(Rc<str>),
    MatAssignment(Rc<CompiledMatAssignment>),
    MatPlot(Rc<CompiledMatPlot>),
    Assignment(Rc<CompiledAssignment>),
    MidAssignment(Rc<CompiledMidAssignment>),
    StringCharAssignment {
        target: String,
        source: String,
        index: Rc<Expr>,
    },
    Ink(Rc<CompiledColorArguments>),
    Plot(Rc<CompiledPlot>),
    Move(Rc<CompiledMove>),
    Draw(Rc<CompiledDraw>),
    Rect(Rc<CompiledRect>),
    Triangle(Rc<CompiledTriangle>),
    FlatTriangle(Rc<CompiledFlatTriangle>),
    Gouraud(Rc<CompiledGouraud>),
    GouraudLine(Rc<CompiledGouraudLine>),
    FlatMesh(Rc<CompiledFlatMesh>),
    GouraudMesh(Rc<CompiledGouraudMesh>),
    MeshQuery(Rc<CompiledMeshQuery>),
    MeshEffect(Rc<CompiledMeshEffect>),
    MeshShadow(Rc<CompiledMeshShadow>),
    MeshSettings(Rc<CompiledMeshSettings>),
    Circle(Rc<CompiledCircle>),
    Fill(Rc<CompiledFill>),
    TexturedRect(Rc<CompiledTexturedRect>),
    TexturedTriangle(Rc<CompiledTexturedTriangle>),
    TexturedQuad(Rc<CompiledTexturedQuad>),
    TexturedMesh(Rc<CompiledTexturedMesh>),
    InlineIfGuard {
        condition: Rc<CompiledNumberExpr>,
        false_cmd_idx: usize,
        then_end_cmd_idx: usize,
        else_cmd_idx: Option<usize>,
        end_cmd_idx: usize,
        then_fast: bool,
        else_fast: bool,
    },
    InlineJump {
        target_cmd_idx: usize,
    },
    BlockIf(Rc<CompiledNumberExpr>),
    BlockElseIf(Rc<CompiledNumberExpr>),
    Else,
    EndIf,
    OnGoto {
        selector: Rc<CompiledNumberExpr>,
        targets: Vec<i32>,
    },
    OnGosub {
        selector: Rc<CompiledNumberExpr>,
        targets: Vec<i32>,
    },
    For(Rc<CompiledFor>),
    GotoConst {
        line: i32,
        target: Option<Cursor>,
    },
    GosubConst {
        line: i32,
        target: Option<Cursor>,
    },
    Call(Rc<CompiledCall>),
    Return,
    FnEnd,
    FnExit,
    SubEnd,
    SubExit,
    Local,
    Read(Rc<[String]>),
    Next(Option<String>),
    Continue,
    While(Rc<CompiledNumberExpr>),
    Wend,
    NumericAssignment(Rc<CompiledNumericAssignment>),
    InlineSubCall(Rc<str>),
    NumericBlock {
        first: Rc<CompiledNumericAssignment>,
        plan: Rc<numeric_block::Plan>,
    },
}

impl CachedCommand {
    #[inline]
    fn is_hidden_execution_command(&self) -> bool {
        matches!(self, Self::InlineJump { .. })
    }

    #[inline]
    fn is_fast_inline_leaf(&self) -> bool {
        matches!(
            self,
            Self::Noop
                | Self::Assignment(_)
                | Self::MidAssignment(_)
                | Self::StringCharAssignment { .. }
                | Self::NumericAssignment(_)
        )
    }
}

const NO_EXECUTION_SOURCE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy)]
struct ExecutionMetadata {
    /// Byte range within the unnumbered BASIC source line. `u32::MAX`
    /// identifies a hidden synthetic command.
    source_start: u32,
    source_end: u32,
    /// Zero-based ordinal among visible source instructions on this line.
    visible_statement: u32,
    debugger_boundary: bool,
}

impl ExecutionMetadata {
    fn hidden() -> Self {
        Self {
            source_start: NO_EXECUTION_SOURCE,
            source_end: NO_EXECUTION_SOURCE,
            visible_statement: NO_EXECUTION_SOURCE,
            debugger_boundary: false,
        }
    }

    fn visible(
        source_span: Range<usize>,
        visible_statement: usize,
        debugger_boundary: bool,
    ) -> Self {
        Self {
            source_start: u32::try_from(source_span.start)
                .expect("BASIC source offset must fit in u32"),
            source_end: u32::try_from(source_span.end)
                .expect("BASIC source offset must fit in u32"),
            visible_statement: u32::try_from(visible_statement)
                .expect("BASIC statement ordinal must fit in u32"),
            debugger_boundary,
        }
    }

    fn source_span(&self) -> Option<Range<usize>> {
        (self.source_start != NO_EXECUTION_SOURCE)
            .then(|| self.source_start as usize..self.source_end as usize)
    }

    fn visible_statement(&self) -> Option<usize> {
        (self.visible_statement != NO_EXECUTION_SOURCE).then_some(self.visible_statement as usize)
    }
}

impl CompiledLValue {
    fn name(&self) -> &str {
        match self {
            CompiledLValue::Scalar { name, .. } | CompiledLValue::Array { name, .. } => name,
        }
    }
}

impl CompiledNumberExpr {
    fn eval(&self, interpreter: &mut Interpreter) -> BasicResult<f64> {
        if let Some(fast) = &self.fast {
            fast.eval(interpreter)
        } else {
            eval_compiled_number(interpreter, &self.expr)
        }
    }
}

impl CompiledColorExpr {
    fn eval(&self, interpreter: &mut Interpreter) -> BasicResult<i32> {
        let result = if let Some(lut) = &self.lut {
            lut.eval(interpreter).and_then(color_number_from_number)
        } else if let Some(fast) = &self.fast_numeric {
            fast.eval(interpreter).and_then(color_number_from_number)
        } else if self.is_numeric {
            eval_compiled_number(interpreter, &self.expr).and_then(color_number_from_number)
        } else {
            eval_compiled(interpreter, &self.expr).and_then(color_number_from_value)
        };
        result.map_err(|e| interpreter.with_current_line(e))
    }
}

impl FastNumberExpr {
    #[inline(always)]
    fn eval_operand(&self, interpreter: &mut Interpreter) -> BasicResult<f64> {
        // Evaluate common scalar operands directly before recursing on compound expressions.
        #[cfg(all(target_arch = "x86_64", any(target_os = "linux", all(windows, target_env = "msvc"))))]
        match self {
            Self::Var { name, slot } => return interpreter.get_fast_number_variable(name, slot),
            Self::Number(value) => return Ok(*value),
            Self::BinaryLeaves(node) => return node.eval(interpreter),
            Self::Array1 { name, slot, index } => {
                return interpreter.read_fast_array_1d(name, slot, index);
            }
            _ => {}
        }
        self.eval(interpreter)
    }

    // Keep the emitted recursive body independent of unrelated .text growth.
    // SAFETY: this function-only PE section is read/execute, never writable.
    #[cfg_attr(
        all(windows, target_arch = "x86_64", target_env = "msvc"),
        unsafe(link_section = ".avleval")
    )]
    #[inline(always)]
    fn eval(&self, interpreter: &mut Interpreter) -> BasicResult<f64> {
        match self {
            FastNumberExpr::Number(value) => Ok(*value),
            FastNumberExpr::BinaryLeaves(node) => node.eval(interpreter),
            FastNumberExpr::BinaryConstVariable(node) => node.eval(interpreter),
            FastNumberExpr::FunctionLeaf(node) => node.eval(interpreter),
            FastNumberExpr::UnaryLeaf(node) => node.eval(interpreter),
            FastNumberExpr::Var { name, slot } => interpreter.get_fast_number_variable(name, slot),
            FastNumberExpr::Function0(function) => Ok(match function {
                FastZeroArgFunction::Rnd => interpreter.rng.next_f64(),
                FastZeroArgFunction::Time => SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs_f64(),
                FastZeroArgFunction::Err => interpreter
                    .last_error
                    .as_ref()
                    .map_or(0.0, |state| state.number as f64),
                FastZeroArgFunction::Erl => interpreter
                    .last_error
                    .as_ref()
                    .map_or(0.0, |state| state.line as f64),
                FastZeroArgFunction::Width => interpreter.graphics.width as f64,
                FastZeroArgFunction::Height => interpreter.graphics.height as f64,
                FastZeroArgFunction::Xmin => interpreter.graphics.scale_bounds().0,
                FastZeroArgFunction::Xmax => interpreter.graphics.scale_bounds().1,
                FastZeroArgFunction::Ymin => interpreter.graphics.scale_bounds().2,
                FastZeroArgFunction::Ymax => interpreter.graphics.scale_bounds().3,
                FastZeroArgFunction::Border => interpreter.graphics.scale_border() as f64,
                FastZeroArgFunction::Xpos => interpreter.graphics.xpos(),
                FastZeroArgFunction::Ypos => interpreter.graphics.ypos(),
                FastZeroArgFunction::Hpos => interpreter.graphics.hpos() as f64,
                FastZeroArgFunction::Vpos => interpreter.graphics.vpos() as f64,
            }),
            FastNumberExpr::Array1 { name, slot, index } => {
                interpreter.read_fast_array_1d(name, slot, index)
            }
            FastNumberExpr::ArrayN { name, slot, indexes } => {
                interpreter.read_fast_array_nd(name, slot, indexes)
            }
            FastNumberExpr::Array2 {
                name,
                slot,
                index0,
                index1,
            } => {
                let indexes = [
                    eval_fast_index(interpreter, index0)?,
                    eval_fast_index(interpreter, index1)?,
                ];
                interpreter.get_array_number_cached_2d(name, slot, indexes[0], indexes[1])
            }
            FastNumberExpr::Function1 { function, arg } => {
                let arg = arg.eval_operand(interpreter)?;
                eval_fast_number_function(*function, arg, interpreter.angle_degrees)
            }
            FastNumberExpr::Unary { op, expr } => {
                let value = expr.eval_operand(interpreter)?;
                Ok(eval_fast_unary(*op, value))
            }
            FastNumberExpr::Min(args) => {
                let mut value = args[0].eval(interpreter)?;
                for arg in &args[1..] {
                    value = value.min(arg.eval(interpreter)?);
                }
                Ok(value)
            }
            FastNumberExpr::Max(args) => {
                let mut value = args[0].eval(interpreter)?;
                for arg in &args[1..] {
                    value = value.max(arg.eval(interpreter)?);
                }
                Ok(value)
            }
            FastNumberExpr::Binary { op, left, right } => {
                let left = left.eval_operand(interpreter)?;
                let right = right.eval_operand(interpreter)?;
                eval_fast_binary(*op, left, right)
            }
            FastNumberExpr::BinaryConst {
                op,
                expr,
                constant,
                constant_left,
            } => {
                let value = expr.eval_operand(interpreter)?;
                if *constant_left {
                    eval_fast_binary(*op, *constant, value)
                } else {
                    eval_fast_binary(*op, value, *constant)
                }
            }
        }
    }
}

#[inline(always)]
fn eval_fast_unary(op: UnaryOp, value: f64) -> f64 {
    match op {
        UnaryOp::Plus => value,
        UnaryOp::Minus => -value,
        UnaryOp::Not => (!logical_round(value)) as f64,
    }
}

#[inline(always)]
fn eval_fast_number_function(
    function: FastNumberFunction,
    mut arg: f64,
    angle_degrees: bool,
) -> BasicResult<f64> {
    Ok(match function {
        FastNumberFunction::Abs => arg.abs(),
        FastNumberFunction::Int => arg.floor(),
        FastNumberFunction::Sqr => {
            if arg < 0.0 {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            checked_number(arg.sqrt())?
        }
        FastNumberFunction::Sin => {
            if angle_degrees {
                arg = arg.to_radians();
            }
            arg.sin()
        }
        FastNumberFunction::Cos => {
            if angle_degrees {
                arg = arg.to_radians();
            }
            arg.cos()
        }
        function => return eval_extended_fast_number_function(function, arg, angle_degrees),
    })
}

#[inline(never)]
fn eval_extended_fast_number_function(
    function: FastNumberFunction,
    mut arg: f64,
    angle_degrees: bool,
) -> BasicResult<f64> {
    Ok(match function {
        FastNumberFunction::Fix => {
            if arg >= 0.0 {
                arg.floor()
            } else {
                arg.ceil()
            }
        }
        FastNumberFunction::Sgn => {
            if arg > 0.0 {
                1.0
            } else if arg < 0.0 {
                -1.0
            } else {
                0.0
            }
        }
        FastNumberFunction::Frac => arg.fract(),
        FastNumberFunction::Log => {
            if arg <= 0.0 {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            arg.ln()
        }
        FastNumberFunction::Log10 => {
            if arg <= 0.0 {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            arg.log10()
        }
        FastNumberFunction::Exp => checked_number(arg.exp())?,
        FastNumberFunction::Tan => {
            if angle_degrees {
                arg = arg.to_radians();
            }
            arg.tan()
        }
        FastNumberFunction::Asn => {
            if !(-1.0..=1.0).contains(&arg) {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            let value = arg.asin();
            if angle_degrees {
                value.to_degrees()
            } else {
                value
            }
        }
        FastNumberFunction::Acs => {
            if !(-1.0..=1.0).contains(&arg) {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            let value = arg.acos();
            if angle_degrees {
                value.to_degrees()
            } else {
                value
            }
        }
        FastNumberFunction::Atn => {
            let value = arg.atan();
            if angle_degrees {
                value.to_degrees()
            } else {
                value
            }
        }
        FastNumberFunction::Cot => {
            if angle_degrees {
                arg = arg.to_radians();
            }
            let tangent = arg.tan();
            if tangent == 0.0 {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            1.0 / tangent
        }
        FastNumberFunction::Rtd => arg.to_degrees(),
        FastNumberFunction::Dtr => arg.to_radians(),
        FastNumberFunction::Round => round_half_away(arg, 0),
        FastNumberFunction::Abs
        | FastNumberFunction::Int
        | FastNumberFunction::Sqr
        | FastNumberFunction::Sin
        | FastNumberFunction::Cos => unreachable!(),
    })
}

#[inline(always)]
fn eval_fast_binary(op: BinaryOp, left: f64, right: f64) -> BasicResult<f64> {
    match op {
        BinaryOp::Add => checked_number(left + right),
        BinaryOp::Sub => checked_number(left - right),
        BinaryOp::Mul => checked_number(left * right),
        BinaryOp::Hadamard => Err(BasicError::new(ErrorCode::ForbiddenExpression)),
        BinaryOp::Div => {
            if right == 0.0 {
                Err(BasicError::new(ErrorCode::DivisionByZero))
            } else {
                checked_number(left / right)
            }
        }
        BinaryOp::IntDiv => {
            if right == 0.0 {
                Err(BasicError::new(ErrorCode::DivisionByZero))
            } else {
                checked_number((left / right).floor())
            }
        }
        BinaryOp::Mod => {
            if right == 0.0 {
                Err(BasicError::new(ErrorCode::DivisionByZero))
            } else {
                checked_number(crate::expr::scalar_remainder(left, right))
            }
        }
        BinaryOp::Pow => checked_number(left.powf(right)),
        BinaryOp::Eq => Ok(if left == right { -1.0 } else { 0.0 }),
        BinaryOp::Ne => Ok(if left != right { -1.0 } else { 0.0 }),
        BinaryOp::Lt => Ok(if left < right { -1.0 } else { 0.0 }),
        BinaryOp::Gt => Ok(if left > right { -1.0 } else { 0.0 }),
        BinaryOp::Le => Ok(if left <= right { -1.0 } else { 0.0 }),
        BinaryOp::Ge => Ok(if left >= right { -1.0 } else { 0.0 }),
        BinaryOp::And => Ok((logical_round(left) & logical_round(right)) as f64),
        BinaryOp::Xor => Ok((logical_round(left) ^ logical_round(right)) as f64),
        BinaryOp::Or => Ok((logical_round(left) | logical_round(right)) as f64),
    }
}

#[inline(always)]
fn eval_fast_index(interpreter: &mut Interpreter, expr: &FastIndexExpr) -> BasicResult<i32> {
    // These plans remove recursive dispatch, not floating-point operations or
    // conversion checks. Fractional operands may still produce an integer sum.
    #[cfg(windows)]
    let value = match expr {
        FastIndexExpr::Number(value) => *value,
        FastIndexExpr::Var { name, slot } => interpreter.get_fast_number_variable(name, slot)?,
        FastIndexExpr::Offset {
            name,
            slot,
            op,
            constant,
            constant_left,
        } => {
            let variable = interpreter.get_fast_number_variable(name, slot)?;
            if *constant_left {
                op.eval(*constant, variable)?
            } else {
                op.eval(variable, *constant)?
            }
        }
        FastIndexExpr::Variables {
            left_name,
            left_slot,
            right_name,
            right_slot,
            op,
        } => {
            let left = interpreter.get_fast_number_variable(left_name, left_slot)?;
            let right = interpreter.get_fast_number_variable(right_name, right_slot)?;
            op.eval(left, right)?
        }
        FastIndexExpr::General(expr) => expr.eval(interpreter)?,
    };
    #[cfg(not(windows))]
    let value = expr.eval(interpreter)?;
    // Ordinary array indices fit in i32. Their integer round trip avoids the
    // fractional-part calculation; retain it for the existing saturation and
    // rejection rules outside that range, including infinities and NaNs.
    let index = value as i32;
    if value == index as f64 {
        return Ok(index);
    }
    if value.fract() != 0.0 {
        return Err(BasicError::new(ErrorCode::InvalidIndex));
    }
    Ok(index)
}

enum ParentAtRoot {
    Clamp,
    Reject,
}

#[derive(Debug)]
pub struct Interpreter {
    pub program: Program,
    imported_modules: HashMap<String, ImportedModule>,
    active_module: Option<ActiveModule>,
    data_files: DataFiles,
    audio: AudioSystem,
    sound_handlers: [Option<i32>; 3],
    has_sound_handlers: bool,
    next_sound_poll: Instant,
    sound_poll_forced: bool,
    sound_isr_markers: Vec<(usize, bool)>,
    pending_sounds: Vec<(Cursor, SoundNote)>,
    command_cache: HashMap<i32, Vec<Rc<str>>>,
    prepared_block_lines: HashSet<usize>,
    execution_source_cache: HashMap<i32, Vec<ExecutionMetadata>>,
    compiled_line_cache: Rc<[Rc<[Rc<CachedCommand>]>]>,
    line_index_cache: HashMap<i32, usize>,
    line_numbers_cache: Rc<[i32]>,
    line_labels: HashMap<(String, String), i32>,
    label_generation: u64,
    symbolic_callbacks: HashMap<CallbackId, SymbolicCallback>,
    compiling_line: Option<i32>,
    next_after_for_cache: HashMap<Cursor, Cursor>,
    wend_after_while_cache: HashMap<Cursor, Cursor>,
    next_if_branch_cache: HashMap<Cursor, IfBranch>,
    after_end_if_cache: HashMap<Cursor, Cursor>,
    immediate_commands: Option<Rc<[Rc<CachedCommand>]>>,
    pub root_dir: PathBuf,
    pub current_dir: PathBuf,
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    pack_export_enabled: bool,
    pub program_dir: Option<PathBuf>,
    packed_files: Option<packed_files::PackedFiles>,
    numeric_variables: NumericVariables,
    string_variables: StringVariables,
    identifier_case: HashMap<String, String>,
    arrays: ArrayVariables,
    sub_runtime: Box<SubRuntimeState>,
    // Except for prepare_run after arrays.clear(), mutate through the binding helpers below.
    array_aliases: FastHashMap<String, String>,
    data: Vec<Value>,
    data_line_starts: HashMap<i32, usize>,
    data_pointer: usize,
    functions: HashMap<String, UserFunction>,
    immediate_functions: HashMap<String, UserFunction>,
    routines_prepared: bool,
    routine_definition_skips: HashMap<Cursor, Cursor>,
    single_line_function_cache: FastHashMap<Rc<str>, Rc<CompiledSingleLineFunctionBody>>,
    subs: HashMap<String, Rc<UserSub>>,

    function_call_stack: Vec<Rc<str>>,
    sub_call_stack: Vec<Rc<str>>,
    active_functions: Vec<ActiveFunctionFrame>,
    active_subs: Vec<ActiveSubFrame>,
    // The normal call path reads only the depth; error bookkeeping is lazy and cold.
    routine_error_depth: usize,
    procedural_errors: Option<Box<ProceduralErrorState>>,
    fn_line_owner: HashMap<i32, String>,
    sub_line_owner: HashMap<i32, String>,
    expression_cache: HashMap<String, Rc<Expr>>,
    assignment_cache: HashMap<String, Rc<CompiledAssignment>>,
    for_stack: Vec<ForFrame>,
    while_stack: Vec<WhileFrame>,
    if_stack: Vec<Cursor>,
    gosub_stack: Vec<GosubFrame>,
    active_line_plan: Option<Rc<RetainedLinePlan>>,
    return_line_plan: Option<Rc<RetainedLinePlan>>,
    // Named routines have their own IF stack but share the GOSUB stack.
    // Frames before this base belong to a different, suspended IF stack.
    if_gosub_base: usize,
    pending_if_branch: Option<Cursor>,
    timers: Vec<BasicTimer>,
    timer_isr_stack: Vec<TimerInterruptState>,
    timer_isr_markers: Vec<usize>,
    current_interrupt_priority: i32,
    mouse_handlers: HashMap<String, i32>,
    mouse_state: MouseSnapshot,
    mouse_event_queue: VecDeque<QueuedMouseEvent>,
    mouse_wheel_event: Option<MouseWheelEvent>,
    mouse_event_consumed: bool,
    interrupts_enabled: bool,
    handling_mouse_event: bool,
    error_handler_line: Option<i32>,
    root_label_handler: Option<String>,
    error_resume_next: bool,
    handling_error: bool,
    last_error: Option<RuntimeErrorState>,
    stopped_cursor: Option<Cursor>,
    pause_deadline: Option<(Cursor, Instant)>,
    key_queue: VecDeque<u8>,
    output: String,
    stream_output: bool,
    line_open: bool,
    output_col: usize,
    print_escape_generation: u64,
    print_zone: usize,
    ansi_output: bool,
    #[cfg(test)]
    print_color_depth_for_test: Option<console::PrintColorDepth>,
    pub graphics: Graphics,
    active_mesh_scene: ActiveMeshScene,
    mesh_shadow_map: Option<MeshShadowMap>,
    mesh_light_maps: [Option<std::sync::Arc<crate::graphics::LightMap>>; mesh_ops::SHADOW_SLOTS],
    graphics_window: Option<GraphicsWindow>,
    graphics_fullscreen_requested: bool,
    graphics_sync_enabled: bool,
    graphics_mouse_cursor_visible: bool,
    graphics_window_position: Option<(isize, isize)>,
    graphics_window_enabled: bool,
    graphics_window_suppressed: bool,
    graphics_window_dirty: bool,
    graphics_window_used_this_run: bool,
    graphics_window_used_by_immediate: bool,
    graphics_window_closed_by_current_run: bool,
    stale_graphics_window_poll_counter: u32,
    graphics_window_pump_check_skip: u8,
    last_graphics_window_pump: Instant,
    last_graphics_window_present: Instant,
    last_frame_command_present: Option<Instant>,
    rng: SimpleRng,
    mat_base: i32,
    angle_degrees: bool,
    trace: bool,
    end_requested: bool,
    function_return_requested: bool,
    sub_return_requested: bool,
    repeat_current_command: bool,
    restart_run_loop: bool,
    program_transfer_generation: u64,
    run_depth: usize,
    test_interrupt_requested: bool,
    current_line: Option<i32>,
    debugger_state: Option<Box<InterpreterDebuggerState>>,
}

impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}

impl Interpreter {
    pub fn new() -> Self {
        let root_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            program: Program::default(),
            imported_modules: HashMap::new(),
            active_module: None,
            data_files: DataFiles::default(),
            audio: AudioSystem::new(),
            sound_handlers: [None; 3],
            has_sound_handlers: false,
            next_sound_poll: Instant::now(),
            sound_poll_forced: false,
            sound_isr_markers: Vec::new(),
            pending_sounds: Vec::new(),
            command_cache: HashMap::new(),
            prepared_block_lines: HashSet::new(),
            execution_source_cache: HashMap::new(),
            compiled_line_cache: Rc::from(Vec::<Rc<[Rc<CachedCommand>]>>::new().into_boxed_slice()),
            line_index_cache: HashMap::new(),
            line_numbers_cache: Rc::from(Vec::<i32>::new().into_boxed_slice()),
            line_labels: HashMap::new(),
            label_generation: 0,
            symbolic_callbacks: HashMap::new(),
            compiling_line: None,
            next_after_for_cache: HashMap::new(),
            wend_after_while_cache: HashMap::new(),
            next_if_branch_cache: HashMap::new(),
            after_end_if_cache: HashMap::new(),
            immediate_commands: None,
            root_dir: root_dir.clone(),
            current_dir: root_dir,
            program_dir: None,
            packed_files: None,
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            pack_export_enabled: false,
            numeric_variables: NumericVariables::default(),
            string_variables: StringVariables::default(),
            identifier_case: HashMap::new(),
            arrays: ArrayVariables::default(),
            sub_runtime: Box::default(),
            array_aliases: FastHashMap::default(),
            data: Vec::new(),
            data_line_starts: HashMap::new(),
            data_pointer: 0,
            functions: HashMap::new(),
            immediate_functions: HashMap::new(),
            routines_prepared: false,
            routine_definition_skips: HashMap::new(),
            single_line_function_cache: FastHashMap::default(),
            subs: HashMap::new(),

            function_call_stack: Vec::new(),
            sub_call_stack: Vec::new(),
            active_functions: Vec::new(),
            active_subs: Vec::new(),
            routine_error_depth: 0,
            procedural_errors: None,
            fn_line_owner: HashMap::new(),
            sub_line_owner: HashMap::new(),
            expression_cache: HashMap::new(),
            assignment_cache: HashMap::new(),
            for_stack: Vec::new(),
            while_stack: Vec::new(),
            if_stack: Vec::new(),
            gosub_stack: Vec::new(),
            active_line_plan: None,
            return_line_plan: None,
            if_gosub_base: 0,
            pending_if_branch: None,
            timers: Vec::new(),
            timer_isr_stack: Vec::new(),
            timer_isr_markers: Vec::new(),
            current_interrupt_priority: -1,
            mouse_handlers: HashMap::new(),
            mouse_state: MouseSnapshot::default(),
            mouse_event_queue: VecDeque::new(),
            mouse_wheel_event: None,
            mouse_event_consumed: false,
            interrupts_enabled: true,
            handling_mouse_event: false,
            error_handler_line: None,
            root_label_handler: None,
            error_resume_next: false,
            handling_error: false,
            last_error: None,
            stopped_cursor: None,
            pause_deadline: None,
            key_queue: VecDeque::new(),
            output: String::new(),
            stream_output: false,
            line_open: false,
            output_col: 0,
            print_escape_generation: 0,
            print_zone: default_print_zone(),
            ansi_output: console::ansi_enabled(),
            #[cfg(test)]
            print_color_depth_for_test: None,
            graphics: Graphics::default(),
            active_mesh_scene: ActiveMeshScene::default(),
            mesh_shadow_map: None,
            mesh_light_maps: Default::default(),
            graphics_window: None,
            graphics_fullscreen_requested: false,
            graphics_sync_enabled: false,
            graphics_mouse_cursor_visible: true,
            graphics_window_position: None,
            graphics_window_enabled: graphics_window_enabled(false),
            graphics_window_suppressed: false,
            graphics_window_dirty: false,
            graphics_window_used_this_run: false,
            graphics_window_used_by_immediate: false,
            graphics_window_closed_by_current_run: false,
            stale_graphics_window_poll_counter: 0,
            graphics_window_pump_check_skip: 0,
            last_graphics_window_pump: Instant::now(),
            last_graphics_window_present: Instant::now(),
            last_frame_command_present: None,
            rng: SimpleRng::new(5489),
            mat_base: 0,
            angle_degrees: false,
            trace: false,
            end_requested: false,
            function_return_requested: false,
            sub_return_requested: false,
            repeat_current_command: false,
            restart_run_loop: false,
            program_transfer_generation: 0,
            run_depth: 0,
            test_interrupt_requested: false,
            current_line: None,
            debugger_state: None,
        }
    }

    pub fn take_output(&mut self) -> String {
        std::mem::take(&mut self.output)
    }

    pub fn request_interrupt_for_test(&mut self) {
        self.test_interrupt_requested = true;
    }

    pub fn set_debugger(&mut self, debugger: Debugger) {
        self.set_debugger_with_terminal(debugger, None);
    }

    fn set_debugger_with_terminal(
        &mut self,
        debugger: Debugger,
        terminal: Option<console::DebugTerminalSession>,
    ) {
        self.clear_debug_array_writes();
        let previous_terminal = {
            let state = self
                .debugger_state
                .get_or_insert_with(|| Box::new(InterpreterDebuggerState::default()));
            let previous_terminal = state.terminal.take();
            state.observer = Some(ExecutionObserver::Debug(debugger));
            state.array_baselines = None;
            state.terminal = terminal;
            state.resume_guards.clear();
            state.resume_relocated = None;
            state.mouse_isr_markers.clear();
            state.active_routines.clear();
            state.control_scopes.clear();
            state.refocus_graphics_on_use = false;
            state.graphics_focus_on_input_only = false;
            previous_terminal
        };
        if let Some(terminal) = previous_terminal {
            let _ = terminal.reveal_runtime_console();
        }
    }

    pub fn clear_debugger(&mut self) -> Option<Debugger> {
        let (debugger, terminal, remove_state) = {
            let state = self.debugger_state.as_mut()?;
            state.resume_guards.clear();
            state.resume_relocated = None;
            state.mouse_isr_markers.clear();
            state.active_routines.clear();
            state.control_scopes.clear();
            state.refocus_graphics_on_use = false;
            state.graphics_focus_on_input_only = false;
            state.array_baselines = None;
            let debugger = state.take_debugger();
            let terminal = state.terminal.take();
            (
                debugger,
                terminal,
                state.observer.is_none() && state.editor_breakpoints.is_empty(),
            )
        };
        if let Some(terminal) = terminal {
            let _ = terminal.reveal_runtime_console();
        }
        if remove_state {
            self.debugger_state = None;
        }
        self.clear_debug_array_writes();
        debugger
    }

    fn clear_debug_array_writes(&mut self) {
        for array in self.arrays.slots.iter_mut().flatten() {
            array.clear_debug_write();
        }
    }

    pub fn debugger(&self) -> Option<&Debugger> {
        self.debugger_state
            .as_ref()
            .and_then(|state| state.debugger())
    }

    pub fn debugger_mut(&mut self) -> Option<&mut Debugger> {
        self.debugger_state
            .as_mut()
            .and_then(|state| state.debugger_mut())
    }

    fn clear_program_breakpoints(&mut self) {
        let Some(state) = self.debugger_state.as_mut() else {
            return;
        };
        state.editor_breakpoints.clear();
        if let Some(debugger) = state.debugger_mut() {
            debugger.clear_breakpoints();
        }
        if state.observer.is_none() {
            self.debugger_state = None;
        }
    }

    fn remove_program_breakpoints(&mut self, start: i32, end: i32) {
        let Some(state) = self.debugger_state.as_mut() else {
            return;
        };
        state
            .editor_breakpoints
            .retain(|line| *line < start || *line > end);
        if let Some(debugger) = state.debugger_mut() {
            let retained = debugger
                .breakpoints()
                .filter(|line| *line < start || *line > end)
                .collect::<Vec<_>>();
            debugger.replace_breakpoints(retained);
        }
        if state.observer.is_none() && state.editor_breakpoints.is_empty() {
            self.debugger_state = None;
        }
    }

    fn replace_editor_breakpoints(&mut self, breakpoints: HashSet<i32>) {
        if breakpoints.is_empty() {
            if let Some(state) = self.debugger_state.as_mut() {
                state.editor_breakpoints.clear();
                if state.observer.is_none() {
                    self.debugger_state = None;
                }
            }
            return;
        }
        self.debugger_state
            .get_or_insert_with(|| Box::new(InterpreterDebuggerState::default()))
            .editor_breakpoints = breakpoints;
    }

    pub fn set_stream_output(&mut self, enabled: bool) {
        self.stream_output = enabled;
    }

    /// Enables PACK in the native AVL BASIC console, whose binary is the export template.
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    pub fn enable_pack_export(&mut self) {
        self.pack_export_enabled = true;
    }

    /// Enables graphics by default when a packaged program has no terminal.
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    pub fn enable_pack_gui(&mut self) {
        self.graphics_window_enabled = graphics_window_enabled(true);
    }

    pub fn print_banner(&mut self) {
        self.write_line(concat!(
            "AVL BASIC v",
            env!("CARGO_PKG_VERSION_MAJOR"),
            ".",
            env!("CARGO_PKG_VERSION_MINOR")
        ));
        self.write_line("BASIC interpreter written in Rust");
        self.write_line("Copyright 2024-2026 Jos\u{00e9} Antonio \u{00c1}vila");
        self.write_line(
            "This is free software under the MIT License. You may redistribute it under its terms.",
        );
        self.write_line("This program comes with ABSOLUTELY NO WARRANTY. See COPYING.");
        self.write_line("Type HELP <topic> for syntax and parameters.");
    }

    pub fn repl(&mut self) -> i32 {
        #[cfg(windows)]
        {
            use std::io::IsTerminal;
            if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
                self.audio.prepare_interactive_audio();
            }
        }
        let _ = console::install_ctrl_c_handler();
        self.set_stream_output(true);
        self.print_banner();
        print!("{}", self.take_output());
        let mut suppress_ready = false;
        loop {
            self.current_line = None;
            if !suppress_ready {
                println!("{}", console::prompt_text(self.ansi_output, "Ready"));
            }
            let identifier_case = self.identifier_case.clone();
            match console::read_highlighted_line_with_idle(
                "",
                "",
                self.ansi_output,
                Some(&identifier_case),
                || self.pump_graphics_window_for_console(),
            ) {
                Ok(line) => {
                    let line = line.trim_end_matches(&['\r', '\n'][..]);
                    let normalized = console::normalize_code(line);
                    let is_program_line = starts_with_line_number(normalized.trim());
                    let exit_command = line.trim();
                    if exit_command.eq_ignore_ascii_case("EXIT")
                        || exit_command.eq_ignore_ascii_case("QUIT")
                        || exit_command.eq_ignore_ascii_case("SYSTEM")
                    {
                        if let Err(error) = self.data_files.close_all() {
                            eprintln!("{}", error.display_for_basic());
                            return 1;
                        }
                        return 0;
                    }
                    if let Err(err) = self.process_immediate(line) {
                        suppress_ready = false;
                        self.finish_output_line();
                        self.write_line(&console::error_diagnostic_text(self.ansi_output, &err));
                    } else {
                        suppress_ready = is_program_line || line.trim().is_empty();
                    }
                    print!("{}", self.take_output());
                }
                Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => return 0,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {
                    if self.stop_prompt_audio() {
                        suppress_ready = false;
                        continue;
                    }
                    println!(
                        "{}",
                        console::error_text(
                            self.ansi_output,
                            "Interrupted by user. Exiting interpreter."
                        )
                    );
                    return 0;
                }
                Err(_) => return 1,
            }
        }
    }

    fn stop_prompt_audio(&mut self) -> bool {
        if !self.audio.poll_after_program() {
            return false;
        }
        self.audio.stop_all();
        self.pending_sounds.clear();
        console::clear_interrupt_requested();
        true
    }

    /// Keeps a directly launched program alive until its remaining audio ends.
    /// Ctrl+C cancels playback; BASIC event handlers are never resumed here.
    pub fn wait_for_audio(&mut self) -> BasicResult<()> {
        self.current_line = None;
        while self.audio.poll_after_program() {
            if let Err(error) = self.pump_graphics_window_if_due() {
                self.audio.stop_all();
                return Err(error);
            }
            if self.test_interrupt_requested || console::take_interrupt_requested() {
                self.test_interrupt_requested = false;
                self.audio.stop_all();
                console::flush_pending_input();
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }

    /// Only the initial command-line file can establish a new virtual root.
    pub fn load_cli_file(&mut self, path: &Path) -> BasicResult<()> {
        self.load_file(path)?;
        let Some(parent) = self.program_dir.as_deref() else {
            return Ok(());
        };
        let root = self.canonical_root_dir();
        // Keep explicit mounts such as samples/ in the launch tree. Resolve
        // the host directory only when the path is outside that logical tree.
        if let Some(relative) = self.virtual_base_relative(parent, &root)? {
            self.program_dir = Some(root.join(relative));
        } else {
            let directory = parent.canonicalize().map_err(file_io_error)?;
            self.root_dir = directory.clone();
            self.current_dir = directory.clone();
            self.program_dir = Some(directory);
        }
        Ok(())
    }

    pub fn load_file(&mut self, path: &Path) -> BasicResult<()> {
        self.program = read_program_file(path)?;
        self.clear_program_breakpoints();
        self.clear_runtime()?;
        self.clear_command_caches();
        self.program_dir = path.parent().map(Path::to_path_buf);
        self.refresh_identifier_case_from_program();
        Ok(())
    }

    fn refresh_identifier_case_from_program(&mut self) {
        self.identifier_case = self.program_identifier_case();
        self.normalize_program_identifier_case();
    }

    fn normalize_program_identifier_case(&mut self) {
        self.program
            .transform_code(|code| apply_identifier_case(code, &self.identifier_case));
    }

    fn store_program_line(&mut self, source: &str, overwrite_case: bool) -> BasicResult<()> {
        let line_number = numbered_line_number(source);
        let deletes_line = numbered_line_code(source).is_some_and(|code| code.trim().is_empty());
        self.program.add_source_line(source)?;
        if deletes_line {
            if let Some(line_number) = line_number {
                self.remove_program_breakpoints(line_number, line_number);
            }
            self.refresh_identifier_case_from_program();
        } else {
            self.record_identifier_case_from_numbered_line(source, overwrite_case);
            if overwrite_case {
                // An explicit EDIT changes the chosen spelling in every stored reference.
                self.normalize_program_identifier_case();
            } else {
                let normalized = apply_identifier_case(source, &self.identifier_case);
                self.program.add_source_line(&normalized)?;
            }
        }
        self.clear_command_caches();
        self.invalidate_continuation_after_program_change();
        Ok(())
    }

    fn normalize_merged_program_text(&self, text: &str) -> BasicResult<String> {
        let mut program = Program::default();
        program.load_text(text)?;
        let mut cases = self.identifier_case.clone();
        for line in program.line_numbers() {
            record_identifier_case_forms(program.get(line).unwrap_or(""), &mut cases, false);
        }
        let mut normalized = String::with_capacity(text.len());
        // Keep bare line numbers: in MERGE they delete existing lines.
        for line in text.lines() {
            normalized.push_str(&apply_identifier_case(line, &cases));
            normalized.push('\n');
        }
        Ok(normalized)
    }

    fn program_identifier_case(&self) -> HashMap<String, String> {
        let mut cases = HashMap::new();
        let codes: Vec<String> = self
            .program
            .line_numbers()
            .into_iter()
            .filter_map(|line| self.program.get(line).map(str::to_string))
            .collect();
        for code in codes {
            record_identifier_case_forms(&code, &mut cases, false);
        }
        cases
    }

    fn record_identifier_case_from_numbered_line(&mut self, source: &str, overwrite: bool) {
        if let Some(code) = numbered_line_code(source) {
            self.record_identifier_case_from_code(code, overwrite);
        }
    }

    fn record_identifier_case_from_code(&mut self, source: &str, overwrite: bool) {
        record_identifier_case_forms(source, &mut self.identifier_case, overwrite);
    }

    pub fn run_loaded(&mut self) -> BasicResult<RunOutcome> {
        self.run_loaded_from(None)
    }

    pub fn run_loaded_from(&mut self, start_line: Option<i32>) -> BasicResult<RunOutcome> {
        let mut start_line = start_line;
        loop {
            self.prepare_run()?;
            self.immediate_functions.clear();
            self.rebuild_data();
            self.rebuild_command_cache();
            self.ensure_routine_catalog()?;
            let line_idx = if let Some(line) = start_line {
                self.line_index(line)
                    .ok_or_else(|| self.err(ErrorCode::TargetLineNotFound))?
            } else {
                0
            };
            if let Some(line) = start_line {
                self.validate_function_jump(
                    line,
                    &Cursor {
                        line_idx,
                        cmd_idx: 0,
                    },
                    false,
                )?;
            }
            let result = self.run_from(Cursor {
                line_idx,
                cmd_idx: 0,
            });
            if self.prepare_debug_restart(&result) {
                start_line = None;
                continue;
            }
            return normalize_debug_abort(result);
        }
    }

    fn prepare_debug_restart(&mut self, result: &BasicResult<RunOutcome>) -> bool {
        if self.run_depth != 0
            || !result
                .as_ref()
                .err()
                .is_some_and(|error| error.detail.as_deref() == Some(DEBUG_RESTART_DETAIL))
        {
            return false;
        }
        // Called outside every nested BASIC/Rust invocation: saved local
        // bindings have already been restored before the fresh run clears them.
        self.functions.clear();
        self.single_line_function_cache.clear();
        self.clear_sub_catalog();
        self.fn_line_owner.clear();
        self.sub_line_owner.clear();
        self.expression_cache.clear();
        if let Some(debugger) = self.debugger_mut() {
            debugger.request_pause();
        }
        true
    }

    fn finish_debug_continuation(
        &mut self,
        result: BasicResult<RunOutcome>,
    ) -> BasicResult<RunOutcome> {
        if self.prepare_debug_restart(&result) {
            self.run_loaded()
        } else {
            normalize_debug_abort(result)
        }
    }

    pub fn process_immediate(&mut self, line: &str) -> BasicResult<()> {
        self.graphics_window_used_by_immediate = false;
        let result = self.process_immediate_inner(line);
        if result.is_err() {
            self.audio.stop_all();
            self.pending_sounds.clear();
        }
        if self.current_line.is_none()
            && (self.graphics_window_used_by_immediate || result.is_err())
            && (result.is_err()
                || !self
                    .graphics_window
                    .as_ref()
                    .is_some_and(|window| window.is_fullscreen()))
        {
            focus_console_window(self.graphics_window.as_mut());
        }
        self.graphics_window_used_by_immediate = false;
        result
    }

    fn process_immediate_inner(&mut self, line: &str) -> BasicResult<()> {
        let normalized = console::normalize_code(line);
        let trimmed = normalized.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        self.current_line = None;
        self.end_requested = false;
        self.function_return_requested = false;
        self.sub_return_requested = false;
        self.repeat_current_command = false;
        self.restart_run_loop = false;
        self.graphics_window_suppressed = false;
        self.key_queue.clear();
        if let Some(window) = self.graphics_window.as_mut() {
            window.clear_transient_input();
        }
        if starts_with_line_number(trimmed) {
            self.store_program_line(trimmed, false)?;
            return Ok(());
        }
        let upper = trimmed.to_ascii_uppercase();
        if split_commands(trimmed).len() == 1 && self.execute_immediate_special(trimmed)? {
            return Ok(());
        }
        let commands = split_commands(trimmed);
        if let Some(first_command) = commands.first() {
            let first_upper = first_command.to_ascii_uppercase();
            if let Some(arg) = immediate_arg(first_command, &first_upper, "GOTO") {
                self.execute_immediate_goto(arg)?;
                return Ok(());
            }
        }
        self.record_identifier_case_from_code(trimmed, false);
        if upper != "CLEAR" {
            self.ensure_routine_catalog()?;
        }
        for command in &commands {
            reject_conditional_routine_definitions(
                command,
                ErrorCode::RoutineDefinitionNotAtTopLevel,
            )?;
        }
        let (commands, metadata) = self.prepare_immediate_commands(trimmed)?;
        let saved_commands = self.immediate_commands.replace(commands.clone());
        let saved_for_stack = std::mem::take(&mut self.for_stack);
        let saved_while_stack = std::mem::take(&mut self.while_stack);
        let saved_if_stack = std::mem::take(&mut self.if_stack);
        let saved_if_gosub_base =
            std::mem::replace(&mut self.if_gosub_base, self.gosub_stack.len());
        let saved_pending_if = self.pending_if_branch.take();
        let saved_stopped_cursor = self.stopped_cursor;
        let saved_transfer_generation = self.program_transfer_generation;
        let saved_numeric_table = self.numeric_variables.table_id;
        let result = self.execute_immediate_commands(&commands, &metadata, trimmed);
        self.immediate_commands = saved_commands;
        // Prompt loops have their own scopes, including after an error. A
        // transfer into a new or resumed program keeps that program's scopes.
        if self.program_transfer_generation == saved_transfer_generation
            && self.numeric_variables.table_id == saved_numeric_table
            && self.stopped_cursor == saved_stopped_cursor
        {
            self.for_stack = saved_for_stack;
            self.while_stack = saved_while_stack;
            self.if_stack = saved_if_stack;
            self.if_gosub_base = saved_if_gosub_base.min(self.gosub_stack.len());
            self.pending_if_branch = saved_pending_if;
        }
        result
    }

    fn execute_immediate_special(&mut self, source: &str) -> BasicResult<bool> {
        let help_immediate = console::is_help_immediate_line(source);
        let normalized = console::normalize_code(source);
        let trimmed = normalized.trim();
        let upper = trimmed.to_ascii_uppercase();
        if matches!(upper.as_str(), "EXIT" | "QUIT" | "SYSTEM") {
            self.data_files.close_all()?;
            return Ok(true);
        }
        if upper == "NEW" {
            self.program.clear();
            self.program_dir = None;
            self.clear_program_breakpoints();
            self.clear_command_caches();
            self.clear_runtime()?;
            self.identifier_case.clear();
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "LIST") {
            let listing = self.render_program_list_range(arg)?;
            self.output.push_str(&listing);
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "FILES") {
            self.execute_files(arg)?;
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "CAT") {
            self.execute_files(arg)?;
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "CD") {
            self.execute_cd(arg)?;
            return Ok(true);
        }
        if !is_assignment(trimmed) {
            if help_immediate {
                if let Some(arg) = immediate_arg(trimmed, &upper, "HELP") {
                    self.execute_help(arg)?;
                    return Ok(true);
                }
            }
            if let Some(arg) = immediate_arg(trimmed, &upper, "PACK") {
                #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
                if !self.pack_export_enabled {
                    return Err(self.err(ErrorCode::InvalidArgument)
                        .with_detail("PACK requires the native AVL BASIC console."));
                }
                let messages = crate::pack::run_command(
                    arg,
                    |source| self.resolve_bas_path_text(source, &self.current_dir),
                    |output| self.resolve_virtual_path_text(output, &self.current_dir),
                )?;
                self.finish_output_line();
                for message in messages {
                    self.write_line(&message);
                }
                return Ok(true);
            }
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "SAVE") {
            let path = self.resolve_bas_literal_arg(arg)?;
            self.save_file(&path)?;
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "LOAD") {
            let path = self.resolve_load_literal_arg(arg)?;
            self.load_file(&path)?;
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "RUN") {
            self.execute_immediate_run(arg)?;
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "CONT") {
            if !arg.trim().is_empty() {
                return Err(self.err(ErrorCode::Syntax));
            }
            let cursor = self
                .stopped_cursor
                .clone()
                .ok_or_else(|| BasicError::new(ErrorCode::NoStoppedProgram))?;
            self.stopped_cursor = None;
            let result = self.run_from(cursor);
            self.finish_debug_continuation(result)?;
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "RENUM") {
            self.execute_renum(arg)?;
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "DELETE") {
            self.execute_delete_lines(arg)?;
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "EDIT") {
            self.execute_edit(arg)?;
            return Ok(true);
        }
        if upper == "PROFILE" {
            self.execute_profile()?;
            return Ok(true);
        }
        if let Some(arg) = immediate_arg(trimmed, &upper, "DEBUG") {
            self.execute_debug(arg)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn prepare_immediate_commands(
        &mut self,
        source: &str,
    ) -> BasicResult<(Rc<[Rc<CachedCommand>]>, Vec<ExecutionMetadata>)> {
        let mut commands = Vec::new();
        let mut metadata = Vec::new();
        let mut visible_statement = 0;
        for span in split_command_ranges(source) {
            self.append_cached_commands_for_execution(
                &source[span.clone()],
                span.start,
                true,
                &mut commands,
                &mut metadata,
                &mut visible_statement,
            );
        }
        // Keep normal immediate dispatch except for inline IF control and
        // READ's validated targets, which use the same semantics in both modes.
        for (command, metadata) in commands.iter_mut().zip(&metadata) {
            if matches!(
                command.as_ref(),
                CachedCommand::InlineIfGuard { .. }
                    | CachedCommand::InlineJump { .. }
                    | CachedCommand::Read(_)
            ) {
                continue;
            }
            if let Some(span) = metadata.source_span() {
                let text = &source[span];
                let text = if matches!(
                    command.as_ref(),
                    CachedCommand::GotoConst { .. } | CachedCommand::Symbolic(_)
                ) && (text.trim().parse::<i32>().is_ok()
                    || crate::labels::label_identifier(text.trim()))
                {
                    format!("GOTO {text}")
                } else {
                    text.to_string()
                };
                *command = Rc::new(CachedCommand::Raw(Rc::from(text)));
            }
        }
        validate_immediate_structure(&commands)?;
        Ok((Rc::from(commands.into_boxed_slice()), metadata))
    }

    fn execute_immediate_commands(
        &mut self,
        commands: &[Rc<CachedCommand>],
        metadata: &[ExecutionMetadata],
        source: &str,
    ) -> BasicResult<()> {
        let mut cursor = Cursor {
            line_idx: 0,
            cmd_idx: 0,
        };
        while cursor.line_idx == 0 && cursor.cmd_idx < commands.len() {
            self.check_user_interrupt(&cursor)?;
            let command = commands[cursor.cmd_idx].clone();
            let before = cursor.clone();
            let stopped_before = self.stopped_cursor.clone();
            let next = Cursor {
                line_idx: cursor.line_idx,
                cmd_idx: cursor.cmd_idx + 1,
            };
            self.execute_cached_command(command.as_ref(), &mut cursor, &[])
                .map_err(|error| {
                    with_statement_context(error, None, source, metadata, before.cmd_idx, false)
                })?;
            if self.restart_run_loop {
                // CHAIN entered at the prompt transfers into the stored
                // program without RUN's variable and file reset.
                self.restart_run_loop = false;
                let result = self.run_from(cursor);
                let result = self.finish_debug_continuation(result);
                self.current_line = None;
                result?;
                break;
            }
            if self.end_requested
                || (self.stopped_cursor.is_some() && self.stopped_cursor != stopped_before)
                || self.function_return_requested
                || self.sub_return_requested
            {
                break;
            }
            if self.repeat_current_command {
                self.repeat_current_command = false;
                continue;
            }
            if cursor != before {
                continue;
            }
            cursor = next;
        }
        self.check_user_interrupt(&cursor)?;
        self.end_requested = false;
        self.function_return_requested = false;
        self.sub_return_requested = false;
        Ok(())
    }

    fn invalidate_continuation_after_program_change(&mut self) {
        self.stopped_cursor = None;
        self.return_line_plan = None;
    }

    fn execute_immediate_run(&mut self, arg: &str) -> BasicResult<()> {
        let arg = arg.trim();
        let start_line = if arg.is_empty() {
            None
        } else if arg.starts_with('"') {
            let path = self.resolve_bas_literal_arg(arg)?;
            self.load_file(&path)?;
            None
        } else if let Some(line) = parse_line_number_literal(arg) {
            Some(line)
        } else if crate::labels::label_identifier(arg) {
            Some(self.line_reference(arg, true, ErrorCode::InvalidLineNumber)?)
        } else {
            let _ = self.resolve_bas_literal_arg(arg)?;
            None
        };
        let result = self.run_loaded_from(start_line);
        self.current_line = None;
        result?;
        Ok(())
    }

    fn execute_immediate_goto(&mut self, arg: &str) -> BasicResult<()> {
        let line = self.line_reference(arg, true, ErrorCode::InvalidLineNumber)?;
        if self.command_cache.is_empty() || self.compiled_line_cache.is_empty() {
            self.rebuild_command_cache();
        }
        let line_idx = self
            .line_index(line)
            .ok_or_else(|| self.err(ErrorCode::TargetLineNotFound))?;
        if self.stopped_cursor.is_none() {
            return Err(self.err(ErrorCode::NoStoppedProgram));
        }
        let target = Cursor {
            line_idx,
            cmd_idx: 0,
        };
        self.ensure_routine_catalog()?;
        self.validate_function_jump(line, &target, false)?;
        // Resuming at a different line has the same IF-scope rules as GOTO
        // during execution; CONT alone must leave the stack untouched.
        self.reconcile_if_stack_for_jump(&target)?;
        self.stopped_cursor = None;
        self.return_line_plan = None;
        self.end_requested = false;
        self.function_return_requested = false;
        self.sub_return_requested = false;
        self.repeat_current_command = false;
        self.restart_run_loop = false;
        let result = self.run_from(target);
        let result = self.finish_debug_continuation(result);
        self.current_line = None;
        result?;
        Ok(())
    }

    fn known_label(&mut self, source: &str, root: bool) -> BasicResult<Option<i32>> {
        let name = source.trim();
        if !crate::labels::label_identifier(name) {
            return Ok(None);
        }
        if root && !self.routines_prepared {
            return self.root_tool_label(name);
        }
        self.ensure_routine_catalog()?;
        let scope = if root {
            "root".to_string()
        } else {
            self.current_line
                .map_or_else(|| "root".to_string(), |line| self.label_scope(line))
        };
        Ok(self
            .line_labels
            .get(&(scope, name.to_ascii_uppercase()))
            .copied())
    }

    fn root_tool_label(&self, name: &str) -> BasicResult<Option<i32>> {
        // LIST/EDIT/DELETE must remain usable while an unrelated jump or a
        // routine body is unfinished. Discover lexical ownership without
        // executing or validating the program's control-flow destinations.
        let mut routines = Vec::new();
        let mut found = None;
        for line in self.program.line_numbers() {
            let source = self.program.get(line).unwrap_or("");
            if routines.is_empty()
                && crate::labels::label_definition(source)
                    .is_some_and(|label| label.eq_ignore_ascii_case(name))
            {
                if let Some(previous) = found {
                    return Err(BasicError::new(ErrorCode::Syntax).at_line(line)
                        .with_detail(format!("Duplicate label '{name}' in scope root (first declared at line {previous})")));
                }
                found = Some(line);
            }
            for command in split_commands(source) {
                let text = command.trim().to_ascii_uppercase();
                if first_word_is(&text, "DEF") {
                    let body = text[3..].trim_start();
                    if first_word_is(body, "SUB") {
                        routines.push("SUB");
                    } else if body.starts_with("FN") && !body.contains('=') {
                        routines.push("FN");
                    }
                } else if text == "SUBEND" && routines.last() == Some(&"SUB") {
                    routines.pop();
                } else if text == "FNEND" && routines.last() == Some(&"FN") {
                    routines.pop();
                }
            }
        }
        Ok(found)
    }

    fn line_reference(&mut self, source: &str, root: bool, invalid: ErrorCode) -> BasicResult<i32> {
        if let Some(line) = parse_line_number_literal(source) {
            return Ok(line);
        }
        let name = source.trim();
        if !crate::labels::label_identifier(name) {
            return Err(self.err(invalid));
        }
        self.known_label(name, root)?.ok_or_else(|| {
            let scope = if root {
                "root".to_string()
            } else {
                self.current_line
                    .map_or_else(|| "root".to_string(), |line| self.label_scope(line))
            };
            self.err(ErrorCode::TargetLineNotFound)
                .with_detail(format!("Undefined label '{name}' in scope {scope}"))
        })
    }

    fn line_range(
        &mut self,
        source: &str,
        single_invalid: ErrorCode,
        range_invalid: ErrorCode,
    ) -> BasicResult<LineRangeSpec> {
        if !source
            .bytes()
            .any(|ch| ch.is_ascii_alphabetic() || ch == b'_')
        {
            return parse_line_range_spec(source, single_invalid, range_invalid);
        }
        if let Some((start, end)) = source.trim().split_once('-') {
            let start = if start.trim().is_empty() {
                None
            } else {
                Some(self.line_reference(start, true, range_invalid)?)
            };
            let end = if end.trim().is_empty() {
                None
            } else {
                Some(self.line_reference(end, true, range_invalid)?)
            };
            if start.is_some() && end.is_some() && start > end {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            Ok(LineRangeSpec::Range(start, end))
        } else {
            Ok(LineRangeSpec::Single(self.line_reference(
                source,
                true,
                single_invalid,
            )?))
        }
    }

    fn validate_callback_target(&self, line: i32) -> BasicResult<()> {
        if self.function_for_line(line).is_some() || self.sub_for_line(line).is_some() {
            return Err(self.err(ErrorCode::InvalidTargetLine));
        }
        Ok(())
    }

    fn callback_reference(
        &mut self,
        key: &CallbackId,
        source: &str,
    ) -> BasicResult<(i32, Option<SymbolicCallback>)> {
        if let Some(line) = parse_line_number_literal(source) {
            return Ok((line, None));
        }
        self.ensure_routine_catalog()?;
        if let Some(binding) = self.symbolic_callbacks.get(key) {
            if binding.generation == self.label_generation
                && binding.name.eq_ignore_ascii_case(source.trim())
            {
                return Ok((binding.line, Some(binding.clone())));
            }
        }
        let line = self.line_reference(source, true, ErrorCode::InvalidLineNumber)?;
        Ok((
            line,
            Some(SymbolicCallback {
                name: source.trim().to_string(),
                line,
                generation: self.label_generation,
            }),
        ))
    }

    fn set_callback_binding(&mut self, key: CallbackId, binding: Option<SymbolicCallback>) {
        if let Some(binding) = binding {
            self.symbolic_callbacks.insert(key, binding);
        } else if !self.symbolic_callbacks.is_empty() {
            self.symbolic_callbacks.remove(&key);
        }
    }

    fn callback_target(&mut self, key: &CallbackId, numeric: i32) -> BasicResult<i32> {
        let Some(binding) = self.symbolic_callbacks.get(key) else {
            return Ok(numeric);
        };
        if binding.generation == self.label_generation {
            return Ok(binding.line);
        }
        let name = binding.name.clone();
        let line = self.line_reference(&name, true, ErrorCode::InvalidLineNumber)?;
        self.validate_callback_target(line)?;
        let generation = self.label_generation;
        self.symbolic_callbacks.insert(
            key.clone(),
            SymbolicCallback {
                name,
                line,
                generation,
            },
        );
        Ok(line)
    }

    fn execute_renum(&mut self, args: &str) -> BasicResult<()> {
        let parts = if args.trim().is_empty() {
            Vec::new()
        } else {
            args.split(',')
                .map(|part| part.trim().to_string())
                .collect()
        };
        if parts.len() > 4 {
            return Err(self.err(ErrorCode::Syntax));
        }
        let new_start = if let Some(part) = parts.get(0).filter(|part| !part.trim().is_empty()) {
            parse_line_number_literal(part).ok_or_else(|| self.err(ErrorCode::Syntax))?
        } else {
            10
        };
        let step = if let Some(part) = parts.get(1).filter(|part| !part.trim().is_empty()) {
            parse_line_number_literal(part).ok_or_else(|| self.err(ErrorCode::Syntax))?
        } else {
            10
        };
        let old_start = if let Some(part) = parts.get(2).filter(|part| !part.trim().is_empty()) {
            self.line_reference(part, true, ErrorCode::Syntax)?
        } else {
            0
        };
        let old_end = if let Some(part) = parts.get(3).filter(|part| !part.trim().is_empty()) {
            Some(self.line_reference(part, true, ErrorCode::Syntax)?)
        } else {
            None
        };
        if parts.iter().any(|part| part.trim().is_empty()) && !parts.is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }
        if new_start <= 0
            || step <= 0
            || old_start < 0
            || old_end.is_some_and(|end| end < old_start)
        {
            return Err(self.err(ErrorCode::InvalidArgument));
        }

        let old_lines = self.program.line_numbers();
        let renumbered: Vec<i32> = old_lines
            .iter()
            .copied()
            .filter(|line| *line >= old_start && old_end.is_none_or(|end| *line <= end))
            .collect();
        if renumbered.is_empty() {
            return Err(self.err(ErrorCode::InvalidArgument));
        }

        let mut mapping = HashMap::new();
        let mut next = new_start;
        for old in &renumbered {
            mapping.insert(*old, next);
            next = next
                .checked_add(step)
                .ok_or_else(|| self.err(ErrorCode::InvalidArgument))?;
        }

        let first_new = renumbered
            .first()
            .and_then(|old| mapping.get(old))
            .copied()
            .unwrap_or(new_start);
        let last_new = renumbered
            .last()
            .and_then(|old| mapping.get(old))
            .copied()
            .unwrap_or(first_new);
        let mut seen_new = std::collections::HashSet::new();
        if mapping.values().any(|line| *line <= 0)
            || !mapping.values().all(|line| seen_new.insert(*line))
            || old_lines
                .iter()
                .filter(|line| !mapping.contains_key(line))
                .any(|line| first_new <= *line && *line <= last_new)
        {
            return Err(self.err(ErrorCode::InvalidArgument));
        }

        let mut text = String::new();
        for old in old_lines {
            let new_no = mapping.get(&old).copied().unwrap_or(old);
            let code = self.program.get(old).unwrap_or("");
            let code = renumber_line_references(code, &mapping);
            text.push_str(&format!("{new_no}{code}\n"));
        }
        if let Some(state) = self.debugger_state.as_mut() {
            state.editor_breakpoints = state
                .editor_breakpoints
                .drain()
                .map(|line| mapping.get(&line).copied().unwrap_or(line))
                .collect();
            if let Some(debugger) = state.debugger_mut() {
                let breakpoints = debugger
                    .breakpoints()
                    .map(|line| mapping.get(&line).copied().unwrap_or(line))
                    .collect::<Vec<_>>();
                debugger.replace_breakpoints(breakpoints);
            }
        }
        self.program.load_text(&text)?;
        self.clear_command_caches();
        self.refresh_identifier_case_from_program();
        self.rebuild_data();
        self.data_pointer = 0;
        self.rebuild_command_cache();
        self.invalidate_continuation_after_program_change();
        Ok(())
    }

    fn execute_cd(&mut self, args: &str) -> BasicResult<()> {
        if args.trim().is_empty() {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let path = extract_quoted_path_text(args)?;
        let target = self.resolve_virtual_directory(&path)?;
        if !target.exists() || !target.is_dir() {
            return Err(self.err(ErrorCode::FileNotFound));
        }
        self.current_dir = target;
        Ok(())
    }

    fn execute_help(&mut self, topic: &str) -> BasicResult<()> {
        let lines = help::render(topic)
            .map_err(|detail| self.err(ErrorCode::InvalidValue).with_detail(detail))?;
        self.finish_output_line();
        for line in lines {
            self.write_line(&line);
        }
        Ok(())
    }

    fn execute_files(&mut self, args: &str) -> BasicResult<()> {
        let pattern = if args.trim().is_empty() {
            "*.bas".to_string()
        } else {
            resolve_wildcard_pattern(args)?
        };
        let mut entries = Vec::new();
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.current_dir)
            .map_err(|e| self.err(ErrorCode::InvalidValue).with_detail(e.to_string()))?
        {
            let entry =
                entry.map_err(|e| self.err(ErrorCode::InvalidValue).with_detail(e.to_string()))?;
            let name = entry.file_name().to_string_lossy().to_string();
            let kind = entry
                .file_type()
                .map_err(|e| self.err(ErrorCode::InvalidValue).with_detail(e.to_string()))?;
            if kind.is_dir() || entry.path().is_dir() {
                dirs.push(format!("{name}/"));
            } else if wildcard_matches(&pattern, &name) {
                files.push(name);
            }
        }
        dirs.sort_by_key(|name| name.to_ascii_lowercase());
        files.sort_by_key(|name| name.to_ascii_lowercase());
        entries.extend(dirs);
        entries.extend(files);

        let col_width = entries
            .iter()
            .map(|entry| entry.chars().count())
            .max()
            .map_or(20, |width| 20.max(width + 1));
        let cols = 1.max(4.min(80 / col_width));
        for chunk in entries.chunks(cols) {
            let mut line = String::new();
            for (index, entry) in chunk.iter().enumerate() {
                if index + 1 == chunk.len() {
                    line.push_str(entry);
                } else {
                    line.push_str(&format!("{entry:<col_width$}"));
                }
            }
            self.write_line(&line);
        }
        Ok(())
    }

    fn execute_delete_lines(&mut self, args: &str) -> BasicResult<()> {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            self.program.clear();
            self.clear_program_breakpoints();
            self.clear_command_caches();
            self.identifier_case.clear();
            self.invalidate_continuation_after_program_change();
            return Ok(());
        }
        let range = self.line_range(trimmed, ErrorCode::Syntax, ErrorCode::InvalidArgument)?;
        let lines = self.program.line_numbers();
        if let LineRangeSpec::Single(line) = range {
            if !lines.contains(&line) {
                return Err(self.err(ErrorCode::TargetLineNotFound));
            }
            self.program.delete_range(line, line);
            self.remove_program_breakpoints(line, line);
        } else {
            let (start, end) = range.bounds_for(&lines);
            self.program.delete_range(start, end);
            self.remove_program_breakpoints(start, end);
        }
        self.clear_command_caches();
        self.refresh_identifier_case_from_program();
        self.invalidate_continuation_after_program_change();
        Ok(())
    }

    fn execute_edit(&mut self, args: &str) -> BasicResult<()> {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return self.execute_fullscreen_edit();
        }
        self.execute_edit_line(trimmed)
    }

    fn execute_fullscreen_edit(&mut self) -> BasicResult<()> {
        if !console::interactive_terminal() {
            return Err(self.err(ErrorCode::Unsupported));
        }
        let program_cases = self.program_identifier_case();
        let mut breakpoints = self
            .debugger_state
            .as_ref()
            .map(|state| state.editor_breakpoints.clone())
            .unwrap_or_default();
        if let Some(debugger) = self.debugger() {
            breakpoints.extend(debugger.breakpoints());
        }
        let session = console::FullscreenEditorSession::with_breakpoints(
            self.program_listing_lines(&program_cases),
            breakpoints,
        );

        let program_cases = self.program_identifier_case();
        let outcome = console::edit_fullscreen_session_with_idle(
            session,
            self.ansi_output,
            Some(&program_cases),
            |lines| {
                Self::program_from_editor_lines(lines)
                    .map(|_| ())
                    .map_err(|err| err.display_for_basic())
            },
            || self.pump_graphics_window_for_editor(),
        )
        .map_err(|e| self.err(ErrorCode::InvalidValue).with_detail(e.to_string()))?;

        match outcome {
            console::FullscreenEditOutcome::Apply(next_session) => {
                self.apply_fullscreen_editor_lines(next_session.lines())?;
                self.replace_editor_breakpoints(next_session.breakpoints().clone());
                Ok(())
            }
            console::FullscreenEditOutcome::Cancel => Ok(()),
        }
    }

    fn execute_edit_line(&mut self, args: &str) -> BasicResult<()> {
        let line = self.line_reference(args, true, ErrorCode::InvalidArgument)?;
        let Some(code) = self.program.get(line) else {
            return Err(self.err(ErrorCode::TargetLineNotFound));
        };
        if !console::interactive_terminal() {
            return Err(self.err(ErrorCode::Unsupported));
        }
        let code = apply_identifier_case(code, &self.identifier_case);
        let prefill = format!("{line}{code}");
        let edited = console::read_highlighted_line("", &prefill, self.ansi_output, None)
            .map_err(|e| self.err(ErrorCode::InvalidValue).with_detail(e.to_string()))?;
        let normalized = console::normalize_code(&edited);
        if !normalized.trim().is_empty() {
            self.store_program_line(&normalized, true)?;
        }
        Ok(())
    }

    fn program_listing_lines(&self, cases: &HashMap<String, String>) -> Vec<String> {
        self.program
            .line_numbers()
            .into_iter()
            .map(|line| {
                let code = self.program.get(line).unwrap_or("");
                let code = apply_identifier_case(code, cases);
                format!("{line}{code}")
            })
            .collect()
    }

    fn program_from_editor_lines(lines: &[String]) -> BasicResult<Program> {
        let mut program = Program::default();
        for (idx, line) in lines.iter().enumerate() {
            let normalized = console::normalize_code(line);
            if normalized.trim().is_empty() {
                continue;
            }
            program.add_source_line(&normalized).map_err(|err| {
                let message = err.display_for_basic();
                err.with_detail(format!("Editor line {}. {message}", idx + 1))
            })?;
        }
        Ok(program)
    }

    fn apply_fullscreen_editor_lines(&mut self, lines: &[String]) -> BasicResult<()> {
        let mut program = Self::program_from_editor_lines(lines)?;
        let mut cases = self.program_identifier_case();
        // Existing forms are fixed for this session; new ones follow visible editor order.
        for line in lines {
            if let Some(code) = numbered_line_code(line) {
                record_identifier_case_forms(code, &mut cases, false);
            }
        }
        program.transform_code(|code| apply_identifier_case(code, &cases));
        self.program = program;
        self.clear_command_caches();
        self.refresh_identifier_case_from_program();
        self.invalidate_continuation_after_program_change();
        Ok(())
    }

    fn execute_debug(&mut self, args: &str) -> BasicResult<()> {
        if !args.trim().is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }
        if !console::interactive_terminal() {
            return Err(self.err(ErrorCode::Unsupported));
        }

        let ansi = self.ansi_output;
        let mut inspection_history = console::DebugInspectionHistory::default();
        let terminal = console::DebugTerminalSession::new();
        let pause_terminal = terminal.clone();
        let debugger = Debugger::interactive_editable(move |snapshot, breakpoints, access| {
            console::debug_fullscreen_editable_with_history(
                snapshot,
                breakpoints,
                ansi,
                &pause_terminal,
                &mut inspection_history,
                access,
            )
        });
        let (outcome, stopped_line) =
            self.run_debug_session_with_terminal(debugger, Some(terminal))?;
        match outcome {
            RunOutcome::End => self.write_line("Debug session ended."),
            RunOutcome::Stop => {
                let message = stopped_line.map_or_else(
                    || "Program stopped. CONT resumes it without the debugger.".to_string(),
                    |line| {
                        format!(
                            "Line {line}. Program stopped. CONT resumes it without the debugger."
                        )
                    },
                );
                self.write_line(&message);
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn run_debug_session(&mut self, debugger: Debugger) -> BasicResult<(RunOutcome, Option<i32>)> {
        self.run_debug_session_with_terminal(debugger, None)
    }

    fn run_debug_session_with_terminal(
        &mut self,
        mut debugger: Debugger,
        terminal: Option<console::DebugTerminalSession>,
    ) -> BasicResult<(RunOutcome, Option<i32>)> {
        let mut breakpoints = self
            .debugger_state
            .as_ref()
            .map(|state| state.editor_breakpoints.clone())
            .unwrap_or_default();
        if let Some(active) = self.debugger() {
            breakpoints.extend(active.breakpoints());
        }
        breakpoints.extend(debugger.breakpoints());
        debugger.replace_breakpoints(breakpoints);
        debugger.request_pause();
        self.set_debugger_with_terminal(debugger, terminal);

        // Cleanup must also happen after a BASIC or debugger I/O error.
        let run_result = self.run_loaded();
        let stopped_line = self.current_line;
        self.current_line = None;
        let breakpoints = self
            .clear_debugger()
            .map(|debugger| debugger.breakpoints().collect())
            .unwrap_or_default();
        self.replace_editor_breakpoints(breakpoints);

        run_result.map(|outcome| (outcome, stopped_line))
    }

    fn save_file(&mut self, path: &Path) -> BasicResult<()> {
        if self.packed_files.is_some() {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        if self.program.is_empty() {
            return Err(self
                .err(ErrorCode::InvalidArgument)
                .with_detail("No program in memory."));
        }
        let backup = Self::match_existing_case(path.with_extension("bak"));
        write_program_file(path, &backup, self.program.list().as_bytes())
            .map_err(|e| self.err(ErrorCode::InvalidValue).with_detail(e.to_string()))
    }

    fn resolve_virtual_directory(&self, path: &str) -> BasicResult<PathBuf> {
        self.resolve_virtual_path_text(path, &self.current_dir)
    }

    fn resolve_virtual_path_text(&self, path: &str, base_dir: &Path) -> BasicResult<PathBuf> {
        let root = self.canonical_root_dir();
        self.resolve_under_root(&root, base_dir, path, ParentAtRoot::Clamp)
    }

    fn resolve_under_root(
        &self,
        root: &Path,
        base_dir: &Path,
        path: &str,
        parent_at_root: ParentAtRoot,
    ) -> BasicResult<PathBuf> {
        let normalized = path.replace('\\', "/");
        if normalized.starts_with("//") || has_windows_drive_prefix(&normalized) {
            return Err(self.err(ErrorCode::InvalidArgument));
        }

        let mut relative = if normalized.starts_with('/') {
            PathBuf::new()
        } else {
            self.virtual_base_relative(base_dir, root)?
                .ok_or_else(|| self.err(ErrorCode::InvalidArgument))?
        };
        for part in normalized.split('/') {
            match part {
                "" | "." => (),
                ".." => {
                    if !relative.pop() && matches!(parent_at_root, ParentAtRoot::Reject) {
                        return Err(self.err(ErrorCode::InvalidArgument));
                    }
                }
                _ => relative.push(part),
            }
        }

        // CD and RUN must retain the mount name even if its target is also
        // inside the root. OPEN resolves physical file identity separately.
        let candidate = root.join(relative);
        if !candidate.starts_with(root) {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        Ok(candidate)
    }

    fn canonical_root_dir(&self) -> PathBuf {
        self.root_dir
            .canonicalize()
            .unwrap_or_else(|_| self.root_dir.clone())
    }

    fn virtual_base_relative(&self, base_dir: &Path, root: &Path) -> BasicResult<Option<PathBuf>> {
        let absolute = |dir: &Path| {
            if dir.is_absolute() {
                Ok(dir.to_path_buf())
            } else {
                std::env::current_dir()
                    .map(|cwd| cwd.join(dir))
                    .map_err(|_| self.err(ErrorCode::FileIoError))
            }
        };
        // RUN uses the canonical root, but a command-line program may use its
        // ordinary Windows spelling. Strip either prefix before following any
        // junction, so "samples/.." still means the virtual root.
        let mut base = absolute(base_dir)?;
        // A host path can leave the launch directory and re-enter it, e.g.
        // ../bin/samples/demo.bas. Reduce it before testing either prefix.
        if base.components().any(|c| c == Component::ParentDir) {
            let mut normalized = PathBuf::new();
            for component in base.components() {
                if component == Component::ParentDir {
                    normalized.pop();
                } else {
                    normalized.push(component);
                }
            }
            // On Unix, link/.. can be the physical parent of the link
            // target. Keep the logical name only if it names the directory
            // from which the host actually read the program.
            let actual = base.canonicalize().map_err(file_io_error)?;
            base = if normalized.canonicalize().is_ok_and(|dir| dir == actual) {
                normalized
            } else {
                actual
            };
        }
        let relative = if let Ok(path) = base.strip_prefix(root) {
            path
        } else if let Ok(path) = base.strip_prefix(absolute(&self.root_dir)?) {
            path
        } else {
            // An absolute CLI argument can spell the root with different
            // casing. Find the root itself, retaining the suffix as written.
            return Ok(base
                .ancestors()
                .find(|dir| dir.canonicalize().is_ok_and(|path| path == root))
                .and_then(|prefix| base.strip_prefix(prefix).ok())
                .map(Path::to_path_buf));
        };
        Ok(Some(relative.to_path_buf()))
    }

    fn prepare_run(&mut self) -> BasicResult<()> {
        self.data_files.close_all()?;
        self.reset_audio();
        self.active_mesh_scene = ActiveMeshScene::default();
        self.mesh_shadow_map = None;
        self.mesh_light_maps = Default::default();
        self.graphics.reset_mesh_effects();
        // An earlier demo must not change the renderer for the next RUN.
        self.graphics.antialias = false;
        self.graphics.filters = Default::default();
        self.numeric_variables.clear();
        self.string_variables.clear();
        self.arrays.clear();
        self.sub_runtime.local_array_pool.clear();
        self.array_aliases.clear();
        self.data_pointer = 0;
        self.for_stack.clear();
        self.while_stack.clear();
        self.if_stack.clear();
        self.gosub_stack.clear();
        self.active_line_plan = None;
        self.return_line_plan = None;
        self.if_gosub_base = 0;
        self.pending_if_branch = None;
        self.timers.clear();
        self.symbolic_callbacks.clear();
        self.timer_isr_stack.clear();
        self.timer_isr_markers.clear();
        if let Some(state) = self.debugger_state.as_mut() {
            state.mouse_isr_markers.clear();
            state.active_routines.clear();
            state.control_scopes.clear();
        }
        self.current_interrupt_priority = -1;
        self.mouse_handlers.clear();
        self.mouse_state = MouseSnapshot::default();
        self.mouse_event_queue.clear();
        self.mouse_wheel_event = None;
        self.mouse_event_consumed = false;
        self.key_queue.clear();
        if let Some(window) = self.graphics_window.as_mut() {
            window.clear_transient_input();
        }
        self.interrupts_enabled = true;
        self.handling_mouse_event = false;
        self.graphics_window_suppressed = false;
        self.last_frame_command_present = None;
        self.graphics_window_used_this_run = false;
        self.stale_graphics_window_poll_counter = 0;
        self.last_graphics_window_pump = Instant::now();
        self.error_handler_line = None;
        self.root_label_handler = None;
        self.error_resume_next = false;
        self.handling_error = false;
        self.routine_error_depth = 0;
        self.procedural_errors = None;
        self.last_error = None;
        self.stopped_cursor = None;
        self.pause_deadline = None;
        self.end_requested = false;
        self.function_return_requested = false;
        self.sub_return_requested = false;
        self.repeat_current_command = false;
        self.restart_run_loop = false;
        if let Some(state) = self.debugger_state.as_mut() {
            state.resume_guards.clear();
            state.resume_relocated = None;
            state.active_routines.clear();
            state.refocus_graphics_on_use = false;
            state.graphics_focus_on_input_only = false;
        }
        self.current_line = None;
        self.graphics_window_closed_by_current_run = false;
        self.mat_base = 0;
        self.angle_degrees = false;
        Ok(())
    }

    fn clear_runtime(&mut self) -> BasicResult<()> {
        self.prepare_run()?;
        self.imported_modules.clear();
        self.functions.clear();
        self.immediate_functions.clear();
        self.routines_prepared = false;
        self.routine_definition_skips.clear();
        self.single_line_function_cache.clear();
        self.clear_sub_catalog();
        self.function_call_stack.clear();
        self.sub_call_stack.clear();
        self.active_functions.clear();
        self.active_subs.clear();
        self.fn_line_owner.clear();
        self.sub_line_owner.clear();
        self.error_handler_line = None;
        self.root_label_handler = None;
        self.error_resume_next = false;
        self.expression_cache.clear();
        self.graphics.reset_state();
        Ok(())
    }

    fn run_from(&mut self, cursor: Cursor) -> BasicResult<RunOutcome> {
        let was_top_level = self.run_depth == 0;
        let caller_plan = self.active_line_plan.clone();
        let caller_generation = self.program_transfer_generation;
        self.run_depth += 1;
        let _runtime_raw = if was_top_level {
            console::enter_runtime_raw_mode().ok()
        } else {
            None
        };
        let mut result = if self
            .debugger_state
            .as_ref()
            .is_some_and(|state| state.observer.is_some())
        {
            self.run_with_observer(cursor)
        } else if !self.prepared_block_lines.is_empty() && self.function_call_stack.is_empty() {
            self.run_from_inner_prepared(cursor)
        } else {
            self.run_from_inner(cursor)
        };
        let closed_graphics_window = self.graphics_window_closed_by_current_run;
        self.run_depth -= 1;
        if !was_top_level && caller_generation == self.program_transfer_generation {
            self.active_line_plan = caller_plan;
        }
        if self.run_depth == 0 {
            self.pending_sounds.clear();
            let resumable_interrupt = result.as_ref().err().is_some_and(|error| {
                error.code == ErrorCode::KeyboardInterrupt
                    && self.stopped_cursor.is_some()
                    && error.detail.as_deref() != Some(DEBUG_RESTART_DETAIL)
            });
            if matches!(result, Ok(RunOutcome::End)) || (result.is_err() && !resumable_interrupt) {
                let closed = self.data_files.close_all();
                if result.is_ok() {
                    if let Err(error) = closed {
                        result = Err(error);
                    }
                }
            }
            if matches!(result, Ok(RunOutcome::End)) {
                self.sound_handlers = [None; 3];
                self.symbolic_callbacks
                    .retain(|key, _| !matches!(key, CallbackId::Sound(_)));
                self.has_sound_handlers = false;
                self.sound_poll_forced = false;
                self.sound_isr_markers.clear();
                self.audio.poll_after_program();
            } else {
                self.audio.stop_all();
                self.sound_poll_forced = self.has_sound_handlers;
            }
            if self.should_refocus_console_after_run(closed_graphics_window) {
                focus_console_window(self.graphics_window.as_mut());
            }
            if matches!(result, Ok(RunOutcome::End)) {
                self.last_error = None;
                self.handling_error = false;
            }
            self.graphics_window_closed_by_current_run = false;
        }
        result
    }

    fn should_present_at_run_boundary(&self) -> bool {
        self.run_depth <= 1
    }

    #[inline(never)]
    // Give the hot loop its own page-aligned entry, independently of cold code.
    // SAFETY: this function-only PE section is read/execute, never writable.
    #[cfg_attr(
        all(windows, target_arch = "x86_64", target_env = "msvc"),
        unsafe(link_section = ".avlrun")
    )]
    fn run_from_inner(&mut self, cursor: Cursor) -> BasicResult<RunOutcome> {
        self.run_loop(cursor, ())
    }

    // The unit observer specializes to the original fast path at compile time.
    #[inline(always)]
    fn run_loop(
        &mut self,
        mut cursor: Cursor,
        mut observer: impl profile::Observer,
    ) -> BasicResult<RunOutcome> {
        let mut lines = self.line_numbers_cache.clone();
        let mut compiled_lines = self.compiled_line_cache.clone();
        let mut refresh_compiled_lines = false;
        let mut runtime_poll_skip = 0u8;
        'run_loop: loop {
            // A MERGE can replace the catalog while the current line still
            // borrows its original commands. Refresh after that borrow ends.
            if refresh_compiled_lines {
                compiled_lines = self.compiled_line_cache.clone();
                refresh_compiled_lines = false;
            }
            let returning = self.return_line_plan.take();
            if cursor.line_idx >= lines.len() && returning.is_none() {
                break;
            }
            let line_no = returning
                .as_ref()
                .map_or_else(|| lines[cursor.line_idx], |plan| plan.line);
            let line_commands = returning.as_ref().map_or_else(
                || compiled_lines[cursor.line_idx].as_ref(),
                |plan| plan.commands.as_ref(),
            );
            let commands_len = line_commands.len();
            let mut merged_line = returning.is_some();
            self.active_line_plan = returning.clone();
            if cursor.cmd_idx >= commands_len {
                cursor.line_idx = if merged_line {
                    lines.partition_point(|number| *number <= line_no)
                } else {
                    cursor.line_idx + 1
                };
                cursor.cmd_idx = 0;
                continue;
            }
            self.current_line = Some(line_no);
            if self.trace {
                self.write_trace_line(line_no);
            }
            let mut entering_line = true;
            while cursor.cmd_idx < commands_len {
                let poll_now = runtime_poll_skip == 0
                    || self.test_interrupt_requested
                    || !self.timers.is_empty()
                    || self.should_poll_sound_events()
                    || console::interrupt_requested();
                if poll_now {
                    if self.poll_interrupts_and_timers(&mut cursor)? {
                        // Polling may run a mouse handler before dispatching
                        // a timer, so its MERGE must reach the next line too.
                        refresh_compiled_lines = true;
                        continue 'run_loop;
                    }
                    runtime_poll_skip = RUNTIME_POLL_COMMAND_SKIP;
                } else {
                    runtime_poll_skip -= 1;
                }
                if self.end_requested {
                    self.present_dirty_graphics_at_run_boundary()?;
                    return Ok(RunOutcome::End);
                }
                if self.stopped_cursor.is_some() {
                    self.present_dirty_graphics_at_run_boundary()?;
                    return Ok(RunOutcome::Stop);
                }
                if entering_line {
                    observer.visit(cursor.line_idx, self.active_line_plan.as_deref());
                    entering_line = false;
                }
                let command = line_commands[cursor.cmd_idx].as_ref();
                let inline_if = matches!(command, CachedCommand::InlineIfGuard { .. });
                let mut before = cursor;
                let mut next = Cursor {
                    line_idx: cursor.line_idx,
                    cmd_idx: cursor.cmd_idx + 1,
                };
                let mut failure = if inline_if {
                    self.execute_cached_inline_if_fast(line_commands, &mut cursor, &observer)?
                } else {
                    observer
                        .execute(self, command, &mut cursor)
                        .err()
                        .map(|error| CachedExecutionFailure {
                            error,
                            retry: before,
                            next,
                        })
                };
                if !Rc::ptr_eq(&lines, &self.line_numbers_cache) && !self.restart_run_loop {
                    merged_line = true;
                    before.line_idx = self.merge_line_index(line_no);
                    next.line_idx = before.line_idx;
                    if let Some(failure) = failure.as_mut() {
                        failure.retry.line_idx = before.line_idx;
                        failure.next.line_idx = before.line_idx;
                    }
                    lines = self.line_numbers_cache.clone();
                    observer.set_catalog(self);
                    refresh_compiled_lines = true;
                }
                if let Some(failure) = failure {
                    let CachedExecutionFailure {
                        error: err,
                        retry,
                        next: error_next,
                    } = failure;
                    let err = self.with_numbered_statement(err, line_no, retry.cmd_idx);
                    if err.code == ErrorCode::KeyboardInterrupt {
                        return Err(err);
                    }
                    self.handle_runtime_error(err, &mut cursor, retry, error_next)?;
                    if cursor.line_idx != before.line_idx || self.return_line_plan.is_some() {
                        continue 'run_loop;
                    }
                    continue;
                }
                if self.end_requested {
                    self.present_dirty_graphics_at_run_boundary()?;
                    return Ok(RunOutcome::End);
                }
                if self.stopped_cursor.is_some() {
                    self.present_dirty_graphics_at_run_boundary()?;
                    return Ok(RunOutcome::Stop);
                }
                if self.function_return_requested {
                    return Ok(RunOutcome::End);
                }
                if self.sub_return_requested {
                    return Ok(RunOutcome::End);
                }
                if self.restart_run_loop {
                    self.restart_run_loop = false;
                    lines = self.line_numbers_cache.clone();
                    observer.set_catalog(self);
                    refresh_compiled_lines = true;
                    continue 'run_loop;
                }
                if self.return_line_plan.is_some() {
                    continue 'run_loop;
                }
                if self.repeat_current_command {
                    self.repeat_current_command = false;
                    self.idle_wait_for_graphics_event_loop(&cursor)?;
                    continue;
                }
                if inline_if {
                    if cursor.line_idx != before.line_idx
                        || (merged_line && cursor.cmd_idx <= before.cmd_idx)
                    {
                        continue 'run_loop;
                    }
                    entering_line = cursor.cmd_idx <= before.cmd_idx;
                    continue;
                }
                if cursor != before {
                    if cursor.line_idx != before.line_idx || merged_line {
                        continue 'run_loop;
                    }
                    entering_line = cursor.cmd_idx <= before.cmd_idx;
                    continue;
                }
                cursor = next;
            }
            cursor.line_idx = if merged_line {
                lines.partition_point(|number| *number <= line_no)
            } else {
                cursor.line_idx + 1
            };
            cursor.cmd_idx = 0;
        }
        if let Some(frame) = self
            .if_stack
            .last()
            .filter(|_| cursor.line_idx != usize::MAX)
        {
            let line = lines
                .get(frame.line_idx)
                .copied()
                .or_else(|| self.line_numbers_cache.get(frame.line_idx).copied())
                .unwrap_or_default();
            return Err(BasicError::new(ErrorCode::IfWithoutEndIf).at_line(line));
        }
        self.present_dirty_graphics_at_run_boundary()?;
        if cursor.line_idx != usize::MAX {
            self.finish_output_line();
        }
        Ok(RunOutcome::End)
    }

    #[cold]
    #[inline(never)]
    fn run_from_inner_debug(&mut self, mut cursor: Cursor) -> BasicResult<RunOutcome> {
        let mut lines = self.line_numbers_cache.clone();
        let mut compiled_lines = self.compiled_line_cache.clone();
        let mut runtime_poll_skip = 0u8;
        'run_loop: loop {
            let returning = self.return_line_plan.take();
            if cursor.line_idx >= lines.len() && returning.is_none() {
                break;
            }
            let line_no = returning
                .as_ref()
                .map_or_else(|| lines[cursor.line_idx], |plan| plan.line);
            let line_commands = returning.as_ref().map_or_else(
                || compiled_lines[cursor.line_idx].clone(),
                |plan| plan.commands.clone(),
            );
            let line_metadata = returning.as_ref().map_or_else(
                || {
                    self.execution_source_cache
                        .get(&line_no)
                        .cloned()
                        .unwrap_or_default()
                },
                |plan| plan.metadata.clone(),
            );
            let line_source = returning.as_ref().map_or_else(
                || Rc::<str>::from(self.program.get(line_no).unwrap_or("")),
                |plan| plan.source.clone(),
            );
            let commands_len = line_commands.len();
            let mut merged_line = returning.is_some();
            self.active_line_plan = returning;
            if cursor.cmd_idx >= commands_len {
                cursor.line_idx = lines.partition_point(|number| *number <= line_no);
                cursor.cmd_idx = 0;
                continue;
            }
            self.current_line = Some(line_no);
            if self.trace {
                self.write_trace_line(line_no);
            }
            while cursor.cmd_idx < commands_len {
                let relocating = self.debugger_state.as_ref().is_some_and(|state| {
                    state.resume_relocated == Some((cursor, self.debug_depth()))
                });
                let poll_now = runtime_poll_skip == 0
                    || self.test_interrupt_requested
                    || !self.timers.is_empty()
                    || self.should_poll_sound_events()
                    || console::interrupt_requested();
                if poll_now && !relocating {
                    if self.poll_interrupts_and_timers(&mut cursor)? {
                        continue 'run_loop;
                    }
                    runtime_poll_skip = RUNTIME_POLL_COMMAND_SKIP;
                } else if runtime_poll_skip != 0 {
                    runtime_poll_skip -= 1;
                }
                if self.end_requested {
                    self.present_dirty_graphics_at_run_boundary()?;
                    return Ok(RunOutcome::End);
                }
                if self.stopped_cursor.is_some() {
                    self.present_dirty_graphics_at_run_boundary()?;
                    return Ok(RunOutcome::Stop);
                }
                let command = line_commands[cursor.cmd_idx].as_ref();
                let inline_if = matches!(command, CachedCommand::InlineIfGuard { .. });
                let command_metadata = line_metadata.get(cursor.cmd_idx).cloned();
                let debugger_boundary = command_metadata.as_ref().map_or_else(
                    || !command.is_hidden_execution_command(),
                    |metadata| metadata.debugger_boundary,
                );
                if debugger_boundary {
                    match self.debug_before_cached_command(
                        &cursor,
                        line_no,
                        command_metadata.as_ref(),
                        Some(line_source.as_ref()),
                    )? {
                        DebugHookControl::Run => {}
                        DebugHookControl::Relocate(target) => {
                            cursor = target;
                            continue 'run_loop;
                        }
                        DebugHookControl::Abort => {
                            self.present_dirty_graphics_at_run_boundary()?;
                            return Err(debug_abort_error());
                        }
                    }
                }
                let debug_depth = self.debug_depth();
                let mut before = cursor;
                let mut next = Cursor {
                    line_idx: cursor.line_idx,
                    cmd_idx: cursor.cmd_idx + 1,
                };
                let mut failure = if inline_if {
                    let result = self.execute_cached_inline_if_debug(
                        &line_commands,
                        &line_metadata,
                        line_no,
                        line_source.as_ref(),
                        &mut cursor,
                    );
                    match result {
                        Err(error) if is_debug_abort_error(&error) => {
                            self.present_dirty_graphics_at_run_boundary()?;
                            return Err(error);
                        }
                        result => result?,
                    }
                } else {
                    self.execute_cached_command_debug(command, &mut cursor, &[])
                        .err()
                        .map(|error| CachedExecutionFailure {
                            error,
                            retry: before,
                            next,
                        })
                };
                if !Rc::ptr_eq(&lines, &self.line_numbers_cache) && !self.restart_run_loop {
                    merged_line = true;
                    before.line_idx = self.merge_line_index(line_no);
                    next.line_idx = before.line_idx;
                    if let Some(failure) = failure.as_mut() {
                        failure.retry.line_idx = before.line_idx;
                        failure.next.line_idx = before.line_idx;
                    }
                    lines = self.line_numbers_cache.clone();
                    compiled_lines = self.compiled_line_cache.clone();
                }
                // An inline helper must be abandoned even when navigation
                // selected the guard of that very same source line.
                if self
                    .debugger_state
                    .as_ref()
                    .is_some_and(|state| state.resume_relocated.is_some())
                {
                    continue 'run_loop;
                }
                if let Some(failure) = failure {
                    if debugger_boundary {
                        self.debug_finished_cached_command(
                            &before,
                            debug_depth,
                            false,
                            false,
                            command_metadata.as_ref(),
                            Some(line_source.as_ref()),
                        );
                    }
                    let CachedExecutionFailure {
                        error: err,
                        retry,
                        next: error_next,
                    } = failure;
                    let err = with_statement_context(
                        err,
                        Some(line_no),
                        &line_source,
                        &line_metadata,
                        retry.cmd_idx,
                        self.active_module.is_some(),
                    );
                    if err.code == ErrorCode::KeyboardInterrupt {
                        return Err(err);
                    }
                    self.handle_runtime_error(err, &mut cursor, retry, error_next)?;
                    if cursor.line_idx != before.line_idx || self.return_line_plan.is_some() {
                        continue 'run_loop;
                    }
                    continue;
                }
                if debugger_boundary {
                    self.debug_finished_cached_command(
                        &before,
                        debug_depth,
                        self.repeat_current_command,
                        cursor != before,
                        command_metadata.as_ref(),
                        Some(line_source.as_ref()),
                    );
                }
                if self.end_requested {
                    self.present_dirty_graphics_at_run_boundary()?;
                    return Ok(RunOutcome::End);
                }
                if self.stopped_cursor.is_some() {
                    self.present_dirty_graphics_at_run_boundary()?;
                    return Ok(RunOutcome::Stop);
                }
                if self.function_return_requested {
                    return Ok(RunOutcome::End);
                }
                if self.sub_return_requested {
                    return Ok(RunOutcome::End);
                }
                if self.restart_run_loop {
                    self.restart_run_loop = false;
                    lines = self.line_numbers_cache.clone();
                    compiled_lines = self.compiled_line_cache.clone();
                    continue 'run_loop;
                }
                if self.return_line_plan.is_some() {
                    continue 'run_loop;
                }
                if self.repeat_current_command {
                    self.repeat_current_command = false;
                    self.idle_wait_for_graphics_event_loop(&cursor)?;
                    continue;
                }
                if inline_if {
                    if cursor.line_idx != before.line_idx
                        || (merged_line && cursor.cmd_idx <= before.cmd_idx)
                    {
                        continue 'run_loop;
                    }
                    continue;
                }
                if cursor != before {
                    if cursor.line_idx != before.line_idx || merged_line {
                        continue 'run_loop;
                    }
                    continue;
                }
                cursor = next;
            }
            cursor.line_idx = if merged_line {
                lines.partition_point(|number| *number <= line_no)
            } else {
                cursor.line_idx + 1
            };
            cursor.cmd_idx = 0;
        }
        if let Some(frame) = self
            .if_stack
            .last()
            .filter(|_| cursor.line_idx != usize::MAX)
        {
            let line = lines
                .get(frame.line_idx)
                .copied()
                .or_else(|| self.line_numbers_cache.get(frame.line_idx).copied())
                .unwrap_or_default();
            return Err(BasicError::new(ErrorCode::IfWithoutEndIf).at_line(line));
        }
        self.present_dirty_graphics_at_run_boundary()?;
        if cursor.line_idx != usize::MAX {
            self.finish_output_line();
        }
        Ok(RunOutcome::End)
    }

    #[cold]
    fn debug_depth(&self) -> usize {
        let suspended = self
            .active_module
            .as_ref()
            .map_or(0, |module| module.gosub_depth);
        self.run_depth + self.gosub_stack.len() + suspended
    }

    #[cold]
    fn debug_before_cached_command(
        &mut self,
        cursor: &Cursor,
        line: i32,
        metadata: Option<&ExecutionMetadata>,
        source_code: Option<&str>,
    ) -> BasicResult<DebugHookControl> {
        self.sync_debug_routine_stack();
        self.sync_debug_control_scope();
        let depth = self.debug_depth();
        if self.debugger_state.as_mut().is_some_and(|state| {
            if state.resume_relocated == Some((*cursor, depth)) {
                state.resume_relocated = None;
                true
            } else {
                false
            }
        }) {
            // The selected action is already armed. Execute the relocated
            // command once before testing StepInto/Over again.
            return Ok(DebugHookControl::Run);
        }
        let resume_guarded = self
            .debugger_state
            .as_ref()
            .is_some_and(|state| state.resume_guards.contains(&(*cursor, depth)));
        let reason = {
            let Some(debugger) = self
                .debugger_state
                .as_mut()
                .and_then(|state| state.debugger_mut())
            else {
                return Ok(DebugHookControl::Run);
            };
            let pause_requested = debugger.take_pause_request();
            // PAUSE and FRAME keep their resume guard while a timer handler
            // temporarily changes the cursor. On return, suppress only the
            // breakpoint that originally stopped this wait command: a pending
            // step or explicit pause request must still be allowed to stop at
            // the suspended instruction.
            let breakpoint = !resume_guarded
                && cursor.cmd_idx == 0
                && match &self.active_module {
                    Some(module) => debugger.is_module_breakpoint(&module.path, line),
                    None => debugger.is_breakpoint(line),
                };
            let step = debugger.step_is_due(depth);
            let reason = if breakpoint {
                Some(DebugPauseReason::Breakpoint)
            } else if pause_requested {
                Some(DebugPauseReason::PauseRequested)
            } else if step {
                Some(DebugPauseReason::Step)
            } else {
                None
            };
            if reason.is_some() {
                debugger.consume_step();
            }
            reason
        };
        let Some(reason) = reason else {
            return Ok(DebugHookControl::Run);
        };

        // Inspection presents pending drawing but must not activate its window,
        // including when a breakpoint interrupts an F5/Continue run.
        if let Some(state) = self.debugger_state.as_mut() {
            state.graphics_focus_on_input_only = true;
        }
        let snapshot = self.build_debug_snapshot_at(cursor, line, metadata, source_code, reason);
        if self.current_run_uses_graphics_window() {
            let _ = self.present_graphics_window_for_debugger();
        }
        if self.graphics_window.is_some() {
            focus_console_window_for_debugger(self.graphics_window.as_mut());
        }

        let Some(mut debugger) = self
            .debugger_state
            .as_mut()
            .and_then(|state| state.take_debugger())
        else {
            return Ok(DebugHookControl::Run);
        };
        let paused_at = Instant::now();
        let _runtime_raw_suspend = console::suspend_runtime_raw_mode().ok();
        let (pause_result, resume_cursor) = {
            let mut access = InterpreterDebugPause {
                interpreter: self,
                cursor: *cursor,
                line,
                metadata: metadata.copied(),
                source_code,
                initial_snapshot: &snapshot,
            };
            let result = debugger.pause(&snapshot, &mut access);
            (result, access.cursor)
        };
        let paused_for = paused_at.elapsed();
        self.shift_debugger_deadlines(paused_for);
        self.debugger_state
            .as_mut()
            .expect("active debugger state must survive a synchronous pause")
            .observer = Some(ExecutionObserver::Debug(debugger));

        let action = pause_result.map_err(|err| {
            if err.kind() == io::ErrorKind::Interrupted {
                BasicError::new(ErrorCode::KeyboardInterrupt)
            } else {
                BasicError::new(ErrorCode::InvalidValue).with_detail(format!("Debugger: {err}"))
            }
        })?;
        if action == DebugAction::Restart {
            self.debugger_state.as_mut().unwrap().array_baselines = None;
            return Err(
                BasicError::new(ErrorCode::KeyboardInterrupt).with_detail(DEBUG_RESTART_DETAIL)
            );
        }
        if action == DebugAction::Abort {
            if let Some(state) = self.debugger_state.as_mut() {
                state.resume_guards.clear();
                state.resume_relocated = None;
                state.refocus_graphics_on_use = false;
                state.graphics_focus_on_input_only = false;
            }
            return Ok(DebugHookControl::Abort);
        }
        self.begin_debug_array_interval();
        let state = self
            .debugger_state
            .as_mut()
            .expect("debugger state must exist while execution is paused");
        if !state.resume_guards.contains(&(resume_cursor, depth)) {
            state.resume_guards.push((resume_cursor, depth));
        }
        if let Some(debugger) = state.debugger_mut() {
            debugger.arm_step(action, depth);
        }
        // A stepped routine may create its graphics window later. Keep the
        // input focus request pending even when no window exists at this pause.
        state.refocus_graphics_on_use = true;
        state.graphics_focus_on_input_only = matches!(
            action,
            DebugAction::StepInto | DebugAction::StepOver | DebugAction::StepOut
        );
        if resume_cursor != *cursor {
            state.resume_relocated = Some((resume_cursor, depth));
            Ok(DebugHookControl::Relocate(resume_cursor))
        } else {
            Ok(DebugHookControl::Run)
        }
    }

    #[cold]
    fn debug_set_existing_scalar(&mut self, name: &str, value: DebugValue) -> Result<(), String> {
        let name = name.to_ascii_uppercase();
        if name.ends_with('$') {
            if !self.string_variables.contains_key(&name) {
                return Err("This scalar variable is no longer available.".into());
            }
            let DebugValue::String(value) = value else {
                return Err("A string variable requires text.".into());
            };
            *self.string_variables.get_mut(&name).unwrap() = value;
        } else {
            let Some(slot) = self.numeric_variables.get_mut(&name) else {
                return Err("This scalar variable is no longer available.".into());
            };
            let DebugValue::Number(value) = value else {
                return Err("A numeric variable requires a number.".into());
            };
            if !value.is_finite() {
                return Err("The number must be finite.".into());
            }
            // Update the existing slot so cached expressions and FOR/NEXT
            // continue to refer to exactly the same visible binding.
            *slot = value;
        }
        Ok(())
    }

    #[cold]
    fn debug_set_displayed_array_element(
        &mut self,
        name: &str,
        indexes: &[i32],
        value: DebugValue,
    ) -> Result<(), String> {
        let name = name.to_ascii_uppercase();
        let key = self.array_lookup_key(&name);
        let Some(array) = self.arrays.get_cell_mut(key.as_ref()) else {
            return Err("This array element is no longer available.".into());
        };
        if !array
            .last_debug_write
            .as_ref()
            .is_some_and(|write| write.indexes == indexes)
        {
            return Err("Only the displayed array element can be edited.".into());
        }
        let value = match value {
            DebugValue::Number(value) => {
                if !value.is_finite() {
                    return Err("The number must be finite.".into());
                }
                Value::Number(value)
            }
            DebugValue::String(value) => Value::Str(value),
        };
        // This does not create or resize arrays. The ordinary setter validates
        // type and bounds before changing the existing physical array cell.
        array
            .set(indexes, value)
            .map_err(|err| err.display_for_basic())?;
        // Keep the instruction's original writer name: editing a pinned A(7)
        // must not rename the currently displayed alias P(7) in VARIABLES.
        Ok(())
    }

    #[cold]
    fn sync_debug_routine_stack(&mut self) {
        let Some(state) = self.debugger_state.as_mut() else {
            return;
        };
        if state.debugger().is_none() {
            return;
        }

        let target_subs = self.active_subs.len();
        let target_functions = self.active_functions.len();
        // Consecutive sibling FN calls in one expression have no intervening
        // caller command hook. Equal depths do not imply equal routine names.
        let mut seen_subs = 0;
        let mut seen_functions = 0;
        let matching_prefix = state
            .active_routines
            .iter()
            .take_while(|frame| {
                let active = if frame.kind == DebugFrameKind::Sub {
                    let active = self.active_subs.get(seen_subs).map(|active| &active.name);
                    seen_subs += 1;
                    active
                } else {
                    let active = self
                        .active_functions
                        .get(seen_functions)
                        .map(|active| &active.name);
                    seen_functions += 1;
                    active
                };
                active == Some(&frame.name)
            })
            .count();
        state.active_routines.truncate(matching_prefix);
        let mut tracked_subs = state
            .active_routines
            .iter()
            .filter(|frame| frame.kind == DebugFrameKind::Sub)
            .count();
        let mut tracked_functions = state.active_routines.len() - tracked_subs;

        while tracked_subs > target_subs || tracked_functions > target_functions {
            let Some(frame) = state.active_routines.pop() else {
                break;
            };
            if frame.kind == DebugFrameKind::Sub {
                tracked_subs -= 1;
            } else {
                tracked_functions -= 1;
            }
        }

        while tracked_subs < target_subs || tracked_functions < target_functions {
            let (kind, name) = if tracked_subs < target_subs {
                let name = self.active_subs[tracked_subs].name.clone();
                tracked_subs += 1;
                (DebugFrameKind::Sub, name)
            } else {
                let name = self.active_functions[tracked_functions].name.clone();
                tracked_functions += 1;
                (DebugFrameKind::Function, name)
            };
            state.active_routines.push(ActiveDebugRoutineFrame {
                kind,
                name,
                gosub_base: self.gosub_stack.len(),
                for_base: self.for_stack.len(),
                while_base: self.while_stack.len(),
            });
        }
    }

    #[cfg(test)]
    #[cold]
    fn build_debug_snapshot(&self, cursor: &Cursor, reason: DebugPauseReason) -> DebugSnapshot {
        let line = self
            .line_numbers_cache
            .get(cursor.line_idx)
            .copied()
            .unwrap_or_default();
        let metadata = self
            .execution_source_cache
            .get(&line)
            .and_then(|commands| commands.get(cursor.cmd_idx));
        self.build_debug_snapshot_at(cursor, line, metadata, None, reason)
    }

    #[cold]
    fn build_debug_snapshot_at(
        &self,
        cursor: &Cursor,
        line: i32,
        metadata: Option<&ExecutionMetadata>,
        source_code: Option<&str>,
        reason: DebugPauseReason,
    ) -> DebugSnapshot {
        let code = source_code.unwrap_or_else(|| self.program.get(line).unwrap_or(""));
        let source = format!("{line}{code}");
        let source_cases = self.program_identifier_case();
        let mut source_lines = self.program_listing_lines(&source_cases);
        if source_code.is_some() {
            let position = source_lines
                .iter()
                .position(|listed| {
                    numbered_line_number(listed).is_some_and(|listed_line| listed_line >= line)
                })
                .unwrap_or(source_lines.len());
            if source_lines
                .get(position)
                .is_some_and(|listed| numbered_line_number(listed) == Some(line))
            {
                source_lines[position] = source.clone();
            } else {
                source_lines.insert(position, source.clone());
            }
        }
        let fallback_span = split_command_ranges(code).get(cursor.cmd_idx).cloned();
        let relative_source_span = metadata
            .and_then(ExecutionMetadata::source_span)
            .or(fallback_span)
            .filter(|span| span.start <= span.end && span.end <= code.len());
        let command = relative_source_span
            .as_ref()
            .map_or_else(String::new, |span| code[span.clone()].trim().to_string());
        let line_number_bytes = line.to_string().len();
        let source_span = relative_source_span
            .map(|span| line_number_bytes + span.start..line_number_bytes + span.end);
        let statement = metadata
            .and_then(ExecutionMetadata::visible_statement)
            .unwrap_or(cursor.cmd_idx);

        let mut variables = self
            .numeric_variables
            .iter()
            .map(|(name, value)| DebugVariable {
                name: self.debug_identifier_name(name),
                value: DebugValue::Number(value),
            })
            .chain(
                self.string_variables
                    .iter()
                    .map(|(name, value)| DebugVariable {
                        name: self.debug_identifier_name(name),
                        value: DebugValue::String(value.clone()),
                    }),
            )
            .collect::<Vec<_>>();
        variables.sort_by(|left, right| {
            left.name
                .to_ascii_uppercase()
                .cmp(&right.name.to_ascii_uppercase())
        });

        let mut array_elements = self
            .arrays
            .iter()
            .filter(|(name, _)| !name.contains('\0') && !self.array_aliases.contains_key(*name))
            .filter_map(|(name, array)| self.debug_array_element(name, array))
            .collect::<Vec<_>>();
        let mut hidden_sources = Vec::new();
        for source in self
            .array_aliases
            .values()
            .filter(|name| name.contains('\0'))
        {
            if hidden_sources.contains(&source.as_str()) {
                continue;
            }
            hidden_sources.push(source.as_str());
            if let Some(array) = self.arrays.get(source) {
                let written_as = array.last_debug_write.as_ref().and_then(|write| {
                    (self.array_aliases.get(&write.written_as) == Some(source))
                        .then_some(write.written_as.as_str())
                });
                let visible_name = written_as.or_else(|| {
                    self.array_aliases
                        .iter()
                        .filter(|(_, target)| *target == source)
                        .map(|(alias, _)| alias.as_str())
                        .min()
                });
                if let Some(element) =
                    visible_name.and_then(|name| self.debug_array_element(name, array))
                {
                    array_elements.push(element);
                }
            }
        }
        array_elements.sort_by(|left, right| {
            left.name
                .to_ascii_uppercase()
                .cmp(&right.name.to_ascii_uppercase())
        });

        let mut arrays = self
            .arrays
            .iter()
            .filter(|(name, _)| !name.contains('\0') && !self.array_aliases.contains_key(*name))
            .map(|(name, array)| self.debug_array_summary(name, None, array))
            .collect::<Vec<_>>();
        for (alias, source_name) in &self.array_aliases {
            if let Some(array) = self.arrays.get(source_name) {
                let visible_source = (!source_name.contains('\0')).then_some(source_name.as_str());
                arrays.push(self.debug_array_summary(alias, visible_source, array));
            }
        }
        arrays.sort_by(|left, right| {
            left.name
                .to_ascii_uppercase()
                .cmp(&right.name.to_ascii_uppercase())
        });

        let mut stack = vec![DebugStackFrame {
            kind: DebugFrameKind::Program,
            name: None,
            line: None,
        }];
        let timer_priorities = (0..self.timer_isr_markers.len())
            .map(|index| {
                self.timer_isr_stack
                    .get(index + 1)
                    .map_or(self.current_interrupt_priority, |state| state.priority)
            })
            .collect::<Vec<_>>();
        let debugger_state = self.debugger_state.as_deref();
        let mut saw_mouse = false;
        let gosub_frames = self
            .gosub_stack
            .iter()
            .enumerate()
            .map(|(index, frame)| {
                let (kind, name) = if debugger_state
                    .is_some_and(|state| state.mouse_isr_markers.contains(&index))
                {
                    saw_mouse = true;
                    (DebugFrameKind::Mouse, Some("ON MOUSE".to_string()))
                } else if let Some(timer_depth) = self
                    .timer_isr_markers
                    .iter()
                    .position(|marker| *marker == index)
                {
                    (
                        DebugFrameKind::Timer,
                        Some(format!("Timer {}", timer_priorities[timer_depth])),
                    )
                } else {
                    (DebugFrameKind::Gosub, None)
                };
                DebugStackFrame {
                    kind,
                    name,
                    line: self
                        .line_numbers_cache
                        .get(frame.return_cursor.line_idx)
                        .copied(),
                }
            })
            .collect::<Vec<_>>();

        let routine_frames = debugger_state
            .into_iter()
            .flat_map(|state| state.active_routines.iter())
            .map(|frame| {
                (
                    frame.gosub_base,
                    DebugStackFrame {
                        kind: frame.kind,
                        name: Some(frame.name.to_string()),
                        line: None,
                    },
                )
            })
            .collect::<Vec<_>>();

        let mut emitted_gosubs = 0usize;
        for (gosub_base, routine) in routine_frames {
            let gosub_base = gosub_base.min(gosub_frames.len());
            if emitted_gosubs < gosub_base {
                stack.extend(gosub_frames[emitted_gosubs..gosub_base].iter().cloned());
            }
            emitted_gosubs = emitted_gosubs.max(gosub_base);
            stack.push(routine);
        }
        stack.extend(gosub_frames[emitted_gosubs..].iter().cloned());
        if self.handling_mouse_event && !saw_mouse {
            stack.push(DebugStackFrame {
                kind: DebugFrameKind::Mouse,
                name: Some("ON MOUSE".to_string()),
                line: Some(line),
            });
        }
        if let Some(frame) = stack.last_mut() {
            frame.line = Some(line);
        }

        let now = Instant::now();
        let mut timers = self
            .timers
            .iter()
            .map(|timer| DebugTimerSnapshot {
                number: timer.number,
                target: timer.target,
                repeat: timer.repeat,
                active: timer.active,
                interval: timer.interval,
                remaining: timer.next_fire.saturating_duration_since(now),
            })
            .collect::<Vec<_>>();
        timers.sort_by_key(|timer| timer.number);

        DebugSnapshot {
            reason,
            location: DebugLocation {
                line,
                source_path: self
                    .active_module
                    .as_ref()
                    .map(|module| module.path.clone()),
                statement,
                source_span,
                source,
                command,
            },
            source_lines,
            variables,
            array_elements,
            arrays,
            stack,
            err: self.last_error.as_ref().map_or(0, |state| state.number),
            erl: self.last_error.as_ref().map_or(0, |state| state.line),
            timers,
            data: self.debug_data_snapshot(),
        }
    }

    #[cold]
    fn debug_array_element(&self, name: &str, array: &ArrayValue) -> Option<DebugVariable> {
        let write = array.last_debug_write.as_ref()?;
        let written_key = self
            .array_aliases
            .get(&write.written_as)
            .map(String::as_str)
            .unwrap_or(write.written_as.as_str());
        let visible_name = if written_key == name {
            write.written_as.as_str()
        } else {
            name
        };
        let indexes = write
            .indexes
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let value = match array.get(&write.indexes).ok()? {
            Value::Number(value) => DebugValue::Number(value),
            Value::Str(value) => DebugValue::String(value),
            Value::ArrayRef(_) => return None,
        };
        Some(DebugVariable {
            name: format!("{}({indexes})", self.debug_identifier_name(visible_name)),
            value,
        })
    }

    #[cold]
    fn debug_data_snapshot(&self) -> DebugDataSnapshot {
        if self.data.is_empty() {
            return DebugDataSnapshot::Empty;
        }
        if self.data_pointer >= self.data.len() {
            return DebugDataSnapshot::Exhausted {
                position: self.data_pointer,
                total: self.data.len(),
            };
        }
        let Some((&line, &line_start)) = self
            .data_line_starts
            .iter()
            .filter(|(_, start)| **start <= self.data_pointer)
            .max_by_key(|(_, start)| **start)
        else {
            return DebugDataSnapshot::Exhausted {
                position: self.data_pointer,
                total: self.data.len(),
            };
        };
        let value = match &self.data[self.data_pointer] {
            Value::Number(value) => DebugValue::Number(*value),
            Value::Str(value) => DebugValue::String(value.clone()),
            Value::ArrayRef(_) => unreachable!("DATA cannot contain array references"),
        };
        DebugDataSnapshot::Next {
            position: self.data_pointer,
            line,
            line_item: self.data_pointer - line_start + 1,
            value,
        }
    }

    #[cold]
    fn debug_identifier_name(&self, name: &str) -> String {
        self.identifier_case
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }

    #[cold]
    fn debug_array_summary(
        &self,
        name: &str,
        alias_of: Option<&str>,
        array: &ArrayValue,
    ) -> DebugArraySummary {
        DebugArraySummary {
            name: self.debug_identifier_name(name),
            alias_of: alias_of.map(|target| self.debug_identifier_name(target)),
            kind: if array.is_string() {
                DebugArrayKind::String
            } else {
                DebugArrayKind::Number
            },
            dimensions: array.dims.clone(),
            elements: array.data_len(),
        }
    }

    #[cold]
    fn debug_finished_cached_command(
        &mut self,
        cursor: &Cursor,
        depth: usize,
        repeated: bool,
        cursor_changed: bool,
        metadata: Option<&ExecutionMetadata>,
        source_code: Option<&str>,
    ) {
        // Observe returns as well as entries, including consecutive calls from
        // a single expression. This bookkeeping exists only in debugger loops.
        self.sync_debug_routine_stack();
        self.sync_debug_control_scope();
        let Some(guard_index) = self.debugger_state.as_ref().and_then(|state| {
            state
                .resume_guards
                .iter()
                .position(|guard| guard == &(*cursor, depth))
        }) else {
            return;
        };
        let pause_still_pending = self
            .pause_deadline
            .is_some_and(|(pause_cursor, _)| pause_cursor == *cursor);
        let still_waiting = self
            .debug_wait_command(cursor, metadata, source_code)
            .is_some()
            && (repeated || cursor_changed || pause_still_pending);
        if !still_waiting {
            if let Some(state) = self.debugger_state.as_mut() {
                state.resume_guards.remove(guard_index);
            }
        }
    }

    #[cold]
    fn debug_wait_command(
        &self,
        cursor: &Cursor,
        metadata: Option<&ExecutionMetadata>,
        source_code: Option<&str>,
    ) -> Option<DebugWaitCommand> {
        let code = source_code.or_else(|| {
            let line = self.line_numbers_cache.get(cursor.line_idx).copied()?;
            self.program.get(line)
        })?;
        let span = metadata
            .and_then(ExecutionMetadata::source_span)
            .or_else(|| split_command_ranges(code).get(cursor.cmd_idx).cloned())?;
        let command = code.get(span)?;
        match command.split_whitespace().next() {
            Some(word) if word.eq_ignore_ascii_case("PAUSE") => Some(DebugWaitCommand::Pause),
            Some(word) if word.eq_ignore_ascii_case("FRAME") => Some(DebugWaitCommand::Frame),
            _ => None,
        }
    }

    #[cold]
    fn shift_debugger_deadlines(&mut self, elapsed: Duration) {
        if elapsed.is_zero() {
            return;
        }
        for timer in &mut self.timers {
            if let Some(next_fire) = timer.next_fire.checked_add(elapsed) {
                timer.next_fire = next_fire;
            }
        }
        if let Some((_, deadline)) = self.pause_deadline.as_mut() {
            if let Some(shifted) = deadline.checked_add(elapsed) {
                *deadline = shifted;
            }
        }
        if let Some(last_frame) = self.last_frame_command_present.as_mut() {
            if let Some(shifted) = last_frame.checked_add(elapsed) {
                *last_frame = shifted;
            }
        }
    }

    fn present_dirty_graphics_at_run_boundary(&mut self) -> BasicResult<()> {
        if self.should_present_dirty_graphics_at_run_boundary() {
            self.present_graphics_window()?;
        }
        Ok(())
    }

    fn present_graphics_window_for_debugger(&mut self) -> BasicResult<()> {
        // Show pending drawing at a pause without executing FRAME or mouse handlers.
        let handling_mouse_event = self.handling_mouse_event;
        self.handling_mouse_event = true;
        let result = self.present_graphics_window();
        self.handling_mouse_event = handling_mouse_event;
        result
    }

    fn should_present_dirty_graphics_at_run_boundary(&self) -> bool {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        let deferred = self
            .graphics_window
            .as_ref()
            .is_some_and(GraphicsWindow::has_pending_frame);
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        let deferred = false;
        self.should_present_at_run_boundary()
            && (self.graphics_window_dirty || deferred)
            && !self.graphics_window_closed_by_current_run
    }

    fn should_refocus_console_after_run(&self, closed_graphics_window: bool) -> bool {
        self.graphics_window_used_this_run && !closed_graphics_window
    }

    #[inline(never)]
    fn poll_interrupts_and_timers(&mut self, cursor: &mut Cursor) -> BasicResult<bool> {
        self.check_user_interrupt(cursor)?;
        let dispatched = self.process_timers(cursor)?;
        if dispatched || !self.timers.is_empty() || self.has_sound_handlers {
            self.check_user_interrupt(cursor)?;
        }
        Ok(dispatched)
    }

    fn check_user_interrupt(&mut self, cursor: &Cursor) -> BasicResult<()> {
        self.pump_graphics_window_if_due()?;
        if !self.test_interrupt_requested && !console::take_interrupt_requested() {
            return Ok(());
        }
        self.test_interrupt_requested = false;
        if self.graphics_window_closed_by_current_run {
            self.graphics.reset_state();
            self.graphics_window_dirty = false;
        }
        console::flush_pending_input();
        self.key_queue.clear();
        self.mouse_event_queue.clear();
        if let Some(window) = self.graphics_window.as_mut() {
            window.clear_transient_input();
        }
        self.present_dirty_graphics_at_run_boundary()?;
        self.finish_output_line();
        let running_program = self.run_depth > 0;
        if running_program && self.active_module.is_none() {
            self.stopped_cursor = Some(cursor.clone());
            self.return_line_plan = self.retain_current_line();
        }
        self.end_requested = false;
        self.function_return_requested = false;
        self.sub_return_requested = false;
        let mut err = BasicError::new(ErrorCode::KeyboardInterrupt);
        if running_program {
            if let Some(line) = self
                .current_line
                .or_else(|| self.line_numbers_cache.get(cursor.line_idx).copied())
            {
                err = err.at_line(line);
            }
        }
        Err(err)
    }

    fn idle_wait_for_graphics_event_loop(&mut self, cursor: &Cursor) -> BasicResult<()> {
        if !self.current_run_uses_graphics_window()
            || self.graphics_window.is_none()
            || self.mouse_handlers.is_empty()
        {
            return Ok(());
        }
        let interval = self.graphics_window_pump_interval();
        let elapsed = self.last_graphics_window_pump.elapsed();
        if elapsed < interval {
            std::thread::sleep((interval - elapsed).min(Duration::from_millis(2)));
        }
        self.check_user_interrupt(cursor)
    }

    fn execute_command(
        &mut self,
        command: &str,
        cursor: &mut Cursor,
        line_commands: &[String],
    ) -> BasicResult<()> {
        let command = command.trim();
        if command.is_empty() {
            return Ok(());
        }
        if import_argument(command).is_some() {
            return if self.current_line.is_some() {
                Ok(()) // Already validated when the routine catalog was prepared.
            } else {
                Err(self.err(ErrorCode::NonImmediateCommand))
            };
        }
        let upper = command.to_ascii_uppercase();
        let first = upper.split_whitespace().next().unwrap_or("");
        if self.active_module.is_some()
            && (first == "STOP" || (first == "CLEAR" && upper != "CLEAR INPUT"))
        {
            return Err(self
                .err(ErrorCode::InvalidArgument)
                .with_detail(format!("{first} is not allowed in an imported routine.")));
        }
        if self.current_line.is_none() && is_non_immediate_command(first) {
            return Err(self.err(ErrorCode::NonImmediateCommand));
        }
        if self.current_line.is_some() && is_immediate_only_command(first, &upper) {
            return Err(self.err(ErrorCode::ImmediateCommand));
        }
        if self.current_line.is_none() && self.execute_immediate_special(command)? {
            return Ok(());
        }
        if starts_keyword(&upper, "PRINT") {
            return self.execute_print(command[5..].trim());
        }
        if let Some(rest) = command.strip_prefix('?') {
            return self.execute_print(rest.trim());
        }
        if starts_keyword(&upper, "LINE INPUT") {
            return self.execute_line_input(command[10..].trim(), cursor);
        }
        if starts_keyword(&upper, "ON SQ") {
            // A global sound handler may interrupt a named routine and rearm
            // itself. Only an ON SQ in the routine's own body is forbidden.
            if let Some(line) = self.current_line {
                if self.fn_line_owner.contains_key(&line) {
                    return Err(self.err(ErrorCode::FunctionForbidden));
                }
                if self.sub_line_owner.contains_key(&line) {
                    return Err(self.err(ErrorCode::SubroutineForbidden));
                }
            }
        }
        if self.inside_multiline_routine()
            && (starts_keyword(&upper, "CHAIN MERGE")
                || first == "DEF"
                || matches!(first, "AFTER" | "EVERY" | "DI" | "EI" | "CHAIN" | "MERGE"))
        {
            return Err(self.err(if self.inside_multiline_function() {
                ErrorCode::FunctionForbidden
            } else {
                ErrorCode::SubroutineForbidden
            }));
        }
        match first {
            "REM" | "DATA" => Ok(()),
            "OPEN" => self.execute_file_open(command[4..].trim()),
            "CLOSE" => self.execute_file_close(command[5..].trim()),
            "WRITE" => self.execute_file_write(command[5..].trim()),
            "RUN" => self.execute_immediate_run(command[3..].trim()),
            "PRINT" | "?" => self.execute_print(command[first.len()..].trim()),
            "ZONE" => self.execute_zone(command[4..].trim()),
            "INPUT" => {
                self.execute_input_to(command[5..].trim(), cursor, InputDestination::Console)
            }
            "GINPUT" => {
                self.execute_input_to(command[6..].trim(), cursor, InputDestination::Graphics)
            }
            "LINE" if starts_keyword(&upper, "LINE INPUT") => {
                self.execute_line_input(command[10..].trim(), cursor)
            }
            "LET" => self.execute_assignment(command[3..].trim()),
            "IF" => self.execute_if(command, cursor, line_commands),
            "ELSEIF" => self.execute_elseif(command, cursor, line_commands),
            "ELSE" => self.execute_else(cursor),
            "ON" if starts_keyword(&upper, "ON ERROR") => self.execute_on_error(command),
            "ON" if starts_keyword(&upper, "ON MOUSE") => self.execute_on_mouse(command),
            "ON" if starts_keyword(&upper, "ON SQ") => self.execute_on_sq(command),
            "ON" => self.execute_on(command, cursor),
            "ERROR" => self.execute_error(command[5..].trim()),
            "RESUME" => self.execute_resume(command[6..].trim(), cursor),
            "GOTO" => self.jump_to(command[4..].trim(), cursor),
            "GOSUB" => {
                self.push_gosub_return(Cursor {
                    line_idx: cursor.line_idx,
                    cmd_idx: cursor.cmd_idx + 1,
                });
                self.jump_to_gosub(command[5..].trim(), cursor)
            }
            "RETURN" => self.execute_return(cursor),
            "FOR" => self.execute_for(command[3..].trim(), cursor),
            "NEXT" => self.execute_next(command[4..].trim(), cursor),
            "WHILE" => self.execute_while(command[5..].trim(), cursor),
            "WEND" => self.execute_wend(cursor),
            "DIM" => self.execute_dim(command[3..].trim()),
            "REDIM" => self.execute_redim(command[5..].trim()),
            "MAT" => self.execute_mat(command[3..].trim(), cursor),
            "LOCAL" => self.execute_local(),
            "MERGE" => self.execute_merge(command[5..].trim(), cursor),
            "CHAIN" if starts_keyword(&upper, "CHAIN MERGE") => {
                self.execute_chain_merge(command[11..].trim(), cursor)
            }
            "CHAIN" => self.execute_chain(command[5..].trim(), cursor),
            "READ" => self.execute_read(command[4..].trim()),
            "RESTORE" => {
                let arg = command[7..].trim();
                if arg.is_empty() {
                    self.data_pointer = 0;
                } else {
                    let line = self.eval_number(arg)? as i32;
                    self.data_pointer = *self
                        .data_line_starts
                        .get(&line)
                        .ok_or_else(|| self.err(ErrorCode::NoData))?;
                }
                Ok(())
            }
            "AFTER" => self.execute_timer(command[5..].trim(), false),
            "EVERY" => self.execute_timer(command[5..].trim(), true),
            "CANCEL" => self.execute_cancel(command[6..].trim()),
            "SOUND" => self.execute_sound(command[5..].trim(), cursor),
            "ENV" => self.execute_sound_envelope(command[3..].trim(), false),
            "ENT" => self.execute_sound_envelope(command[3..].trim(), true),
            "RELEASE" => self.execute_sound_release(command[7..].trim()),
            "AUDIO" => self.execute_audio(command[5..].trim()),
            "DI" => {
                if upper != "DI" {
                    return Err(self.err(ErrorCode::Syntax));
                }
                self.interrupts_enabled = false;
                Ok(())
            }
            "EI" => {
                if upper != "EI" {
                    return Err(self.err(ErrorCode::Syntax));
                }
                self.interrupts_enabled = true;
                self.sound_poll_forced = self.has_sound_handlers;
                self.process_timers(cursor).map(|_| ())
            }
            "RANDOMIZE" => self.execute_randomize(command[9..].trim()),
            "SWAP" => self.execute_swap(command[4..].trim()),
            "CLEAR" if upper == "CLEAR INPUT" => {
                self.clear_input_buffer();
                Ok(())
            }
            "CLEAR" => {
                self.data_files.close_all()?;
                self.reset_audio();
                self.active_mesh_scene = ActiveMeshScene::default();
                self.mesh_shadow_map = None;
                self.mesh_light_maps = Default::default();
                self.graphics.reset_mesh_effects();
                for name in self.immediate_functions.keys() {
                    self.functions.remove(name);
                    self.single_line_function_cache.remove(name.as_str());
                }
                self.immediate_functions.clear();
                self.numeric_variables.clear();
                self.string_variables.clear();
                self.arrays.clear();
                self.sub_runtime.local_array_pool.clear();
                self.for_stack.clear();
                self.while_stack.clear();
                self.gosub_stack.clear();
                self.if_gosub_base = 0;
                self.data_pointer = 0;
                Ok(())
            }
            "RAD" => {
                self.angle_degrees = false;
                Ok(())
            }
            "DEG" => {
                self.angle_degrees = true;
                Ok(())
            }
            "DEF" => self.execute_def(command, cursor),
            "CALL" => self.execute_call(command[4..].trim()),
            "FNEND" => self.execute_fnend(),
            "FNEXIT" => self.execute_fnexit(),
            "SUBEND" => self.execute_subend(),
            "SUBEXIT" => self.execute_subexit(),
            "EXIT" if upper == "EXIT FN" => self.execute_fnexit(),
            "EXIT" if upper == "EXIT SUB" => self.execute_subexit(),
            "EXIT" if upper == "EXIT FOR" => self.execute_exit_for(cursor),
            "EXIT" if upper == "EXIT WHILE" => self.execute_exit_while(cursor),
            "CONTINUE" if upper == "CONTINUE" => self.execute_continue(cursor),
            "END" if upper == "END IF" => self.execute_end_if(cursor),
            "ENDIF" => self.execute_end_if(cursor),
            "END" => {
                self.data_files.close_all()?;
                self.finish_output_line();
                if self.current_line.is_none() {
                    self.stopped_cursor = None;
                }
                self.end_requested = true;
                Ok(())
            }
            "STOP" => {
                self.audio.stop_all();
                self.finish_output_line();
                let text = match self
                    .current_line
                    .or_else(|| self.line_numbers_cache.get(cursor.line_idx).copied())
                {
                    Some(line) => format!("Line {line}. Program stopped."),
                    None => "Program stopped.".to_string(),
                };
                self.write_line(&console::error_text(self.ansi_output, &text));
                self.stopped_cursor = Some(Cursor {
                    line_idx: cursor.line_idx,
                    cmd_idx: cursor.cmd_idx + 1,
                });
                self.return_line_plan = self.retain_current_line();
                Ok(())
            }
            "TRON" => {
                self.trace = true;
                Ok(())
            }
            "TROFF" => {
                self.trace = false;
                Ok(())
            }
            "PAUSE" => self.execute_pause(command[5..].trim(), cursor),
            "BEEP" => {
                if !command[4..].trim().is_empty() {
                    return Err(self.err(ErrorCode::ArgumentMismatch));
                }
                self.execute_sound("1,142,10,10", cursor)
            }
            "CLS" => {
                self.write("\x1b[2J\x1b[H");
                self.flush_stream_output();
                self.output_col = 0;
                self.line_open = false;
                Ok(())
            }
            "SCREEN" => self.execute_screen(command[6..].trim()),
            "MODE" => self.execute_mode(command[4..].trim()),
            "CLG" => {
                self.ensure_graphics_window()?;
                let mode = command[3..].trim();
                if !mode.is_empty() && !mode.eq_ignore_ascii_case("OFFSCREEN") {
                    return Err(self.err(ErrorCode::ArgumentMismatch));
                }
                self.graphics.clg();
                if mode.eq_ignore_ascii_case("OFFSCREEN") {
                    self.refresh_graphics_window()
                } else {
                    self.present_graphics_window()
                }
            }
            "INK" => {
                self.ensure_graphics_window()?;
                let color = self.eval_color_arguments(command[3..].trim())?;
                self.set_ink_arguments(color)
            }
            "PAPER" => {
                self.ensure_graphics_window()?;
                let color = self.eval_color_arguments(command[5..].trim())?;
                self.set_paper_arguments(color)
            }
            "PLOT" => self.execute_plot(command[4..].trim(), false),
            "PLOTR" => self.execute_plot(command[5..].trim(), true),
            "MOVE" => self.execute_move(command[4..].trim(), false),
            "MOVER" => self.execute_move(command[5..].trim(), true),
            "MOUSE" => self.execute_mouse(command[5..].trim()),
            "DRAW" => self.execute_draw(command[4..].trim(), false),
            "DRAWR" => self.execute_draw(command[5..].trim(), true),
            "RECTANGLE" => self.execute_rect(command[9..].trim(), false),
            "FRECTANGLE" => self.execute_rect(command[10..].trim(), true),
            "TRECTANGLE" => self.execute_textured_rect(command[10..].trim()),
            "TRIANGLE" => self.execute_triangle(command[8..].trim(), false),
            "FTRIANGLE" => self.execute_triangle(command[9..].trim(), true),
            "GTRIANGLE" => {
                let compiled = CompiledGouraud::compile(command[9..].trim())
                    .map_err(|e| self.with_current_line(e))?;
                self.execute_compiled_gouraud(&compiled)
            }
            "GLINE" => {
                let compiled = CompiledGouraudLine::compile(command[5..].trim())
                    .map_err(|error| self.with_current_line(error))?;
                self.execute_compiled_gouraud_line(&compiled)
            }
            "FMESH" => {
                let compiled = CompiledFlatMesh::compile(command[5..].trim())
                    .map_err(|error| self.with_current_line(error))?;
                self.execute_compiled_flat_mesh(&compiled)
            }
            "GMESH" => {
                let compiled = CompiledGouraudMesh::compile(command[5..].trim())
                    .map_err(|error| self.with_current_line(error))?;
                self.execute_compiled_gouraud_mesh(&compiled)
            }
            keyword @ ("MESHBOUNDS" | "MESHPROJECT") => {
                let compiled = CompiledMeshQuery::compile(keyword, command[keyword.len()..].trim())
                    .map_err(|error| self.with_current_line(error))?;
                self.execute_compiled_mesh_query(&compiled)
            }
            keyword @ ("MESHID" | "MESHFOG") => {
                let compiled =
                    CompiledMeshEffect::compile(keyword, command[keyword.len()..].trim())
                        .map_err(|error| self.with_current_line(error))?;
                self.execute_compiled_mesh_effect(&compiled)
            }
            "MESHSHADOW" => {
                let compiled = CompiledMeshShadow::compile(command[10..].trim())
                    .map_err(|error| self.with_current_line(error))?;
                self.execute_compiled_mesh_shadow(&compiled)
            }
            keyword @ ("MESHPOSE" | "MESHCAMERA" | "MESHLIGHT") => {
                let compiled = CompiledMeshSettings::compile(
                    MeshSettingsKind::from_keyword(keyword),
                    command[keyword.len()..].trim(),
                )
                .map_err(|error| self.with_current_line(error))?;
                self.execute_compiled_mesh_settings(&compiled)
            }
            "TTRIANGLE" => self.execute_textured_triangle(command[9..].trim()),
            "TQUAD" => self.execute_textured_quad(command[5..].trim()),
            "TMESH" => {
                let compiled = CompiledTexturedMesh::compile(command[5..].trim())
                    .map_err(|error| self.with_current_line(error))?;
                self.execute_compiled_textured_mesh(&compiled)
            }
            "CIRCLE" => self.execute_circle(command[6..].trim(), false),
            "CIRCLER" => self.execute_circle_relative(command[7..].trim(), false),
            "FCIRCLE" => self.execute_circle(command[7..].trim(), true),
            "FCIRCLER" => self.execute_circle_relative(command[8..].trim(), true),
            "FILL" => self.execute_fill(command[4..].trim()),
            "ORIGIN" => {
                self.ensure_graphics_window()?;
                let args = self.eval_numbers(command[6..].trim())?;
                if args.is_empty() {
                    return self.graphics.set_origin(0, 0, None);
                }
                if !matches!(args.len(), 2 | 6) {
                    return Err(self.err(ErrorCode::ArgumentMismatch));
                }
                let viewport = if args.len() == 6 {
                    Some((
                        args[2] as i32,
                        args[3] as i32,
                        args[4] as i32,
                        args[5] as i32,
                    ))
                } else {
                    None
                };
                self.graphics
                    .set_origin(args[0] as i32, args[1] as i32, viewport)
            }
            "SCALE" => self.execute_scale(command[5..].trim()),
            "GRAPHRANGE" => self.execute_graph_range(command[10..].trim()),
            "CROSSAT" => self.execute_cross_at(command[7..].trim()),
            "XAXIS" => self.execute_xaxis(command[5..].trim()),
            "YAXIS" => self.execute_yaxis(command[5..].trim()),
            "GRAPH" => self.execute_graph(command[5..].trim()),
            "LOCATE" => {
                self.ensure_graphics_window()?;
                let args = self.eval_numbers(command[6..].trim())?;
                if args.len() != 2 {
                    return Err(self.err(ErrorCode::ArgumentMismatch));
                }
                self.graphics.locate(args[0] as i32, args[1] as i32);
                Ok(())
            }
            "GPRINT" => self.execute_gprint(command[6..].trim()),
            "LABEL" => self.execute_label(command[5..].trim()),
            "FRAME" => self.execute_frame(command[5..].trim(), cursor, ()),
            "MASK" => {
                self.ensure_graphics_window()?;
                let arg = command[4..].trim();
                let mask = if arg.is_empty() {
                    None
                } else {
                    Some(self.eval_number(arg)? as i32)
                };
                self.graphics.set_mask(mask)
            }
            "PENWIDTH" => {
                self.ensure_graphics_window()?;
                let width = self.eval_number(command[8..].trim())? as i32;
                self.graphics.set_pen_width(width)
            }
            "SMALLFONT" => {
                self.ensure_graphics_window()?;
                self.apply_font_background_mode(command[9..].trim())?;
                self.graphics.set_font(FontKind::Small);
                Ok(())
            }
            "BIGFONT" => {
                self.ensure_graphics_window()?;
                self.apply_font_background_mode(command[7..].trim())?;
                self.graphics.set_font(FontKind::Big);
                Ok(())
            }
            "LDIR" => {
                let angle = self.eval_number(command[4..].trim())?;
                if !angle.is_finite() {
                    return Err(self.err(ErrorCode::InvalidArgument));
                }
                self.ensure_graphics_window()?;
                self.graphics.set_ldir(angle)
            }
            "SPRITE" => self.execute_sprite(command[6..].trim()),
            "COLMODE" => {
                self.ensure_graphics_window()?;
                let mode = self.eval_number(command[7..].trim())? as i32;
                self.graphics.colmode(mode)
            }
            "COLCOLOR" => {
                self.ensure_graphics_window()?;
                let arg = command[8..].trim();
                let color = if arg.is_empty() {
                    None
                } else {
                    Some(self.eval_color(arg)?)
                };
                self.graphics.colcolor(color);
                Ok(())
            }
            "COLRESET" => {
                self.ensure_graphics_window()?;
                self.graphics.colreset();
                Ok(())
            }
            "BSAVE" => self.execute_bsave(command[5..].trim()),
            "BLOAD" => self.execute_bload(command[5..].trim()),
            _ if is_assignment(command) => self.execute_assignment(command),
            _ => Err(self.err(ErrorCode::Syntax)),
        }
    }

    #[inline(always)]
    fn execute_cached_command(
        &mut self,
        command: &CachedCommand,
        cursor: &mut Cursor,
        line_commands: &[String],
    ) -> BasicResult<()> {
        match command {
            CachedCommand::Noop => Ok(()),
            CachedCommand::Symbolic(symbolic) => {
                self.ensure_routine_catalog()?;
                // A current simple jump already contains its resolved number
                // and optional cursor. Copy these small values before mutating
                // the interpreter instead of cloning its Rc and redispatching.
                let cached_jump = {
                    let bound = symbolic.bound.borrow();
                    bound.as_ref().and_then(|(generation, _, command)| {
                        if *generation != self.label_generation {
                            return None;
                        }
                        match command.as_ref() {
                            CachedCommand::GotoConst { line, target } => {
                                Some((*line, *target, false))
                            }
                            CachedCommand::GosubConst { line, target } => {
                                Some((*line, *target, true))
                            }
                            _ => None,
                        }
                    })
                };
                if let Some((line, target, gosub)) = cached_jump {
                    if gosub {
                        self.push_gosub_return(Cursor {
                            line_idx: cursor.line_idx,
                            cmd_idx: cursor.cmd_idx + 1,
                        });
                    }
                    return self.jump_to_cached_line_checked(line, target.as_ref(), cursor, gosub);
                }
                let bound = self.bind_symbolic_command(symbolic)?;
                self.execute_cached_command(&bound, cursor, line_commands)?;
                if symbolic
                    .source
                    .get(..14)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("ON ERROR GOTO "))
                    && self.current_routine_error_scope().is_none()
                {
                    self.root_label_handler = Some(symbolic.source[14..].trim().to_string());
                }
                Ok(())
            }
            CachedCommand::Raw(command) => {
                self.execute_command(command.as_ref(), cursor, line_commands)
            }
            CachedCommand::MatAssignment(compiled) => {
                self.execute_compiled_mat_assignment(compiled.as_ref())
            }
            CachedCommand::MatPlot(compiled) => self.execute_mat_plot(compiled),
            CachedCommand::Assignment(compiled) => {
                self.execute_compiled_assignment(compiled.as_ref())
            }
            CachedCommand::MidAssignment(compiled) => {
                self.execute_compiled_mid_assignment(compiled.as_ref())
            }
            CachedCommand::StringCharAssignment {
                target,
                source,
                index,
            } => self.execute_string_char_assignment(target, source, index.as_ref()),
            CachedCommand::Ink(compiled) => self.execute_compiled_ink(compiled.as_ref()),
            CachedCommand::Plot(compiled) => self.execute_compiled_plot(compiled.as_ref()),
            CachedCommand::Move(compiled) => self.execute_compiled_move(compiled.as_ref()),
            CachedCommand::Draw(compiled) => self.execute_compiled_draw(compiled.as_ref()),
            CachedCommand::Rect(compiled) => self.execute_compiled_rect(compiled.as_ref()),
            CachedCommand::Triangle(compiled) => self.execute_compiled_triangle(compiled.as_ref()),
            CachedCommand::FlatTriangle(compiled) => {
                self.execute_compiled_flat_triangle(compiled.as_ref())
            }
            CachedCommand::Gouraud(compiled) => self.execute_compiled_gouraud(compiled.as_ref()),
            CachedCommand::GouraudLine(compiled) => {
                self.execute_compiled_gouraud_line(compiled.as_ref())
            }
            CachedCommand::FlatMesh(compiled) => self.execute_compiled_flat_mesh(compiled.as_ref()),
            CachedCommand::GouraudMesh(compiled) => {
                self.execute_compiled_gouraud_mesh(compiled.as_ref())
            }
            CachedCommand::MeshQuery(compiled) => {
                self.execute_compiled_mesh_query(compiled.as_ref())
            }
            CachedCommand::MeshEffect(compiled) => {
                self.execute_compiled_mesh_effect(compiled.as_ref())
            }
            CachedCommand::MeshShadow(compiled) => {
                self.execute_compiled_mesh_shadow(compiled.as_ref())
            }
            CachedCommand::MeshSettings(compiled) => {
                self.execute_compiled_mesh_settings(compiled.as_ref())
            }
            CachedCommand::Circle(compiled) => self.execute_compiled_circle(compiled.as_ref()),
            CachedCommand::Fill(compiled) => self.execute_compiled_fill(compiled.as_ref()),
            CachedCommand::TexturedRect(compiled) => {
                self.execute_compiled_textured_rect(compiled.as_ref())
            }
            CachedCommand::TexturedTriangle(compiled) => {
                self.execute_compiled_textured_triangle(compiled.as_ref())
            }
            CachedCommand::TexturedQuad(compiled) => {
                self.execute_compiled_textured_quad(compiled.as_ref())
            }
            CachedCommand::TexturedMesh(compiled) => {
                self.execute_compiled_textured_mesh(compiled.as_ref())
            }
            CachedCommand::InlineIfGuard {
                condition,
                false_cmd_idx,
                ..
            } => {
                if condition.eval(self).map_err(|mut err| {
                    if err.line.is_none() {
                        err.line = self.current_line;
                    }
                    err
                })? == 0.0
                {
                    cursor.cmd_idx = *false_cmd_idx;
                }
                Ok(())
            }
            CachedCommand::InlineJump { target_cmd_idx } => {
                cursor.cmd_idx = *target_cmd_idx;
                Ok(())
            }
            CachedCommand::BlockIf(condition) => {
                self.execute_cached_block_if(condition.as_ref(), cursor)
            }
            CachedCommand::BlockElseIf(condition) => {
                self.execute_cached_block_elseif(condition.as_ref(), cursor)
            }
            CachedCommand::Else => self.execute_else(cursor),
            CachedCommand::EndIf => self.execute_end_if(cursor),
            CachedCommand::OnGoto { selector, targets } => {
                self.execute_cached_on(selector.as_ref(), targets, false, cursor)
            }
            CachedCommand::OnGosub { selector, targets } => {
                self.execute_cached_on(selector.as_ref(), targets, true, cursor)
            }
            CachedCommand::For(compiled) => self.execute_compiled_for(compiled.as_ref(), cursor),
            CachedCommand::Continue => self.execute_continue(cursor),
            CachedCommand::GotoConst { line, target } => {
                self.jump_to_cached_line_checked(*line, target.as_ref(), cursor, false)
            }
            CachedCommand::GosubConst { line, target } => {
                self.push_gosub_return(Cursor {
                    line_idx: cursor.line_idx,
                    cmd_idx: cursor.cmd_idx + 1,
                });
                self.jump_to_cached_line_checked(*line, target.as_ref(), cursor, true)
            }
            CachedCommand::Call(compiled) => self.execute_compiled_call(compiled.as_ref()),
            CachedCommand::Return => self.execute_return(cursor),
            CachedCommand::FnEnd => self.execute_fnend(),
            CachedCommand::FnExit => self.execute_fnexit(),
            CachedCommand::SubEnd => self.execute_subend(),
            CachedCommand::SubExit => self.execute_subexit(),
            CachedCommand::Local => self.execute_local(),
            CachedCommand::Read(targets) => self.execute_read_targets(targets),
            CachedCommand::Next(var) => self.execute_next_cached(var.as_deref(), cursor),
            CachedCommand::While(condition) => {
                self.execute_compiled_while(condition.clone(), cursor)
            }
            CachedCommand::Wend => self.execute_wend(cursor),
            CachedCommand::NumericAssignment(compiled)
            | CachedCommand::NumericBlock { first: compiled, .. } => match compiled.as_ref() {
                CompiledNumericAssignment::Scalar {
                    target,
                    target_slot,
                    rhs,
                    ..
                } => match rhs {
                    FastNumericScalarRhs::Expr(rhs) => {
                        let value = rhs.eval(self).map_err(|e| self.with_current_line(e))?;
                        self.assign_numeric_scalar_target(target, target_slot, value);
                        Ok(())
                    }
                    FastNumericScalarRhs::SelfUpdate(update) => {
                        // SUB array aliases do not change scalar bindings. FN
                        // expressions still require their array/type checks.
                        if self.function_call_stack.is_empty() {
                            self.execute_cached_numeric_scalar_update(target, target_slot, update)
                        } else {
                            self.execute_compiled_assignment(compiled.fallback())
                        }
                    }
                },
                CompiledNumericAssignment::Array {
                    target,
                    indexes,
                    array_slot,
                    rhs,
                    pure_rhs,
                    ..
                } => {
                    let result = pure_rhs.as_deref().and_then(|plan| plan.eval(self));
                    let value = match result {
                        Some(result) => result,
                        None => rhs.eval(self),
                    }
                    .map_err(|e| self.with_current_line(e))?;
                    self.assign_compiled_numeric_array_target(target, indexes, array_slot, value)?;
                    self.return_number_value_for_active_function(target, value);
                    Ok(())
                }
            },
            CachedCommand::InlineSubCall(command) => {
                self.execute_cached_inline_sub_call(command, cursor)
            }
        }
    }

    /// Keeps the large cached-command dispatch out of both cold debugger
    /// loops. The normal interpreter still inlines the dispatcher directly.
    #[cold]
    #[inline(never)]
    fn execute_cached_command_debug(
        &mut self,
        command: &CachedCommand,
        cursor: &mut Cursor,
        line_commands: &[String],
    ) -> BasicResult<()> {
        self.execute_cached_command(command, cursor, line_commands)
    }

    #[inline(never)]
    fn execute_cached_numeric_scalar_update(
        &mut self,
        target: &str,
        target_slot: &CachedNumericSlot,
        update: &FastNumericScalarUpdate,
    ) -> BasicResult<()> {
        // Resolve the target once, read it before the right operand, and only
        // publish the result after the complete expression succeeds.
        let index = self
            .numeric_variables
            .resolve_cached_slot(target, target_slot);
        let left = self.numeric_variables.get_resolved_or_zero(index);
        let value = update
            .eval_after_left(self, left)
            .map_err(|e| self.with_current_line(e))?;
        self.numeric_variables.insert_resolved(index, value);
        Ok(())
    }

    #[inline]
    fn push_gosub_return(&mut self, return_cursor: Cursor) {
        let return_plan = (return_cursor.line_idx != usize::MAX)
            .then(|| self.active_line_plan.clone())
            .flatten();
        self.gosub_stack.push(GosubFrame {
            return_cursor,
            return_plan,
            if_depth: self.if_stack.len(),
            for_depth: self.for_stack.len(),
            while_depth: self.while_stack.len(),
        });
    }

    fn retain_current_line(&self) -> Option<Rc<RetainedLinePlan>> {
        if let Some(plan) = &self.active_line_plan {
            return Some(plan.clone());
        }
        let line = self.current_line?;
        self.retain_stored_line(line)
    }

    fn retain_stored_line(&self, line: i32) -> Option<Rc<RetainedLinePlan>> {
        let index = self.line_index(line)?;
        Some(Rc::new(RetainedLinePlan {
            line,
            source: Rc::from(self.program.get(line)?),
            commands: self.compiled_line_cache.get(index)?.clone(),
            metadata: self
                .execution_source_cache
                .get(&line)
                .cloned()
                .unwrap_or_default(),
        }))
    }

    #[inline]
    fn protected_if_depth(&self) -> usize {
        if self.gosub_stack.len() > self.if_gosub_base {
            self.gosub_stack.last().unwrap().if_depth
        } else {
            0
        }
    }

    fn execute_return(&mut self, cursor: &mut Cursor) -> BasicResult<()> {
        if self.gosub_stack.len() <= self.if_gosub_base {
            return Err(self.err(ErrorCode::ReturnWithoutGosub));
        }
        let frame = self
            .gosub_stack
            .pop()
            .ok_or_else(|| self.err(ErrorCode::ReturnWithoutGosub))?;
        // RETURN closes only the callee's IF blocks. The caller can itself be
        // suspended in a different source region, including recursive calls.
        self.if_stack.truncate(frame.if_depth);
        // A handler can return to the very RETURN that it interrupted. Retain
        // that line so both run loops recognize the control transfer instead
        // of advancing past it merely because the cursor is unchanged.
        let return_plan = frame.return_plan.or_else(|| {
            (frame.return_cursor == *cursor && cursor.line_idx != usize::MAX)
                .then(|| self.retain_current_line())
                .flatten()
        });
        *cursor = frame.return_cursor;
        if let Some(plan) = return_plan {
            cursor.line_idx = self.merge_line_index(plan.line);
            self.return_line_plan = Some(plan);
        }
        if self.active_module.is_some() {
            return Ok(());
        }
        self.restore_timer_interrupt_if_returned();
        if self
            .sound_isr_markers
            .last()
            .is_some_and(|(depth, _)| *depth == self.gosub_stack.len())
        {
            if let Some((_, enabled)) = self.sound_isr_markers.pop() {
                self.interrupts_enabled = enabled;
                self.sound_poll_forced = self.has_sound_handlers;
            }
        }
        Ok(())
    }

    fn restore_timer_interrupt_if_returned(&mut self) {
        if self
            .timer_isr_markers
            .last()
            .is_some_and(|marker| *marker == self.gosub_stack.len())
        {
            self.timer_isr_markers.pop();
            if let Some(state) = self.timer_isr_stack.pop() {
                self.current_interrupt_priority = state.priority;
                self.interrupts_enabled = state.interrupts_enabled;
                self.sound_poll_forced = self.has_sound_handlers;
            }
        }
    }

    fn unwind_interrupts_to_gosub_depth(&mut self, depth: usize) {
        if self.active_module.is_some() {
            return;
        }
        // Every ISR owns a GOSUB frame. Discarding a call can abandon several
        // nested ISRs; restore them in return order without touching an ISR
        // which was already running when the call began.
        loop {
            let timer = self
                .timer_isr_markers
                .last()
                .copied()
                .filter(|d| *d >= depth);
            let sound = self
                .sound_isr_markers
                .last()
                .map(|(d, _)| *d)
                .filter(|d| *d >= depth);
            match (timer, sound) {
                (Some(timer), sound) if sound.is_none_or(|sound| timer > sound) => {
                    self.timer_isr_markers.pop();
                    if let Some(state) = self.timer_isr_stack.pop() {
                        self.current_interrupt_priority = state.priority;
                        self.interrupts_enabled = state.interrupts_enabled;
                    }
                }
                (_, Some(_)) => {
                    if let Some((_, enabled)) = self.sound_isr_markers.pop() {
                        self.interrupts_enabled = enabled;
                    }
                }
                _ => break,
            }
            self.sound_poll_forced = self.has_sound_handlers;
        }
    }

    fn execute_cached_block_if(
        &mut self,
        condition: &CompiledNumberExpr,
        cursor: &mut Cursor,
    ) -> BasicResult<()> {
        if condition.eval(self).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })? != 0.0
        {
            self.if_stack.push(Cursor {
                line_idx: cursor.line_idx,
                cmd_idx: cursor.cmd_idx,
            });
            return Ok(());
        }
        self.jump_to_next_if_branch(cursor)
    }

    fn execute_cached_block_elseif(
        &mut self,
        condition: &CompiledNumberExpr,
        cursor: &mut Cursor,
    ) -> BasicResult<()> {
        let current = Cursor {
            line_idx: cursor.line_idx,
            cmd_idx: cursor.cmd_idx,
        };
        if self.pending_if_branch.as_ref() != Some(&current) {
            return self.skip_after_matching_end_if(cursor);
        }
        self.pending_if_branch = None;
        if condition.eval(self).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })? == 0.0
        {
            return self.jump_to_next_if_branch(cursor);
        }
        self.if_stack.push(current);
        Ok(())
    }

    fn execute_cached_on(
        &mut self,
        selector: &CompiledNumberExpr,
        targets: &[i32],
        gosub: bool,
        cursor: &mut Cursor,
    ) -> BasicResult<()> {
        let selector = selector.eval(self).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })? as i32;
        if selector <= 0 || selector as usize > targets.len() {
            return Ok(());
        }
        let target = targets[selector as usize - 1];
        if gosub {
            self.push_gosub_return(Cursor {
                line_idx: cursor.line_idx,
                cmd_idx: cursor.cmd_idx + 1,
            });
            return self.jump_to_line_checked(target, cursor, true);
        }
        self.jump_to_line_checked(target, cursor, false)
    }

    /// Executes one flattened inline IF while exposing its selected source
    /// instructions to the debugger. This deliberately lives outside the hot
    /// interpreter path: ordinary RUN keeps using `execute_cached_inline_if_fast`.
    ///
    /// `commands` and `metadata` are retained snapshots of the same execution
    /// plan. In particular, a MERGE inside the clause may rebuild the global
    /// caches, but the remainder of the already selected clause must continue
    /// against the old plan just as it does without the debugger.
    #[cold]
    #[inline(never)]
    fn execute_cached_inline_if_debug(
        &mut self,
        commands: &[Rc<CachedCommand>],
        metadata: &[ExecutionMetadata],
        source_line: i32,
        source_code: &str,
        cursor: &mut Cursor,
    ) -> BasicResult<Option<CachedExecutionFailure>> {
        let mut line_idx = cursor.line_idx;
        let guard_idx = cursor.cmd_idx;
        let guard = commands
            .get(guard_idx)
            .expect("inline IF guard must exist in its compiled line")
            .as_ref();
        let (condition, else_cmd_idx, end_cmd_idx) = match guard {
            CachedCommand::InlineIfGuard {
                condition,
                else_cmd_idx,
                end_cmd_idx,
                ..
            } => (condition, *else_cmd_idx, *end_cmd_idx),
            _ => unreachable!("inline IF debug path requires a guard command"),
        };

        let condition_true = match condition.eval(self).map_err(|mut error| {
            if error.line.is_none() {
                error.line = self.current_line;
            }
            error
        }) {
            Ok(value) => value != 0.0,
            Err(error) => {
                return Ok(Some(CachedExecutionFailure {
                    error,
                    retry: *cursor,
                    next: Cursor {
                        line_idx,
                        cmd_idx: guard_idx + 1,
                    },
                }));
            }
        };

        let branch_start = if condition_true {
            guard_idx + 1
        } else {
            else_cmd_idx.unwrap_or(end_cmd_idx)
        };
        *cursor = Cursor {
            line_idx,
            cmd_idx: branch_start,
        };

        while cursor.line_idx == line_idx && cursor.cmd_idx < end_cmd_idx {
            let Some(command) = commands.get(cursor.cmd_idx).map(Rc::as_ref) else {
                return Ok(None);
            };
            let command_metadata = metadata.get(cursor.cmd_idx);
            let debugger_boundary = command_metadata.map_or_else(
                || !command.is_hidden_execution_command(),
                |metadata| metadata.debugger_boundary,
            );
            if debugger_boundary {
                match self.debug_before_cached_command(
                    cursor,
                    source_line,
                    command_metadata,
                    Some(source_code),
                )? {
                    DebugHookControl::Run => {}
                    DebugHookControl::Relocate(target) => {
                        *cursor = target;
                        return Ok(None);
                    }
                    DebugHookControl::Abort => return Err(debug_abort_error()),
                }
            }

            let debug_depth = self.debug_depth();
            let old_lines = self.line_numbers_cache.clone();
            let mut before = *cursor;
            let mut next = Cursor {
                line_idx,
                cmd_idx: cursor.cmd_idx + 1,
            };
            let internal_cursor_change = matches!(
                command,
                CachedCommand::InlineIfGuard { .. } | CachedCommand::InlineJump { .. }
            );
            let result = self.execute_cached_command_debug(command, cursor, &[]);
            if !Rc::ptr_eq(&old_lines, &self.line_numbers_cache) && !self.restart_run_loop {
                line_idx = self.merge_line_index(source_line);
                before.line_idx = line_idx;
                next.line_idx = line_idx;
            }
            if let Err(error) = result {
                if debugger_boundary {
                    self.debug_finished_cached_command(
                        &before,
                        debug_depth,
                        false,
                        false,
                        command_metadata,
                        Some(source_code),
                    );
                }
                return Ok(Some(CachedExecutionFailure {
                    error,
                    retry: before,
                    next,
                }));
            }
            if debugger_boundary {
                self.debug_finished_cached_command(
                    &before,
                    debug_depth,
                    self.repeat_current_command,
                    *cursor != before,
                    command_metadata,
                    Some(source_code),
                );
            }

            if self.repeat_current_command {
                return Ok(None);
            }
            if self.end_requested
                || self.stopped_cursor.is_some()
                || self.function_return_requested
                || self.sub_return_requested
                || self.restart_run_loop
            {
                if *cursor == before && !self.restart_run_loop {
                    *cursor = next;
                }
                return Ok(None);
            }

            if *cursor != before {
                if !(internal_cursor_change
                    && cursor.line_idx == line_idx
                    && cursor.cmd_idx >= branch_start
                    && cursor.cmd_idx <= end_cmd_idx)
                {
                    return Ok(None);
                }
            } else {
                *cursor = next;
            }
        }
        Ok(None)
    }

    #[inline(always)]
    fn execute_cached_inline_if_fast(
        &mut self,
        commands: &[Rc<CachedCommand>],
        cursor: &mut Cursor,
        observer: &impl profile::Observer,
    ) -> BasicResult<Option<CachedExecutionFailure>> {
        let mut line_idx = cursor.line_idx;
        let source_line = self.current_line;
        let guard_idx = cursor.cmd_idx;
        let guard = commands
            .get(guard_idx)
            .expect("inline IF guard must exist in its compiled line")
            .as_ref();
        let (condition, then_end_cmd_idx, else_cmd_idx, end_cmd_idx, then_fast, else_fast) =
            match guard {
                CachedCommand::InlineIfGuard {
                    condition,
                    then_end_cmd_idx,
                    else_cmd_idx,
                    end_cmd_idx,
                    then_fast,
                    else_fast,
                    ..
                } => (
                    condition,
                    *then_end_cmd_idx,
                    *else_cmd_idx,
                    *end_cmd_idx,
                    *then_fast,
                    *else_fast,
                ),
                _ => unreachable!("inline IF fast path requires a guard command"),
            };

        let condition_true = match condition.eval(self).map_err(|mut error| {
            if error.line.is_none() {
                error.line = self.current_line;
            }
            error
        }) {
            Ok(value) => value != 0.0,
            Err(error) => {
                return Ok(Some(CachedExecutionFailure {
                    error,
                    retry: *cursor,
                    next: Cursor {
                        line_idx,
                        cmd_idx: guard_idx + 1,
                    },
                }));
            }
        };

        let (branch_start, branch_end, branch_fast) = if condition_true {
            (guard_idx + 1, then_end_cmd_idx, then_fast)
        } else {
            let start = else_cmd_idx.unwrap_or(end_cmd_idx);
            (start, end_cmd_idx, else_fast)
        };
        *cursor = Cursor {
            line_idx,
            cmd_idx: branch_start,
        };

        // A single assignment is by far the most common inline-IF body. Keep
        // it on a straight path instead of constructing and advancing a slice
        // iterator for one element.
        if branch_fast && branch_end == branch_start + 1 {
            let command = commands[branch_start].as_ref();
            debug_assert!(command.is_fast_inline_leaf());
            if let Err(error) = self.execute_cached_command(command, cursor, &[]) {
                return Ok(Some(CachedExecutionFailure {
                    error,
                    retry: Cursor {
                        line_idx,
                        cmd_idx: branch_start,
                    },
                    next: Cursor {
                        line_idx,
                        cmd_idx: branch_start + 1,
                    },
                }));
            }
            if self.repeat_current_command {
                cursor.cmd_idx = branch_start;
                return Ok(None);
            }
            if self.end_requested
                || self.stopped_cursor.is_some()
                || self.function_return_requested
                || self.sub_return_requested
            {
                cursor.cmd_idx = branch_start + 1;
                return Ok(None);
            }
            cursor.cmd_idx = end_cmd_idx;
            return Ok(None);
        }

        if branch_fast {
            for (offset, command) in commands[branch_start..branch_end].iter().enumerate() {
                let command_idx = branch_start + offset;
                debug_assert!(command.is_fast_inline_leaf());
                let result = self.execute_cached_command(command.as_ref(), cursor, &[]);
                if let Err(error) = result {
                    return Ok(Some(CachedExecutionFailure {
                        error,
                        retry: Cursor {
                            line_idx,
                            cmd_idx: command_idx,
                        },
                        next: Cursor {
                            line_idx,
                            cmd_idx: command_idx + 1,
                        },
                    }));
                }
                if self.repeat_current_command {
                    cursor.cmd_idx = command_idx;
                    return Ok(None);
                }
                if self.end_requested
                    || self.stopped_cursor.is_some()
                    || self.function_return_requested
                    || self.sub_return_requested
                {
                    cursor.cmd_idx = command_idx + 1;
                    return Ok(None);
                }
            }
            cursor.cmd_idx = end_cmd_idx;
            return Ok(None);
        }

        while cursor.line_idx == line_idx && cursor.cmd_idx < end_cmd_idx {
            let Some(command) = commands.get(cursor.cmd_idx).map(Rc::as_ref) else {
                return Ok(None);
            };
            let internal_cursor_change = matches!(
                command,
                CachedCommand::InlineIfGuard { .. } | CachedCommand::InlineJump { .. }
            );
            let old_lines = self.line_numbers_cache.clone();
            let mut before = *cursor;
            let mut next = Cursor {
                line_idx,
                cmd_idx: cursor.cmd_idx + 1,
            };
            let result = observer.execute(self, command, cursor);
            if !Rc::ptr_eq(&old_lines, &self.line_numbers_cache) && !self.restart_run_loop {
                if let Some(line) = source_line {
                    line_idx = self.merge_line_index(line);
                    before.line_idx = line_idx;
                    next.line_idx = line_idx;
                }
            }
            if let Err(error) = result {
                return Ok(Some(CachedExecutionFailure {
                    error,
                    retry: before,
                    next,
                }));
            }

            if self.repeat_current_command {
                return Ok(None);
            }
            if self.end_requested
                || self.stopped_cursor.is_some()
                || self.function_return_requested
                || self.sub_return_requested
                || self.restart_run_loop
            {
                if *cursor == before && !self.restart_run_loop {
                    *cursor = next;
                }
                return Ok(None);
            }
            if *cursor != before {
                if internal_cursor_change
                    && cursor.line_idx == line_idx
                    && cursor.cmd_idx >= branch_start
                    && cursor.cmd_idx <= end_cmd_idx
                {
                    continue;
                }
                return Ok(None);
            }
            *cursor = next;
        }
        Ok(None)
    }

    fn execute_file_open(&mut self, args: &str) -> BasicResult<()> {
        let for_pos =
            file_syntax_separator(args, "FOR").ok_or_else(|| self.err(ErrorCode::Syntax))?;
        let tail = args[for_pos + 3..].trim();
        let as_pos =
            file_syntax_separator(tail, "AS").ok_or_else(|| self.err(ErrorCode::Syntax))?;
        let mode = match tail[..as_pos].trim().to_ascii_uppercase().as_str() {
            "INPUT" => FileMode::Input,
            "OUTPUT" => FileMode::Output,
            "APPEND" => FileMode::Append,
            _ => return Err(self.err(ErrorCode::Syntax)),
        };
        let channel = tail[as_pos + 2..]
            .trim()
            .strip_prefix('#')
            .ok_or_else(|| self.err(ErrorCode::Syntax))?;
        let path = self.eval_value(args[..for_pos].trim())?.into_string()?;
        let number = self.eval_file_channel(channel.trim())?;
        self.data_files.check_free(number)?;
        let path = self.resolve_data_path(&path, mode)?;
        let (identity, path) = match &self.packed_files {
            Some(files) => {
                let identity = files.identity(&path)?;
                self.data_files.check_path_free(&identity, mode)?;
                (identity, files.resolve(path, mode)?)
            }
            None => (path.clone(), path),
        };
        self.data_files.open(number, identity, &path, mode)
    }

    fn resolve_data_path(&self, path: &str, mode: FileMode) -> BasicResult<PathBuf> {
        if path.is_empty() || path.contains('\0') {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let root = self.canonical_root_dir();
        let candidate = Self::match_existing_case(self.resolve_under_root(
            &root,
            &self.effective_base_dir(),
            path,
            ParentAtRoot::Reject,
        )?);
        if candidate == root {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        if self.packed_files.is_some() {
            return Ok(candidate);
        }
        if candidate.exists() {
            return candidate
                .canonicalize()
                .map_err(|_| self.err(ErrorCode::FileIoError));
        }
        let parent = candidate
            .parent()
            .ok_or_else(|| self.err(ErrorCode::InvalidArgument))?;
        // Canonical paths identify channels reached through different aliases;
        // containment has already been checked in the logical virtual tree.
        let parent = parent.canonicalize().map_err(|error| {
            if mode == FileMode::Input && error.kind() == io::ErrorKind::NotFound {
                self.err(ErrorCode::FileNotFound)
            } else {
                self.err(ErrorCode::FileIoError)
            }
        })?;
        Ok(parent.join(
            candidate
                .file_name()
                .ok_or_else(|| self.err(ErrorCode::InvalidArgument))?,
        ))
    }

    fn eval_file_channel(&mut self, expression: &str) -> BasicResult<u8> {
        let value = self.eval_value(expression)?;
        let Value::Number(number) = value else {
            return Err(self.err(ErrorCode::InvalidArgument));
        };
        data_files::channel_number(number)
    }

    fn file_channel_body<'a>(
        &mut self,
        args: &'a str,
        require_comma: bool,
    ) -> BasicResult<(u8, &'a str)> {
        let args = args
            .trim()
            .strip_prefix('#')
            .ok_or_else(|| self.err(ErrorCode::Syntax))?;
        let comma = file_syntax_separator(args, ",");
        if require_comma && comma.is_none() {
            return Err(self.err(ErrorCode::Syntax));
        }
        let number_expr = &args[..comma.unwrap_or(args.len())];
        let number = self.eval_file_channel(number_expr.trim())?;
        Ok((number, comma.map_or("", |pos| args[pos + 1..].trim())))
    }

    fn execute_file_close(&mut self, args: &str) -> BasicResult<()> {
        if args.is_empty() {
            return self.data_files.close_all();
        }
        let mut numbers = Vec::new();
        for part in split_arguments(args) {
            let expr = part
                .trim()
                .strip_prefix('#')
                .ok_or_else(|| self.err(ErrorCode::Syntax))?;
            let number = self.eval_file_channel(expr)?;
            self.data_files.check_open(number)?;
            numbers.push(number);
        }
        self.data_files.close(&numbers)
    }

    fn execute_file_write(&mut self, args: &str) -> BasicResult<()> {
        let (number, body) = self.file_channel_body(args, false)?;
        self.data_files.check_output(number)?;
        if body.is_empty() && file_syntax_separator(args, ",").is_some() {
            return Err(self.err(ErrorCode::Syntax));
        }
        let mut fields = Vec::new();
        if !body.is_empty() {
            for expr in split_arguments(body) {
                fields.push(match self.eval_value(&expr)? {
                    Value::Number(number) => data_files::format_number(number)?,
                    Value::Str(text) => format!("\"{}\"", text.replace('"', "\"\"")),
                    Value::ArrayRef(_) => return Err(self.err(ErrorCode::TypeMismatch)),
                });
            }
        }
        self.data_files.write(number, &(fields.join(",") + "\n"))?;
        self.data_files.flush(number)
    }

    fn execute_file_input(&mut self, args: &str, line_input: bool) -> BasicResult<()> {
        let (number, body) = self.file_channel_body(args, true)?;
        self.data_files.check_input(number)?;
        let targets = split_arguments(body);
        if body.is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }
        if line_input && targets.len() != 1 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let compiled = targets
            .iter()
            .map(|target| {
                let name = target
                    .split('(')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase();
                if is_reserved_identifier_name(&name) {
                    return Err(self.err(ErrorCode::InvalidArgument));
                }
                compile_assignment_lvalue(target, ErrorCode::InvalidArgument)
            })
            .collect::<BasicResult<Vec<_>>>()?;
        if line_input && !assignment_target_is_string(&targets[0]) {
            return Err(self.err(ErrorCode::TypeMismatch));
        }
        let fields = if line_input {
            vec![self.data_files.line(number)?]
        } else {
            self.data_files.record(number)?
        };
        if fields.len() != targets.len() {
            return Err(self.err(ErrorCode::VarNumberMismatch));
        }
        let values = targets
            .iter()
            .zip(fields)
            .map(|(target, field)| {
                if assignment_target_is_string(target) {
                    Ok(Value::string(field))
                } else {
                    data_files::parse_number(&field).map(Value::number)
                }
            })
            .collect::<BasicResult<Vec<_>>>()?;
        for (target, value) in compiled.iter().zip(values) {
            self.assign_compiled_lvalue(target, value)?;
        }
        Ok(())
    }

    fn execute_print(&mut self, args: &str) -> BasicResult<()> {
        if args.trim_start().starts_with('#') {
            let (number, body) = self.file_channel_body(args, true)?;
            self.data_files.check_output(number)?;
            let result = self.execute_print_to(body, PrintDestination::File(number));
            let flushed = self.data_files.flush(number);
            result?;
            return flushed;
        }
        self.execute_print_to(args, PrintDestination::Console(None))
    }

    fn execute_print_to(
        &mut self,
        args: &str,
        destination: PrintDestination<'_>,
    ) -> BasicResult<()> {
        if args.trim().is_empty() {
            self.print_newline(destination)?;
            return Ok(());
        }
        let mut start = 0;
        let mut depth = 0i32;
        let mut in_string = false;
        let mut newline = true;
        let mut modifiers = PrintModifiers {
            escape_generation: self.print_escape_generation,
            ..PrintModifiers::default()
        };
        for (end, ch) in args
            .char_indices()
            .chain(std::iter::once((args.len(), '\n')))
        {
            if ch == '"' {
                in_string = !in_string;
            } else if !in_string {
                match ch {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    ';' | ',' | '\n' if depth == 0 => {
                        self.print_list_item(
                            args[start..end].trim(),
                            (ch != '\n').then_some(ch),
                            &mut modifiers,
                            destination,
                        )?;
                        if self.end_requested
                            || self.function_return_requested
                            || self.sub_return_requested
                        {
                            return Ok(());
                        }
                        if ch == '\n' {
                            break;
                        }
                        newline = false;
                        start = end + 1;
                    }
                    _ => {}
                }
            }
        }
        if depth != 0 || in_string {
            return Err(self.err(ErrorCode::Syntax));
        }
        if newline || !args.trim_end().ends_with([';', ',']) {
            self.print_newline(destination)?;
        } else if matches!(destination, PrintDestination::Console(_)) {
            self.flush_stream_output();
        }
        Ok(())
    }

    fn print_list_item(
        &mut self,
        item: &str,
        sep: Option<char>,
        modifiers: &mut PrintModifiers,
        destination: PrintDestination<'_>,
    ) -> BasicResult<()> {
        if let Some(expr) =
            print_using_format_expr(item).map_err(|()| self.err(ErrorCode::Syntax))?
        {
            if sep != Some(';') {
                return Err(self.err(ErrorCode::Syntax));
            }
            let fmt = self.eval_value(expr)?.into_string()?;
            if !fmt.is_empty() && !valid_using_format(&fmt) {
                return Err(self.err(ErrorCode::UsingFormat));
            }
            modifiers.using_format = (!fmt.is_empty()).then_some(fmt);
            return Ok(());
        }

        let color_arguments = whole_function_argument(item, "COLOR");
        if let Some(arguments) = color_arguments {
            if destination == PrintDestination::Graphics {
                return Err(self.err(ErrorCode::ForbiddenExpression));
            }
            self.print_color_item(arguments, modifiers, destination)?;
        }
        let destination = match destination {
            PrintDestination::Console(_) => {
                PrintDestination::Console(modifiers.color_sequence.as_deref().map(|sequence| {
                    PrintStyle {
                        sequence,
                        has_background: modifiers.background.is_some(),
                        escape_generation: modifiers.escape_generation,
                    }
                }))
            }
            _ => destination,
        };
        if color_arguments.is_none() {
            if let Some(fmt) = modifiers.using_format.as_deref() {
                self.print_using_item(item, fmt, destination)?;
            } else if self.print_item(item, destination)? && sep == Some(';') {
                self.print_write(destination, " ")?;
            }
        }

        if sep == Some(',') {
            self.write_print_zone_spacing_to(destination)?;
        }
        Ok(())
    }

    fn print_color_item(
        &mut self,
        arguments: &str,
        modifiers: &mut PrintModifiers,
        destination: PrintDestination<'_>,
    ) -> BasicResult<()> {
        let parts = if arguments.trim().is_empty() {
            Vec::new()
        } else {
            split_arguments(arguments)
        };
        if parts.len() > 2 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let foreground = parts
            .first()
            .map(|expr| self.eval_color(expr))
            .transpose()?;
        let background = parts.get(1).map(|expr| self.eval_color(expr)).transpose()?;
        if !matches!(destination, PrintDestination::Console(_)) {
            return Ok(());
        }
        let Some(depth) = self.print_color_depth() else {
            return Ok(());
        };
        let Some(foreground) = foreground else {
            modifiers.background = Some(console::RESET_PRINT_BACKGROUND.to_string());
            modifiers.color_sequence = Some(console::RESET_PRINT_COLORS.to_string());
            return Ok(());
        };
        if let Some(background) = background {
            modifiers.background = Some(depth.background(background));
        }
        let mut sequence = depth.foreground(foreground);
        if let Some(background) = modifiers.background.as_deref() {
            sequence.push_str(background);
        }
        modifiers.color_sequence = Some(sequence);
        Ok(())
    }

    fn execute_zone(&mut self, args: &str) -> BasicResult<()> {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let parts = split_arguments(trimmed);
        if parts.len() != 1 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let value = self.eval_number(parts[0].trim())?;
        if !value.is_finite() || value.fract() != 0.0 {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let zone = value as isize;
        if zone < PRINT_ZONE_MIN as isize || zone > PRINT_ZONE_MAX as isize {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        self.print_zone = zone as usize;
        Ok(())
    }

    fn print_item(&mut self, item: &str, destination: PrintDestination<'_>) -> BasicResult<bool> {
        if item.is_empty() {
            return Ok(false);
        }
        if let Some(inner) = whole_function_argument(item, "SPC") {
            let count = nonnegative_usize_arg(self.eval_number(inner)?)?;
            self.print_write(destination, &" ".repeat(count))?;
            return Ok(false);
        }
        if let Some(inner) = whole_function_argument(item, "TAB") {
            let target = nonnegative_usize_arg(self.eval_number(inner)?)?;
            let target_col = target.saturating_sub(1) as i64;
            let current_col = self.print_column(destination);
            if target_col > current_col {
                self.print_write(
                    destination,
                    &" ".repeat((target_col - current_col) as usize),
                )?;
            }
            return Ok(false);
        }
        let value = self.eval_value(item)?;
        if self.end_requested || self.function_return_requested || self.sub_return_requested {
            return Ok(false);
        }
        match value {
            Value::Number(n) => {
                self.print_write(destination, &format_basic_number(n))?;
                Ok(true)
            }
            Value::Str(s) => {
                self.print_write(destination, &s)?;
                Ok(false)
            }
            Value::ArrayRef(_) => Err(self.err(ErrorCode::TypeMismatch)),
        }
    }

    fn print_using_item(
        &mut self,
        item: &str,
        fmt: &str,
        destination: PrintDestination<'_>,
    ) -> BasicResult<()> {
        if item.is_empty() {
            return Ok(());
        }
        let value = self.eval_value(item)?;
        if self.end_requested || self.function_return_requested || self.sub_return_requested {
            return Ok(());
        }
        match value {
            Value::Number(n) => self.print_write(destination, &format_using(n, fmt))?,
            Value::Str(s) => self.print_write(destination, &s)?,
            Value::ArrayRef(_) => return Err(self.err(ErrorCode::TypeMismatch)),
        }
        Ok(())
    }

    fn execute_assignment(&mut self, source: &str) -> BasicResult<()> {
        if contains_double_equal_top_level(source) {
            return Err(self.err(ErrorCode::Syntax));
        }
        if source
            .trim_start()
            .to_ascii_uppercase()
            .starts_with("MID$(")
        {
            return self.execute_assignment_interpreted(source);
        }
        let compiled = self
            .compiled_assignment(source)
            .map_err(|e| self.with_current_line(e))?;
        self.execute_compiled_assignment(compiled.as_ref())
    }

    fn execute_compiled_assignment(&mut self, compiled: &CompiledAssignment) -> BasicResult<()> {
        if !compiled.rhs_is_string && compiled.targets.len() == 1 {
            let target = &compiled.targets[0];
            if let Some(fast_rhs) = &compiled.fast_numeric_rhs {
                let value = fast_rhs.eval(self).map_err(|e| self.with_current_line(e))?;
                if let CompiledLValue::Scalar {
                    name,
                    is_string: false,
                    numeric_slot,
                } = target
                {
                    self.assign_numeric_scalar_target(name, numeric_slot, value);
                } else if let CompiledLValue::Array {
                    name,
                    indexes,
                    is_string: false,
                    array_slot,
                } = target
                {
                    self.assign_compiled_numeric_array_target(name, indexes, array_slot, value)?;
                    self.return_number_value_for_active_function(target.name(), value);
                } else {
                    let value = Value::number(value);
                    self.assign_compiled_lvalue(target, value.clone())?;
                    self.return_value_for_active_function(target.name(), &value);
                }
                return Ok(());
            }
            if let CompiledLValue::Scalar {
                name,
                is_string: false,
                numeric_slot,
            } = target
            {
                let value = eval_compiled_number(self, &compiled.rhs).map_err(|mut e| {
                    if e.line.is_none() {
                        e.line = self.current_line;
                    }
                    e
                })?;
                self.assign_numeric_scalar_target(name, numeric_slot, value);
                return Ok(());
            }
        }
        let value = (if compiled.rhs_is_string {
            eval_compiled(self, &compiled.rhs)
        } else {
            eval_compiled_number(self, &compiled.rhs).map(Value::number)
        })
        .map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })?;
        if let [target] = compiled.targets.as_slice() {
            if self.active_functions.is_empty() {
                return self.assign_compiled_lvalue(target, value);
            }
        }
        for target in &compiled.targets {
            if self
                .active_function_name()
                .is_some_and(|name| target.name().eq_ignore_ascii_case(name))
            {
                if matches!(value, Value::ArrayRef(_)) {
                    self.return_value_for_active_function(target.name(), &value);
                    continue;
                }
                if let CompiledLValue::Scalar { is_string, .. } = target {
                    if *is_string != matches!(value, Value::Str(_)) {
                        return Err(self.err(ErrorCode::TypeMismatch));
                    }
                    self.return_value_for_active_function(target.name(), &value);
                    continue;
                }
            }
            self.assign_compiled_lvalue(target, value.clone())?;
            self.return_value_for_active_function(target.name(), &value);
        }
        Ok(())
    }

    fn assign_compiled_numeric_array_target(
        &mut self,
        name: &str,
        indexes: &[CompiledNumberExpr],
        array_slot: &CachedArraySlot,
        value: f64,
    ) -> BasicResult<()> {
        match indexes.len() {
            1 => {
                let raw = [indexes[0].eval(self)? as i32];
                self.assign_compiled_numeric_array_value(name, array_slot, &raw, value)
            }
            2 => {
                let raw = [indexes[0].eval(self)? as i32, indexes[1].eval(self)? as i32];
                self.assign_compiled_numeric_array_value(name, array_slot, &raw, value)
            }
            3..=MAX_FAST_ARRAY_RANK => {
                let mut raw = [0; MAX_FAST_ARRAY_RANK];
                for (idx, expr) in indexes.iter().enumerate() {
                    raw[idx] = expr.eval(self)? as i32;
                }
                self.assign_compiled_numeric_array_value(
                    name,
                    array_slot,
                    &raw[..indexes.len()],
                    value,
                )
            }
            _ => {
                let raw = indexes
                    .iter()
                    .map(|expr| expr.eval(self).map(|n| n as i32))
                    .collect::<BasicResult<Vec<_>>>()?;
                self.assign_compiled_numeric_array_value(name, array_slot, &raw, value)
            }
        }
    }

    #[inline(always)]
    fn assign_compiled_numeric_array_value(
        &mut self,
        name: &str,
        array_slot: &CachedArraySlot,
        raw_indexes: &[i32],
        value: f64,
    ) -> BasicResult<()> {
        // The resolved slot is scoped to the current alias mapping. Fall
        // through for a first access, implicit DIM, debugger or a rank change.
        if self.debugger_state.is_none() {
            if let Some(resolved) = self.arrays.cached_slot_index(array_slot) {
                if let Some(array) = self.arrays.get_resolved_mut(resolved) {
                    if array.dims.len() == raw_indexes.len() && !array.is_string() {
                        let result = match raw_indexes {
                            [index] => array.set_number_direct_1d(*index, value),
                            [row, col] => array.set_number_direct_2d(*row, *col, value),
                            _ => array.set_number(raw_indexes, value),
                        };
                        return result.map_err(|e| self.with_current_line(e));
                    }
                }
            }
        }
        self.assign_numeric_array_slow(name, array_slot, raw_indexes, value)
    }

    #[inline(never)]
    fn assign_numeric_array_slow(
        &mut self,
        name: &str,
        array_slot: &CachedArraySlot,
        raw_indexes: &[i32],
        value: f64,
    ) -> BasicResult<()> {
        let current_line = self.current_line;
        let debug_write = self.debugger().is_some();
        let resolved = if self.array_aliases.is_empty() {
            self.arrays.resolve_cached_slot(name, array_slot)
        } else {
            self.resolve_cached_array_slot(name, array_slot)
        };
        if let Some(array) = self.arrays.get_resolved_mut(resolved) {
            if array.dims.len() == raw_indexes.len() {
                if array.is_string() {
                    return Err(self.err(ErrorCode::TypeMismatch));
                }
                let result = if raw_indexes.len() == 1 {
                    array.set_number_direct_1d(raw_indexes[0], value)
                } else {
                    array.set_number(raw_indexes, value)
                };
                if debug_write && result.is_ok() {
                    array.remember_debug_write(name, raw_indexes);
                }
                return result.map_err(|mut e| {
                    if e.line.is_none() {
                        e.line = current_line;
                    }
                    e
                });
            }
        }
        let key = self.array_lookup_key(name);
        let indexes = self.normalize_array_indexes_for_key(key.as_ref(), raw_indexes.to_vec())?;
        if self.arrays.get_resolved(resolved).is_none() {
            let dims = vec![10; indexes.len()];
            let array = ArrayValue::try_new(key.as_ref(), dims)
                .map_err(|error| self.with_current_line(error))?;
            self.arrays.insert_resolved(resolved, array);
        }
        let array = self.arrays.get_resolved_mut(resolved).unwrap();
        if array.is_string() {
            return Err(self.err(ErrorCode::TypeMismatch));
        }
        let result = array.set_number(&indexes, value);
        if debug_write && result.is_ok() {
            array.remember_debug_write(name, &indexes);
        }
        result.map_err(|mut e| {
            if e.line.is_none() {
                e.line = current_line;
            }
            e
        })
    }

    fn assign_numeric_scalar_target(&mut self, name: &str, slot: &CachedNumericSlot, value: f64) {
        if self.active_functions.is_empty() {
            self.numeric_variables.insert_cached(name, slot, value);
            return;
        }
        if self
            .active_function_name()
            .is_some_and(|function| name.eq_ignore_ascii_case(function))
        {
            self.return_value_for_active_function(name, &Value::number(value));
        } else {
            self.numeric_variables.insert_cached(name, slot, value);
        }
    }

    fn get_fast_number_variable(
        &mut self,
        name: &str,
        slot: &CachedNumericSlot,
    ) -> BasicResult<f64> {
        debug_assert!(self.active_functions.is_empty() || !self.function_call_stack.is_empty());
        if self.function_call_stack.is_empty() {
            return Ok(self.numeric_variables.get_cached_or_zero(name, slot));
        }
        self.get_cached_fn_number_variable(name, slot)
    }

    // Keep FN scope/type handling out of the ordinary expression evaluator.
    #[inline(never)]
    fn get_cached_fn_number_variable(
        &mut self,
        name: &str,
        slot: &CachedNumericSlot,
    ) -> BasicResult<f64> {
        if let Some(value) = self.active_function_return_value(name) {
            return value.as_number();
        }
        // Cached slots track presence across parameter/LOCAL restoration. An
        // absent scalar can still denote a whole array inside an FN expression.
        if let Some(value) = self.numeric_variables.get_cached(name, slot) {
            return Ok(value);
        }
        if self.array_exists(name) {
            return Err(BasicError::new(ErrorCode::TypeMismatch));
        }
        Ok(0.0)
    }

    fn execute_compiled_mid_assignment(
        &mut self,
        compiled: &CompiledMidAssignment,
    ) -> BasicResult<()> {
        let mut utf8 = [0; 4];
        let replacement = match &compiled.rhs {
            Expr::Str(literal) => Cow::Borrowed(literal.as_str()),
            Expr::Var(name) if compiled.first_variable_char && self.active_functions.is_empty() => {
                // The start expression can change either variable. Snapshot the observable character.
                let first = self.string_variables.get(name).and_then(|s| s.chars().next());
                let text: &str = match first {
                    Some(ch) => ch.encode_utf8(&mut utf8),
                    None => "",
                };
                Cow::Borrowed(text)
            }
            rhs => {
                let text = eval_compiled(self, rhs)
                    .and_then(|value| value.into_string())
                    .map_err(|mut e| {
                        if e.line.is_none() {
                            e.line = self.current_line;
                        }
                        e
                    })?;
                Cow::Owned(text)
            }
        };
        let start = eval_compiled_number(self, &compiled.start).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })? as isize;
        if start < 1 {
            return Err(self.err(ErrorCode::OutOfBounds));
        }
        let start = (start - 1) as usize;
        let count = compiled
            .count
            .as_ref()
            .map(|expr| {
                let len = eval_compiled_number(self, expr).map_err(|mut e| {
                    if e.line.is_none() {
                        e.line = self.current_line;
                    }
                    e
                })? as isize;
                if len < 0 {
                    return Err(self.err(ErrorCode::OutOfBounds));
                }
                Ok(len as usize)
            })
            .transpose()?;
        self.replace_mid_string_variable(&compiled.target, start, count, &replacement);
        Ok(())
    }

    fn eval_compiled_color_arguments(
        &mut self,
        compiled: &CompiledColorArguments,
    ) -> BasicResult<EvaluatedColorArguments> {
        match compiled {
            CompiledColorArguments::Single(expr) => {
                expr.eval(self).map(EvaluatedColorArguments::Single)
            }
            CompiledColorArguments::Rgb(rgb) => {
                let red = rgb[0].eval(self).map_err(|e| self.with_current_line(e))? as i32;
                let green = rgb[1].eval(self).map_err(|e| self.with_current_line(e))? as i32;
                let blue = rgb[2].eval(self).map_err(|e| self.with_current_line(e))? as i32;
                Ok(EvaluatedColorArguments::Rgb(red, green, blue))
            }
        }
    }

    fn set_ink_arguments(&mut self, color: EvaluatedColorArguments) -> BasicResult<()> {
        match color {
            EvaluatedColorArguments::Single(color) => {
                self.graphics.set_ink(color);
                Ok(())
            }
            EvaluatedColorArguments::Rgb(r, g, b) => self
                .graphics
                .set_ink_rgb(r, g, b)
                .map_err(|e| self.with_current_line(e)),
        }
    }

    fn set_paper_arguments(&mut self, color: EvaluatedColorArguments) -> BasicResult<()> {
        match color {
            EvaluatedColorArguments::Single(color) => {
                self.graphics.set_paper(color);
                Ok(())
            }
            EvaluatedColorArguments::Rgb(r, g, b) => self
                .graphics
                .set_paper_rgb(r, g, b)
                .map_err(|e| self.with_current_line(e)),
        }
    }

    fn execute_compiled_ink(&mut self, compiled: &CompiledColorArguments) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        let color = self.eval_compiled_color_arguments(compiled)?;
        self.set_ink_arguments(color)
    }

    fn execute_compiled_plot(&mut self, compiled: &CompiledPlot) -> BasicResult<()> {
        let window_blocked = self.graphics_window_blocked();
        if !window_blocked && !self.graphics_window_ready_for_program_drawing() {
            self.ensure_graphics_window()?;
        }
        let x = compiled
            .x
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let y = compiled
            .y
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let color = compiled
            .color
            .as_ref()
            .map(|expr| expr.eval(self))
            .transpose()?;
        if compiled.relative {
            self.graphics
                .plot(self.graphics.xpos() + x, self.graphics.ypos() + y, color);
        } else {
            self.graphics.plot(x, y, color);
        }
        if window_blocked {
            Ok(())
        } else {
            self.refresh_graphics_window_after_ensure()
        }
    }

    fn execute_compiled_move(&mut self, compiled: &CompiledMove) -> BasicResult<()> {
        if !self.graphics_window_blocked() {
            if self.graphics_window_ready_for_program_drawing() {
                self.pump_graphics_window_if_due()?;
            } else {
                self.ensure_graphics_window()?;
            }
        }
        let x = compiled
            .x
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let y = compiled
            .y
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        if compiled.relative {
            self.graphics
                .move_to(self.graphics.xpos() + x, self.graphics.ypos() + y);
        } else {
            self.graphics.move_to(x, y);
        }
        Ok(())
    }

    fn execute_compiled_draw(&mut self, compiled: &CompiledDraw) -> BasicResult<()> {
        let window_blocked = self.graphics_window_blocked();
        if !window_blocked && !self.graphics_window_ready_for_program_drawing() {
            self.ensure_graphics_window()?;
        }
        match compiled {
            CompiledDraw::To {
                x,
                y,
                color,
                relative,
            } => {
                let x = x.eval(self).map_err(|e| self.with_current_line(e))?;
                let y = y.eval(self).map_err(|e| self.with_current_line(e))?;
                let color = color.as_ref().map(|expr| expr.eval(self)).transpose()?;
                if *relative {
                    self.graphics.draw_to(
                        self.graphics.xpos() + x,
                        self.graphics.ypos() + y,
                        color,
                    );
                } else {
                    self.graphics.draw_to(x, y, color);
                }
            }
            CompiledDraw::Between {
                x1,
                y1,
                x2,
                y2,
                color,
            } => {
                let x1 = x1.eval(self).map_err(|e| self.with_current_line(e))?;
                let y1 = y1.eval(self).map_err(|e| self.with_current_line(e))?;
                let x2 = x2.eval(self).map_err(|e| self.with_current_line(e))?;
                let y2 = y2.eval(self).map_err(|e| self.with_current_line(e))?;
                let color = color.as_ref().map(|expr| expr.eval(self)).transpose()?;
                self.graphics.line_between(x1, y1, x2, y2, color);
            }
        }
        if window_blocked {
            Ok(())
        } else {
            self.refresh_graphics_window_after_ensure()
        }
    }

    fn execute_compiled_rect(&mut self, compiled: &CompiledRect) -> BasicResult<()> {
        let window_blocked = self.graphics_window_blocked();
        if !window_blocked && !self.graphics_window_ready_for_program_drawing() {
            self.ensure_graphics_window()?;
        }
        let x1 = compiled
            .x1
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let y1 = compiled
            .y1
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let x2 = compiled
            .x2
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let y2 = compiled
            .y2
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let color = compiled
            .color
            .as_ref()
            .map(|expr| expr.eval(self))
            .transpose()?;
        if let Some(alpha) = &compiled.alpha {
            let alpha = self.eval_alpha(alpha)?;
            self.graphics
                .filled_rectangle_with_alpha(x1, y1, x2, y2, color, alpha)?;
        } else if !compiled.filled
            || !self
                .graphics
                .filled_rectangle_unscaled(x1, y1, x2, y2, color)
        {
            self.graphics
                .rectangle(x1, y1, x2, y2, color, compiled.filled);
        }
        if window_blocked {
            Ok(())
        } else {
            self.refresh_graphics_window_after_ensure()
        }
    }

    fn execute_compiled_triangle(&mut self, compiled: &CompiledTriangle) -> BasicResult<()> {
        let window_blocked = self.graphics_window_blocked();
        if !window_blocked && !self.graphics_window_ready_for_program_drawing() {
            self.ensure_graphics_window()?;
        }
        let x0 = compiled
            .x0
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let y0 = compiled
            .y0
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let x1 = compiled
            .x1
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let y1 = compiled
            .y1
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let x2 = compiled
            .x2
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let y2 = compiled
            .y2
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let color = compiled
            .color
            .as_ref()
            .map(|expr| expr.eval(self))
            .transpose()?;
        if let Some(alpha) = &compiled.alpha {
            let alpha = self.eval_alpha(alpha)?;
            self.graphics
                .filled_triangle_with_alpha(x0, y0, x1, y1, x2, y2, color, alpha)?;
        } else {
            self.graphics
                .triangle(x0, y0, x1, y1, x2, y2, color, compiled.filled);
        }
        if window_blocked {
            Ok(())
        } else {
            self.refresh_graphics_window_after_ensure()
        }
    }

    fn execute_compiled_circle(&mut self, compiled: &CompiledCircle) -> BasicResult<()> {
        let window_blocked = self.graphics_window_blocked();
        if !window_blocked && !self.graphics_window_ready_for_program_drawing() {
            self.ensure_graphics_window()?;
        }
        let x_arg = compiled
            .x
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let x = if compiled.relative {
            self.graphics.xpos() + x_arg
        } else {
            x_arg
        };
        let y_arg = compiled
            .y
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let y = if compiled.relative {
            self.graphics.ypos() + y_arg
        } else {
            y_arg
        };
        let radius = compiled
            .radius
            .eval(self)
            .map_err(|e| self.with_current_line(e))?;
        let color = compiled
            .color
            .as_ref()
            .map(|expr| expr.eval(self))
            .transpose()?;
        let mut start = compiled
            .start
            .as_ref()
            .map(|expr| expr.eval(self).map_err(|e| self.with_current_line(e)))
            .transpose()?;
        let mut end = compiled
            .end
            .as_ref()
            .map(|expr| expr.eval(self).map_err(|e| self.with_current_line(e)))
            .transpose()?;
        let aspect = compiled
            .aspect
            .as_ref()
            .map(|expr| expr.eval(self).map_err(|e| self.with_current_line(e)))
            .transpose()?
            .unwrap_or(1.0);
        if self.angle_degrees {
            start = start.map(f64::to_radians);
            end = end.map(f64::to_radians);
        }
        if let Some(alpha) = &compiled.alpha {
            let alpha = self.eval_alpha(alpha)?;
            self.graphics
                .filled_circle_with_alpha(x, y, radius, color, start, end, aspect, alpha)?;
        } else {
            self.graphics
                .circle_arc(x, y, radius, color, compiled.filled, start, end, aspect)?;
        }
        if window_blocked {
            Ok(())
        } else {
            self.refresh_graphics_window_after_ensure()
        }
    }

    fn execute_compiled_fill(&mut self, compiled: &CompiledFill) -> BasicResult<()> {
        let window_blocked = self.graphics_window_blocked();
        if !window_blocked && !self.graphics_window_ready_for_program_drawing() {
            self.ensure_graphics_window()?;
        }
        match compiled {
            CompiledFill::Current { color } => {
                let color = color.as_ref().map(|expr| expr.eval(self)).transpose()?;
                self.graphics
                    .fill(self.graphics.xpos(), self.graphics.ypos(), color);
            }
            CompiledFill::Position { x, y, color } => {
                let x = x.eval(self).map_err(|e| self.with_current_line(e))?;
                let y = y.eval(self).map_err(|e| self.with_current_line(e))?;
                let color = color.as_ref().map(|expr| expr.eval(self)).transpose()?;
                self.graphics.fill(x, y, color);
            }
        }
        if window_blocked {
            Ok(())
        } else {
            self.refresh_graphics_window_after_ensure()
        }
    }

    fn execute_compiled_textured_rect(
        &mut self,
        compiled: &CompiledTexturedRect,
    ) -> BasicResult<()> {
        let window_blocked = self.graphics_window_blocked();
        if !window_blocked {
            self.ensure_graphics_window()?;
        }
        let image = self.decode_texture(&compiled.texture, false)?;
        let texture = &image.texture;
        let x0 = self.eval_texture_number(&compiled.x0)?;
        let y0 = self.eval_texture_number(&compiled.y0)?;
        let x1 = self.eval_texture_number(&compiled.x1)?;
        let y1 = self.eval_texture_number(&compiled.y1)?;
        let uv = compiled
            .uv
            .as_ref()
            .map(|(u0, v0, u1, v1)| {
                Ok((
                    self.eval_texture_number(u0)?,
                    self.eval_texture_number(v0)?,
                    self.eval_texture_number(u1)?,
                    self.eval_texture_number(v1)?,
                ))
            })
            .transpose()?;
        let transparent = compiled
            .transparent
            .as_ref()
            .map(|expr| expr.eval(self))
            .transpose()?;
        if image.is_rgba() {
            let alpha = compiled
                .alpha
                .as_ref()
                .map(|expr| self.eval_alpha(expr))
                .transpose()?
                .unwrap_or(1.0);
            self.graphics
                .rgba_rect(texture, [x0, y0, x1, y1], uv, transparent, alpha)?;
        } else if let Some(alpha) = &compiled.alpha {
            let alpha = self.eval_alpha(alpha)?;
            self.graphics.textured_rect_with_alpha(
                texture,
                x0,
                y0,
                x1,
                y1,
                uv,
                transparent,
                alpha,
            )?;
        } else {
            self.graphics.textured_rect_with_transparency(
                texture,
                x0,
                y0,
                x1,
                y1,
                uv,
                transparent,
            )?;
        }
        if window_blocked {
            Ok(())
        } else {
            self.refresh_graphics_window_after_ensure()
        }
    }

    fn eval_texture_number(&mut self, expr: &CompiledNumberExpr) -> BasicResult<f64> {
        expr.eval(self).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })
    }

    fn decode_texture(
        &mut self,
        source: &CompiledTextureSource,
        mesh: bool,
    ) -> BasicResult<CachedTexture> {
        if let Some(name) = &source.var_name {
            return self
                .string_variables
                .texture(name)
                .map_err(|e| self.with_current_line(e));
        }
        if let Some((name, args)) = crate::expr::string_array_access(&source.expr) {
            return crate::expr::with_array_indexes(self, args, |vm, indexes| {
                let mipmap = vm.graphics.filters.mipmap;
                let (cells, flat) = vm.string_array_cell(name, indexes)?;
                cells.texture(flat, mesh, mipmap)
            })
            .map_err(|e| self.with_current_line(e));
        }
        eval_compiled(self, &source.expr)
            .and_then(|value| value.into_string())
            .and_then(|text| CachedTexture::decode(&text))
            .map_err(|e| self.with_current_line(e))
    }

    fn string_array_cell(
        &mut self,
        name: &str,
        indexes: &[i32],
    ) -> BasicResult<(&mut string_array::StringArray, usize)> {
        let key = self.array_lookup_key(name);
        let normalized;
        let indexes = match self.arrays.get(key.as_ref()) {
            Some(array) if array.dims.len() != indexes.len() => {
                normalized =
                    self.normalize_array_indexes_for_key(key.as_ref(), indexes.to_vec())?;
                &normalized[..]
            }
            None => {
                let array = ArrayValue::try_new(key.as_ref(), vec![10; indexes.len()])?;
                self.arrays.insert(key.to_string(), array);
                indexes
            }
            _ => indexes,
        };
        let array = self.arrays.get_cell_mut(key.as_ref()).unwrap();
        let flat = array.flat_index(indexes)?;
        let ArrayData::Str(cells) = &mut array.data else {
            return Err(BasicError::new(ErrorCode::TypeMismatch));
        };
        Ok((cells, flat))
    }

    fn execute_string_char_assignment(
        &mut self,
        target: &str,
        source: &str,
        index: &Expr,
    ) -> BasicResult<()> {
        let start = eval_compiled_number(self, index).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })? as isize
            - 1;
        let start = start.max(0) as usize;
        let value = self.string_variables.char_at(source, start);
        if let Some(existing) = self.string_variables.get_mut(target) {
            existing.clear();
            if let Some(ch) = value {
                existing.push(ch);
            }
        } else {
            self.string_variables.insert(
                target.to_string(),
                value.map(|ch| ch.to_string()).unwrap_or_default(),
            );
        }
        Ok(())
    }

    fn execute_assignment_interpreted(&mut self, source: &str) -> BasicResult<()> {
        if let Some((targets, rhs)) = split_assignment_targets_and_rhs(source) {
            if targets
                .iter()
                .any(|target| assignment_target_is_reserved_function(target))
            {
                return Err(self.err(ErrorCode::Syntax));
            }
            let string_assignment = targets.iter().any(|lhs| assignment_target_is_string(lhs));
            let value = if string_assignment {
                self.eval_value(rhs)?
            } else {
                Value::number(self.eval_number(rhs)?)
            };
            for lhs in &targets {
                let lhs_trimmed = lhs.trim();
                if self
                    .active_function_name()
                    .is_some_and(|name| lhs_trimmed.eq_ignore_ascii_case(name))
                {
                    if matches!(value, Value::ArrayRef(_)) {
                        self.return_value_for_active_function(lhs, &value);
                        continue;
                    }
                    if is_basic_identifier(lhs_trimmed) {
                        if lhs_trimmed.ends_with('$') != matches!(value, Value::Str(_)) {
                            return Err(self.err(ErrorCode::TypeMismatch));
                        }
                        self.return_value_for_active_function(lhs, &value);
                        continue;
                    }
                }
                self.assign(lhs, value.clone())?;
                self.return_value_for_active_function(lhs, &value);
            }
            return Ok(());
        }
        let Some(pos) = find_assignment_equal(source) else {
            return Err(self.err(ErrorCode::Syntax));
        };
        let lhs = source[..pos].trim();
        if assignment_target_is_reserved_function(lhs) {
            return Err(self.err(ErrorCode::Syntax));
        }
        let rhs = source[pos + 1..].trim();
        let value = if assignment_target_is_string(lhs) {
            self.eval_value(rhs)?
        } else {
            Value::number(self.eval_number(rhs)?)
        };
        if self
            .active_function_name()
            .is_some_and(|name| lhs.eq_ignore_ascii_case(name))
        {
            if matches!(value, Value::ArrayRef(_)) || is_basic_identifier(lhs) {
                if !matches!(value, Value::ArrayRef(_))
                    && lhs.ends_with('$') != matches!(value, Value::Str(_))
                {
                    return Err(self.err(ErrorCode::TypeMismatch));
                }
                self.return_value_for_active_function(lhs, &value);
                return Ok(());
            }
        }
        self.assign(lhs, value.clone())?;
        self.return_value_for_active_function(lhs, &value);
        Ok(())
    }

    fn compiled_assignment(&mut self, source: &str) -> BasicResult<Rc<CompiledAssignment>> {
        let key = source.trim();
        if let Some(compiled) = self.assignment_cache.get(key) {
            return Ok(compiled.clone());
        }
        let compiled = Rc::new(compile_assignment_statement(key)?);
        self.assignment_cache
            .insert(key.to_string(), compiled.clone());
        Ok(compiled)
    }

    fn execute_input_to(
        &mut self,
        args: &str,
        cursor: &Cursor,
        destination: InputDestination,
    ) -> BasicResult<()> {
        if args.trim_start().starts_with('#') && destination == InputDestination::Console {
            return self.execute_file_input(args, false);
        }
        let mut body = args.trim();
        let mut prompt = String::new();
        if body.starts_with('"') {
            let Some(end) = body[1..].find('"') else {
                return Err(self.err(ErrorCode::Syntax));
            };
            prompt.push_str(&body[1..end + 1]);
            body = body[end + 2..].trim_start();
            if body.starts_with(';') {
                prompt.push_str("? ");
                body = body[1..].trim_start();
            } else if body.starts_with(',') {
                body = body[1..].trim_start();
            }
        } else {
            prompt.push_str("? ");
        }

        let line = match destination {
            InputDestination::Console => {
                self.prepare_console_io()?;
                self.write(&prompt);
                print!("{}", self.take_output());
                let _ = io::stdout().flush();
                let mut line = String::new();
                {
                    let _runtime_raw_suspend = console::suspend_runtime_raw_mode().ok();
                    if let Err(err) = io::stdin().read_line(&mut line) {
                        if err.kind() == io::ErrorKind::Interrupted {
                            return self.check_user_interrupt(cursor);
                        }
                        return Err(self
                            .err(ErrorCode::InvalidValue)
                            .with_detail(err.to_string()));
                    }
                }
                self.check_user_interrupt(cursor)?;
                line.trim_end_matches(&['\r', '\n'][..]).to_string()
            }
            InputDestination::Graphics => self.read_graphics_input_line(&prompt, cursor)?,
        };

        let values = split_top_level(&line, &[',']);
        let targets = split_arguments(body);
        if values.len() < targets.len() {
            return Err(self.err(ErrorCode::VarNumberMismatch));
        }
        for (target, raw) in targets.into_iter().zip(values.into_iter()) {
            let value = if assignment_target_is_string(&target) {
                Value::string(raw.trim_matches('"').to_string())
            } else {
                let trimmed = raw.trim();
                let number = if trimmed.is_empty() {
                    0.0
                } else {
                    trimmed
                        .parse::<f64>()
                        .map_err(|_| self.err(ErrorCode::TypeMismatch))?
                };
                Value::number(number)
            };
            self.assign(&target, value)?;
        }
        Ok(())
    }

    fn read_graphics_input_line(&mut self, prompt: &str, cursor: &Cursor) -> BasicResult<String> {
        self.ensure_graphics_window()?;
        let Some(window) = self.graphics_window.as_ref() else {
            return Err(self.err(ErrorCode::Unsupported));
        };
        #[cfg(target_os = "linux")]
        let _repeat = window.allow_key_repeats();
        #[cfg(not(target_os = "linux"))]
        let _ = window;

        self.graphics.gprint(prompt, None, None);
        let row = self.graphics.vpos();
        let columns = self.graphics.text_columns();
        let field_col = self.graphics.hpos().clamp(0, columns - 1);
        let field_width = (columns - field_col).max(1) as usize;
        self.graphics.locate(field_col, row);
        self.graphics_window_dirty = true;
        self.present_graphics_window()?;

        self.resume_graphics_presentation()?;
        if let Some(window) = self.graphics_window.as_mut() {
            window.focus();
            window.clear_transient_input();
            let _ = self.take_graphics_refocus_after_debug();
        }

        let mut editor = GraphicsLineEditor::default();
        self.render_graphics_input_field(&editor, field_col, row, field_width, true)?;

        loop {
            let event = loop {
                if let Some(event) = self
                    .graphics_window
                    .as_mut()
                    .and_then(GraphicsWindow::take_input_event)
                {
                    break event;
                }
                self.pump_graphics_window_now()?;
                self.check_user_interrupt(cursor)?;
                if self.graphics_window.is_none() {
                    return Err(self.err(ErrorCode::KeyboardInterrupt));
                }
                std::thread::sleep(Duration::from_millis(2));
            };

            if editor.apply(event) {
                self.render_graphics_input_field(&editor, field_col, row, field_width, false)?;
                self.graphics.locate(0, row + 1);
                self.graphics_window_dirty = true;
                self.present_graphics_window()?;
                if let Some(window) = self.graphics_window.as_mut() {
                    window.clear_transient_input();
                }
                return Ok(editor.into_string());
            }
            self.render_graphics_input_field(&editor, field_col, row, field_width, true)?;
        }
    }

    fn render_graphics_input_field(
        &mut self,
        editor: &GraphicsLineEditor,
        field_col: i32,
        row: i32,
        field_width: usize,
        show_cursor: bool,
    ) -> BasicResult<()> {
        let (visible, caret_col) = editor.viewport(field_width, show_cursor);
        let saved_transparent = self.graphics.text_transparent();

        self.graphics.set_text_transparent(false);
        self.graphics.locate(field_col, row);
        self.graphics.gprint(&" ".repeat(field_width), None, None);
        self.graphics.locate(field_col, row);
        self.graphics.gprint(&visible, None, None);

        if show_cursor {
            self.graphics.set_text_transparent(true);
            self.graphics.locate(field_col + caret_col as i32, row);
            self.graphics.gprint("_", None, None);
        }

        self.graphics.set_text_transparent(saved_transparent);
        self.graphics.locate(field_col + caret_col as i32, row);
        self.graphics_window_dirty = true;
        self.present_graphics_window()
    }

    fn execute_line_input(&mut self, args: &str, cursor: &Cursor) -> BasicResult<()> {
        if args.trim_start().starts_with('#') {
            return self.execute_file_input(args, true);
        }
        let mut body = args.trim();
        let mut prompt: Option<&str> = None;
        let mut prompt_question = false;
        if body.starts_with('"') {
            let Some(end) = body[1..].find('"') else {
                return Err(self.err(ErrorCode::Syntax));
            };
            prompt = Some(&body[1..end + 1]);
            body = body[end + 2..].trim_start();
            if body.starts_with(';') {
                prompt_question = true;
                body = body[1..].trim_start();
            } else if body.starts_with(',') {
                body = body[1..].trim_start();
            }
        } else {
            prompt_question = true;
        }

        let targets = split_arguments(body);
        if targets.len() != 1 || targets[0].trim().is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }
        let target = targets[0].trim();
        if !assignment_target_is_string(target) {
            return Err(self.err(ErrorCode::TypeMismatch));
        }

        self.prepare_console_io()?;
        if let Some(prompt) = prompt {
            self.write(prompt);
        }
        if prompt_question {
            self.write("? ");
        }
        print!("{}", self.take_output());
        let _ = io::stdout().flush();

        let mut line = String::new();
        {
            let _runtime_raw_suspend = console::suspend_runtime_raw_mode().ok();
            if let Err(err) = io::stdin().read_line(&mut line) {
                if err.kind() == io::ErrorKind::Interrupted {
                    return self.check_user_interrupt(cursor);
                }
                return Err(self
                    .err(ErrorCode::InvalidValue)
                    .with_detail(err.to_string()));
            }
        }
        self.check_user_interrupt(cursor)?;
        let value = line.trim_end_matches(&['\r', '\n'][..]).to_string();
        self.assign(target, Value::string(value))
    }

    fn assign(&mut self, lhs: &str, value: Value) -> BasicResult<()> {
        if let Some((canonical, display)) = assignment_identifier_case(lhs) {
            self.identifier_case.entry(canonical).or_insert(display);
        }
        let lhs = lhs.trim().to_ascii_uppercase();
        if lhs.starts_with("MID$(") && lhs.ends_with(')') {
            return self.assign_mid_string(&lhs, value);
        }
        if let Some(open) = lhs.find('(') {
            let debug_write = self.debugger().is_some();
            let close = lhs.rfind(')').ok_or_else(|| self.err(ErrorCode::Syntax))?;
            let name = lhs[..open].trim().to_string();
            let indexes = split_arguments(&lhs[open + 1..close])
                .into_iter()
                .map(|arg| self.eval_number(&arg).map(|n| n as i32))
                .collect::<BasicResult<Vec<_>>>()?;
            let key = self.array_lookup_key(&name);
            let indexes = self.normalize_array_indexes_for_key(key.as_ref(), indexes)?;
            if !self.arrays.contains_key(key.as_ref()) {
                let dims = vec![10; indexes.len()];
                let array = ArrayValue::try_new(key.as_ref(), dims)
                    .map_err(|error| self.with_current_line(error))?;
                self.arrays.insert(key.to_string(), array);
            }
            let array = self.arrays.get_cell_mut(key.as_ref()).unwrap();
            if array.is_string() != matches!(value, Value::Str(_)) {
                return Err(self.err(ErrorCode::TypeMismatch));
            }
            array.set(&indexes, value).map_err(|mut e| {
                if e.line.is_none() {
                    e.line = self.current_line;
                }
                e
            })?;
            if debug_write {
                array.remember_debug_write(&name, &indexes);
            }
            Ok(())
        } else {
            if lhs.ends_with('$') != matches!(value, Value::Str(_)) {
                return Err(self.err(ErrorCode::TypeMismatch));
            }
            match value {
                Value::Number(n) => {
                    self.numeric_variables.insert(lhs, n);
                }
                Value::Str(s) => {
                    self.string_variables.insert(lhs, s);
                }
                Value::ArrayRef(_) => return Err(self.err(ErrorCode::TypeMismatch)),
            }
            Ok(())
        }
    }

    fn assign_compiled_lvalue(&mut self, target: &CompiledLValue, value: Value) -> BasicResult<()> {
        match target {
            CompiledLValue::Scalar {
                name,
                is_string,
                numeric_slot,
            } => {
                if *is_string != matches!(value, Value::Str(_)) {
                    return Err(self.err(ErrorCode::TypeMismatch));
                }
                match value {
                    Value::Number(n) => {
                        self.numeric_variables.insert_cached(name, numeric_slot, n);
                    }
                    Value::Str(s) => {
                        if let Some(slot) = self.string_variables.get_mut(name) {
                            *slot = s;
                        } else {
                            self.string_variables.insert(name.clone(), s);
                        }
                    }
                    Value::ArrayRef(_) => return Err(self.err(ErrorCode::TypeMismatch)),
                }
                Ok(())
            }
            CompiledLValue::Array {
                name,
                indexes,
                is_string,
                array_slot,
            } => match indexes.len() {
                1 => {
                    let raw = [indexes[0].eval(self)? as i32];
                    self.assign_compiled_array_value(name, array_slot, &raw, *is_string, value)
                }
                2 => {
                    let raw = [indexes[0].eval(self)? as i32, indexes[1].eval(self)? as i32];
                    self.assign_compiled_array_value(name, array_slot, &raw, *is_string, value)
                }
                _ => {
                    let raw = indexes
                        .iter()
                        .map(|expr| expr.eval(self).map(|n| n as i32))
                        .collect::<BasicResult<Vec<_>>>()?;
                    self.assign_compiled_array_value(name, array_slot, &raw, *is_string, value)
                }
            },
        }
    }

    fn assign_compiled_array_value(
        &mut self,
        name: &str,
        array_slot: &CachedArraySlot,
        raw_indexes: &[i32],
        is_string: bool,
        value: Value,
    ) -> BasicResult<()> {
        let debug_write = self.debugger().is_some();
        let resolved = if self.array_aliases.is_empty() {
            self.arrays.resolve_cached_slot(name, array_slot)
        } else {
            self.resolve_cached_array_slot(name, array_slot)
        };
        if self
            .arrays
            .get_resolved(resolved)
            .is_some_and(|array| array.dims.len() == raw_indexes.len())
        {
            let array = self.arrays.get_resolved_mut(resolved).unwrap();
            if array.is_string() != is_string || is_string != matches!(value, Value::Str(_)) {
                return Err(self.err(ErrorCode::TypeMismatch));
            }
            let result = if raw_indexes.len() == 1 {
                array.set_direct_1d(raw_indexes[0], value)
            } else {
                array.set(raw_indexes, value)
            };
            if debug_write && result.is_ok() {
                array.remember_debug_write(name, raw_indexes);
            }
            return result.map_err(|mut e| {
                if e.line.is_none() {
                    e.line = self.current_line;
                }
                e
            });
        }
        let key = self.array_lookup_key(name);
        let indexes = self.normalize_array_indexes_for_key(key.as_ref(), raw_indexes.to_vec())?;
        if self.arrays.get_resolved(resolved).is_none() {
            let dims = vec![10; indexes.len()];
            let array = ArrayValue::try_new(key.as_ref(), dims)
                .map_err(|error| self.with_current_line(error))?;
            self.arrays.insert_resolved(resolved, array);
        }
        let array = self.arrays.get_resolved_mut(resolved).unwrap();
        if array.is_string() != is_string || is_string != matches!(value, Value::Str(_)) {
            return Err(self.err(ErrorCode::TypeMismatch));
        }
        let result = array.set(&indexes, value);
        if debug_write && result.is_ok() {
            array.remember_debug_write(name, &indexes);
        }
        result.map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })
    }

    fn assign_mid_string(&mut self, lhs: &str, value: Value) -> BasicResult<()> {
        let replacement = value.into_string()?;
        let inner = &lhs[5..lhs.len() - 1];
        let args = split_arguments(inner);
        if args.len() < 2 || args.len() > 3 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let target = args[0].trim();
        let start = self.eval_number(&args[1])? as isize;
        if start < 1 {
            return Err(self.err(ErrorCode::OutOfBounds));
        }
        let start = (start - 1) as usize;
        let count_arg = if args.len() == 3 {
            let len = self.eval_number(&args[2])? as isize;
            if len < 0 {
                return Err(self.err(ErrorCode::OutOfBounds));
            }
            Some(len as usize)
        } else {
            None
        };

        if let Some(upper_target) = simple_string_variable_name(target) {
            self.replace_mid_string_variable(&upper_target, start, count_arg, &replacement);
            return Ok(());
        }

        let original = self.get_lvalue(target)?.into_string()?;
        let mut chars: Vec<char> = original.chars().collect();
        if start >= chars.len() {
            return Ok(());
        }
        let max_count = chars.len() - start;
        let count = count_arg.unwrap_or(max_count).min(max_count);
        for (offset, ch) in replacement.chars().take(count).enumerate() {
            chars[start + offset] = ch;
        }
        self.assign(target, Value::string(chars.into_iter().collect::<String>()))
    }

    fn replace_mid_string_variable(
        &mut self,
        target: &str,
        start: usize,
        count: Option<usize>,
        replacement: &str,
    ) {
        self.string_variables
            .replace_mid(target, start, count, replacement);
    }

    fn execute_swap(&mut self, args: &str) -> BasicResult<()> {
        let parts = split_arguments(args);
        if parts.len() != 2 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let left = parts[0].trim();
        let right = parts[1].trim();
        let left_value = self.get_lvalue(left)?;
        let right_value = self.get_lvalue(right)?;
        self.assign(left, right_value)?;
        self.assign(right, left_value)?;
        Ok(())
    }

    fn get_lvalue(&mut self, target: &str) -> BasicResult<Value> {
        let target = target.trim();
        if target.is_empty() {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let upper = target.to_ascii_uppercase();
        if let Some(open) = upper.find('(') {
            if !upper.ends_with(')') {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            let name = upper[..open].trim();
            if !is_basic_identifier(name) {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            let indexes = split_arguments(&upper[open + 1..upper.len() - 1])
                .into_iter()
                .map(|arg| self.eval_number(&arg).map(|n| n as i32))
                .collect::<BasicResult<Vec<_>>>()?;
            return self.get_array_value(name, &indexes).map_err(|mut e| {
                if e.line.is_none() {
                    e.line = self.current_line;
                }
                e
            });
        }
        if !is_basic_identifier(&upper) {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        if !self.numeric_variables.contains_key(&upper)
            && !self.string_variables.contains_key(&upper)
            && self.array_exists(&upper)
        {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        self.get_variable(&upper)
    }

    fn normalize_array_indexes_for_key(
        &self,
        key: &str,
        indexes: Vec<i32>,
    ) -> BasicResult<Vec<i32>> {
        if indexes.len() == 2 {
            if let Some(array) = self.arrays.get(key) {
                if array.dims.len() == 1 {
                    if indexes[1] == self.mat_base {
                        return Ok(vec![indexes[0]]);
                    }
                    if indexes[0] == self.mat_base {
                        return Ok(vec![indexes[1]]);
                    }
                    if indexes[0] < self.mat_base && indexes[1] < self.mat_base {
                        return Ok(vec![indexes[0]]);
                    }
                }
            }
        }
        Ok(indexes)
    }

    #[inline(always)]
    fn resolve_cached_array_slot(&mut self, name: &str, slot: &CachedArraySlot) -> usize {
        if let Some(index) = self.arrays.cached_slot_index(slot) {
            return index;
        }
        let key = self
            .array_aliases
            .get(name)
            .map(String::as_str)
            .unwrap_or(name);
        self.arrays.bind_cached_slot(key, slot)
    }

    fn set_array_alias_binding(&mut self, name: &str, key: String) {
        if self.array_aliases.get(name) == Some(&key) {
            return;
        }
        self.array_aliases.insert(name.to_string(), key);
        self.arrays.invalidate_cached_slots();
    }

    fn remove_array_alias_binding(&mut self, name: &str) {
        if self.array_aliases.remove(name).is_some() {
            self.arrays.invalidate_cached_slots();
        }
    }

    fn restore_array_alias_bindings(&mut self, saved: Vec<(&str, Option<String>)>) {
        let mut changed = false;
        for (name, value) in saved {
            if let Some(value) = value {
                if self.array_aliases.get(name) != Some(&value) {
                    self.array_aliases.insert(name.to_string(), value);
                    changed = true;
                }
            } else if self.array_aliases.remove(name).is_some() {
                changed = true;
            }
        }
        if changed {
            self.arrays.invalidate_cached_slots();
        }
    }

    fn save_local_array_binding<'a>(
        &mut self,
        saved: &mut Vec<(&'a str, SavedArrayBinding)>,
        name: &'a str,
    ) {
        if saved.iter().any(|(existing, _)| *existing == name) {
            return;
        }
        saved.push((name, self.take_local_array_binding(name)));
    }

    fn take_local_array_binding(&mut self, name: &str) -> SavedArrayBinding {
        // A LOCAL name hides a binding, but existing reference parameters must
        // keep the original array, including any writes made through them.
        if self.array_aliases.values().any(|source| source == name) {
            let suffix = if name.ends_with('$') { "$" } else { "" };
            let mut storage_key = format!("{name}\0LOCAL{suffix}");
            let mut depth = 0;
            while self.arrays.contains_key(&storage_key) {
                depth += 1;
                storage_key = format!("{name}\0LOCAL:{depth}{suffix}");
            }
            if let Some(array) = self.arrays.remove(name) {
                self.arrays.insert(storage_key.clone(), array);
            }
            for source in self.array_aliases.values_mut() {
                if source == name {
                    *source = storage_key.clone();
                }
            }
            self.arrays.invalidate_cached_slots();
            SavedArrayBinding::Referenced(storage_key)
        } else {
            SavedArrayBinding::Value(self.arrays.remove(name))
        }
    }

    fn restore_array_bindings(&mut self, saved: Vec<(&str, SavedArrayBinding)>) {
        for (name, binding) in saved {
            self.restore_local_array_binding(name, binding);
        }
    }

    fn restore_local_array_binding(&mut self, name: &str, binding: SavedArrayBinding) {
        let value = match binding {
            SavedArrayBinding::Value(value) => value,
            SavedArrayBinding::Referenced(storage_key) => {
                let value = self.arrays.remove(&storage_key);
                for source in self.array_aliases.values_mut() {
                    if *source == storage_key {
                        *source = name.to_string();
                    }
                }
                self.arrays.invalidate_cached_slots();
                value
            }
        };
        if let Some(value) = value {
            set_array_binding_ref(&mut self.arrays, name, value);
        } else {
            self.arrays.remove(name);
        }
    }

    fn array_lookup_key<'a>(&self, name: &'a str) -> Cow<'a, str> {
        if self.array_aliases.is_empty() {
            return Cow::Borrowed(name);
        }
        self.array_aliases
            .get(name)
            .map(|key| Cow::Owned(key.clone()))
            .unwrap_or(Cow::Borrowed(name))
    }

    fn array_exists(&self, name: &str) -> bool {
        let key = self.array_lookup_key(name);
        self.arrays.contains_key(key.as_ref())
    }

    fn array_ref(&self, name: &str) -> Option<&ArrayValue> {
        if let Some(key) = self.array_aliases.get(name) {
            self.arrays.get(key)
        } else {
            self.arrays.get(name)
        }
    }

    #[cfg(test)]
    fn array_mut(&mut self, name: &str) -> Option<&mut ArrayValue> {
        let key = self.array_lookup_key(name);
        self.arrays.get_mut(key.as_ref())
    }

    // Keep the index buffer and loop out of recursive scalar evaluation.
    #[inline(never)]
    fn read_fast_array_nd(
        &mut self,
        name: &str,
        slot: &CachedArraySlot,
        indexes: &[FastIndexExpr],
    ) -> BasicResult<f64> {
        let mut raw = [0; MAX_FAST_ARRAY_RANK];
        for (idx, expr) in indexes.iter().enumerate() {
            raw[idx] = eval_fast_index(self, expr)?;
        }
        self.get_array_number_cached(name, slot, &raw[..indexes.len()])
    }

    #[inline(always)]
    fn read_fast_array_1d(
        &mut self,
        name: &str,
        slot: &CachedArraySlot,
        index: &FastIndexExpr,
    ) -> BasicResult<f64> {
        let index = eval_fast_index(self, index)?;
        self.get_array_number_cached_1d(name, slot, index)
    }

    #[inline(always)]
    fn get_array_number_cached_1d(
        &mut self,
        name: &str,
        slot: &CachedArraySlot,
        index: i32,
    ) -> BasicResult<f64> {
        let resolved = self.resolve_cached_array_slot(name, slot);
        if let Some(array) = self.arrays.get_resolved(resolved) {
            if array.dims.len() == 1 {
                return array.get_number_direct_1d(index);
            }
        }
        self.get_array_number_cached(name, slot, &[index])
    }

    #[inline(always)]
    fn get_array_number_cached_2d(
        &mut self,
        name: &str,
        slot: &CachedArraySlot,
        index0: i32,
        index1: i32,
    ) -> BasicResult<f64> {
        let resolved = self.resolve_cached_array_slot(name, slot);
        if let Some(array) = self.arrays.get_resolved(resolved) {
            if array.dims.len() == 2 {
                return array.get_number_direct_2d(index0, index1);
            }
        }
        self.get_array_number_cached(name, slot, &[index0, index1])
    }

    fn get_array_number_cached(
        &mut self,
        name: &str,
        slot: &CachedArraySlot,
        indexes: &[i32],
    ) -> BasicResult<f64> {
        let resolved = self.resolve_cached_array_slot(name, slot);
        if let Some(array) = self.arrays.get_resolved(resolved) {
            if array.dims.len() == indexes.len() {
                if indexes.len() == 1 {
                    return array.get_number_direct_1d(indexes[0]);
                }
                if indexes.len() == 2 {
                    return array.get_number_direct_2d(indexes[0], indexes[1]);
                }
                return array.get_number(indexes);
            }
        }
        let key = self.array_lookup_key(name);
        let indexes = self.normalize_array_indexes_for_key(key.as_ref(), indexes.to_vec())?;
        if self.arrays.get_resolved(resolved).is_none() {
            let array = ArrayValue::try_new(key.as_ref(), vec![10; indexes.len()])
                .map_err(|error| self.with_current_line(error))?;
            self.arrays.insert_resolved(resolved, array);
        }
        self.arrays
            .get_resolved(resolved)
            .unwrap()
            .get_number(&indexes)
    }

    fn execute_if(
        &mut self,
        command: &str,
        cursor: &mut Cursor,
        line_commands: &[String],
    ) -> BasicResult<()> {
        let upper = command.to_ascii_uppercase();
        let (cond, rest) = if let Some((then_pos, then_end)) = find_then_keyword(&upper) {
            (command[2..then_pos].trim(), command[then_end..].trim())
        } else if let Some(goto_pos) = find_keyword_after_if(&upper, " GOTO ") {
            (command[2..goto_pos].trim(), command[goto_pos + 1..].trim())
        } else {
            return Err(self.err(ErrorCode::Syntax));
        };
        if rest.is_empty() {
            if self.eval_number(cond)? != 0.0 {
                self.if_stack.push(Cursor {
                    line_idx: cursor.line_idx,
                    cmd_idx: cursor.cmd_idx,
                });
                return Ok(());
            }
            return self.jump_to_next_if_branch(cursor);
        }
        let (then_part, else_part) = split_else(rest);
        let selected = if self.eval_number(cond)? != 0.0 {
            then_part
        } else {
            else_part.unwrap_or("")
        };
        if selected.is_empty() {
            return Ok(());
        }
        if selected.trim().parse::<i32>().is_ok()
            || crate::labels::label_identifier(selected.trim())
        {
            let line = self.line_reference(selected.trim(), false, ErrorCode::InvalidLineNumber)?;
            return self.jump_to_line(line, cursor);
        }
        let subcommands = split_commands(selected);
        for (idx, sub) in subcommands.iter().enumerate() {
            let before = cursor.clone();
            if idx + 1 < subcommands.len() && first_word_is(sub, "GOSUB") {
                self.execute_inline_gosub(sub[5..].trim(), false)?;
                if self.end_requested || self.stopped_cursor.is_some() || self.restart_run_loop {
                    break;
                }
                continue;
            }
            self.execute_command(&sub, cursor, line_commands)?;
            if self.repeat_current_command
                || *cursor != before
                || self.end_requested
                || self.stopped_cursor.is_some()
                || self.function_return_requested
                || self.sub_return_requested
                || self.restart_run_loop
            {
                break;
            }
        }
        Ok(())
    }

    fn execute_elseif(
        &mut self,
        command: &str,
        cursor: &mut Cursor,
        line_commands: &[String],
    ) -> BasicResult<()> {
        let current = Cursor {
            line_idx: cursor.line_idx,
            cmd_idx: cursor.cmd_idx,
        };
        if self.pending_if_branch.as_ref() != Some(&current) {
            return self.skip_after_matching_end_if(cursor);
        }
        self.pending_if_branch = None;

        let upper = command.to_ascii_uppercase();
        let Some((then_pos, then_end)) = find_then_keyword(&upper) else {
            return Err(self.err(ErrorCode::Syntax));
        };
        let cond = command[6..then_pos].trim();
        let rest = command[then_end..].trim();
        if self.eval_number(cond)? == 0.0 {
            return self.jump_to_next_if_branch(cursor);
        }
        if rest.is_empty() {
            self.if_stack.push(Cursor {
                line_idx: cursor.line_idx,
                cmd_idx: cursor.cmd_idx,
            });
            return Ok(());
        }
        if rest.parse::<i32>().is_ok() || crate::labels::label_identifier(rest) {
            let line = self.line_reference(rest, false, ErrorCode::InvalidLineNumber)?;
            return self.jump_to_line(line, cursor);
        }
        let subcommands = split_commands(rest);
        for (idx, sub) in subcommands.iter().enumerate() {
            let before = cursor.clone();
            if idx + 1 < subcommands.len() && first_word_is(sub, "GOSUB") {
                self.execute_inline_gosub(sub[5..].trim(), false)?;
                if self.end_requested || self.stopped_cursor.is_some() || self.restart_run_loop {
                    break;
                }
                continue;
            }
            self.execute_command(&sub, cursor, line_commands)?;
            if self.repeat_current_command
                || *cursor != before
                || self.end_requested
                || self.stopped_cursor.is_some()
                || self.function_return_requested
                || self.sub_return_requested
                || self.restart_run_loop
            {
                break;
            }
        }
        Ok(())
    }

    fn execute_else(&mut self, cursor: &mut Cursor) -> BasicResult<()> {
        let current = Cursor {
            line_idx: cursor.line_idx,
            cmd_idx: cursor.cmd_idx,
        };
        if self.pending_if_branch.as_ref() == Some(&current) {
            self.pending_if_branch = None;
            self.if_stack.push(current);
            return Ok(());
        }
        self.skip_after_matching_end_if(cursor)
    }

    fn execute_end_if(&mut self, _cursor: &mut Cursor) -> BasicResult<()> {
        if self.if_stack.len() > self.protected_if_depth() {
            self.if_stack.pop();
            Ok(())
        } else {
            Err(self.err(ErrorCode::EndIfWithoutIf))
        }
    }

    fn jump_to_next_if_branch(&mut self, cursor: &mut Cursor) -> BasicResult<()> {
        let branch = self.find_next_if_branch(cursor)?;
        match branch.kind {
            IfBranchKind::ElseIf | IfBranchKind::Else => {
                self.pending_if_branch = Some(branch.cursor.clone());
                *cursor = branch.cursor;
            }
            IfBranchKind::EndIf => {
                *cursor = Cursor {
                    line_idx: branch.cursor.line_idx,
                    cmd_idx: branch.cursor.cmd_idx + 1,
                };
            }
        }
        Ok(())
    }

    fn skip_after_matching_end_if(&mut self, cursor: &mut Cursor) -> BasicResult<()> {
        if self.if_stack.len() <= self.protected_if_depth() {
            return Err(self.err(ErrorCode::ElseWithoutIf));
        }
        *cursor = self.find_after_matching_end_if(cursor)?;
        self.if_stack.pop();
        Ok(())
    }

    fn find_next_if_branch(&self, cursor: &Cursor) -> BasicResult<IfBranch> {
        if let Some(branch) = self.next_if_branch_cache.get(cursor) {
            return Ok(branch.clone());
        }
        let mut depth = 0i32;
        for line_idx in cursor.line_idx..self.compiled_line_cache.len() {
            let commands = &self.compiled_line_cache[line_idx];
            let start_cmd = if line_idx == cursor.line_idx {
                cursor.cmd_idx + 1
            } else {
                0
            };
            for (cmd_idx, command) in commands.iter().enumerate().skip(start_cmd) {
                match classify_cached_structure(command.as_ref()) {
                    Some(CachedStructureKind::IfStart) => depth += 1,
                    Some(CachedStructureKind::EndIf) => {
                        if depth == 0 {
                            return Ok(IfBranch {
                                cursor: Cursor { line_idx, cmd_idx },
                                kind: IfBranchKind::EndIf,
                            });
                        }
                        depth -= 1;
                    }
                    Some(CachedStructureKind::ElseIf | CachedStructureKind::Else) if depth == 0 => {
                        let kind = if matches!(
                            classify_cached_structure(command.as_ref()),
                            Some(CachedStructureKind::ElseIf)
                        ) {
                            IfBranchKind::ElseIf
                        } else {
                            IfBranchKind::Else
                        };
                        return Ok(IfBranch {
                            cursor: Cursor { line_idx, cmd_idx },
                            kind,
                        });
                    }
                    _ => {}
                }
            }
        }
        Err(self.err(ErrorCode::Syntax))
    }

    fn find_after_matching_end_if(&self, cursor: &Cursor) -> BasicResult<Cursor> {
        if let Some(target) = self.after_end_if_cache.get(cursor) {
            return Ok(target.clone());
        }
        let mut depth = 0i32;
        for line_idx in cursor.line_idx..self.compiled_line_cache.len() {
            let commands = &self.compiled_line_cache[line_idx];
            let start_cmd = if line_idx == cursor.line_idx {
                cursor.cmd_idx + 1
            } else {
                0
            };
            for (cmd_idx, command) in commands.iter().enumerate().skip(start_cmd) {
                match classify_cached_structure(command.as_ref()) {
                    Some(CachedStructureKind::IfStart) => depth += 1,
                    Some(CachedStructureKind::EndIf) => {
                        if depth == 0 {
                            return Ok(Cursor {
                                line_idx,
                                cmd_idx: cmd_idx + 1,
                            });
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
            }
        }
        Err(self.err(ErrorCode::Syntax))
    }

    fn execute_on(&mut self, command: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let body = command[2..].trim();
        let upper = body.to_ascii_uppercase();
        let (kind, pos, keyword_len) = if let Some(pos) = upper.find(" GOSUB ") {
            ("GOSUB", pos, 7)
        } else if let Some(pos) = upper.find(" GOTO ") {
            ("GOTO", pos, 6)
        } else {
            return Err(self.err(ErrorCode::Syntax));
        };

        let selector = self.eval_number(body[..pos].trim())? as i32;
        let targets = split_arguments(body[pos + keyword_len..].trim());
        if selector <= 0 || selector as usize > targets.len() {
            return Ok(());
        }

        let target = self.line_reference(
            &targets[selector as usize - 1],
            false,
            ErrorCode::InvalidLineNumber,
        )?;
        if kind == "GOSUB" {
            self.push_gosub_return(Cursor {
                line_idx: cursor.line_idx,
                cmd_idx: cursor.cmd_idx + 1,
            });
            return self.jump_to_line_checked(target, cursor, true);
        }
        self.jump_to_line_checked(target, cursor, false)
    }

    fn execute_on_mouse(&mut self, command: &str) -> BasicResult<()> {
        if self.active_module.is_some() {
            return Err(self
                .err(ErrorCode::InvalidArgument)
                .with_detail("ON MOUSE is not allowed in an imported routine."));
        }
        let body = command[2..].trim();
        let upper = body.to_ascii_uppercase();
        let Some(rest) = upper.strip_prefix("MOUSE") else {
            return Err(self.err(ErrorCode::Syntax));
        };
        let rest = rest.trim_start();
        let Some((event, tail)) = rest.split_once(' ') else {
            return Err(self.err(ErrorCode::Syntax));
        };
        if !is_mouse_event_name(event) {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let tail = tail.trim_start();
        if !tail.to_ascii_uppercase().starts_with("GOSUB ") {
            return Err(self.err(ErrorCode::Syntax));
        }
        let target_expr = command[command.len() - tail[6..].len()..].trim();
        if target_expr.is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }
        let key = CallbackId::Mouse(event.to_string());
        let (target_line, binding) = self.callback_reference(&key, target_expr)?;
        if target_line == 0 {
            self.set_callback_binding(key, None);
            self.mouse_handlers.remove(event);
            self.discard_pending_mouse_events(event);
            return Ok(());
        }
        if self.line_index(target_line).is_none() {
            return Err(self.err(ErrorCode::TargetLineNotFound));
        }
        if binding.is_some() {
            self.validate_callback_target(target_line)?;
        }
        self.set_callback_binding(key, binding);
        self.mouse_handlers.insert(event.to_string(), target_line);
        self.discard_pending_mouse_events(event);
        if self.graphics_window.is_some() && self.graphics_window_enabled {
            self.prepare_graphics_window_use_by_current_run()?;
            self.refocus_graphics_after_debug_if_needed();
        }
        Ok(())
    }

    fn discard_pending_mouse_events(&mut self, event: &str) {
        self.mouse_event_queue
            .retain(|queued| queued.name() != event);
        if self.mouse_state.event == event {
            self.mouse_event_consumed = true;
        }
        if event == "WHEEL" {
            if let Some(window) = self.graphics_window.as_mut() {
                window.discard_wheel_events();
            }
        }
    }

    fn execute_inline_gosub(&mut self, target_expr: &str, mouse_event: bool) -> BasicResult<()> {
        let line = self.line_reference(target_expr, false, ErrorCode::InvalidLineNumber)?;
        self.execute_inline_gosub_line(line, mouse_event, None)
    }

    fn execute_inline_gosub_line(
        &mut self,
        line: i32,
        mouse_event: bool,
        suspended_return: Option<(i32, usize)>,
    ) -> BasicResult<()> {
        let Some(index) = self.line_index(line) else {
            return Err(self.err(ErrorCode::TargetLineNotFound));
        };
        let target = Cursor {
            line_idx: index,
            cmd_idx: 0,
        };
        self.validate_function_jump(line, &target, true)?;
        let saved_current_line = self.current_line;
        let saved_line_plan = self.retain_current_line();
        let saved_gosub_len = self.gosub_stack.len();
        let saved_transfer_generation = self.program_transfer_generation;
        let saved_mouse_marker_len = mouse_event.then(|| {
            self.debugger_state.as_mut().and_then(|state| {
                state.debugger()?;
                let saved_len = state.mouse_isr_markers.len();
                state.mouse_isr_markers.push(saved_gosub_len);
                Some(saved_len)
            })
        });
        self.push_gosub_return(Cursor {
            line_idx: usize::MAX,
            cmd_idx: 0,
        });
        let result = self.run_from(target);
        if self.program_transfer_generation != saved_transfer_generation {
            // The old inline caller was abandoned by CHAIN. Its saved return
            // address and scopes must not replace the child's current state.
            if matches!(result, Ok(RunOutcome::End)) {
                self.end_requested = true;
            }
            result?;
            return Ok(());
        }
        let returned = self.gosub_stack.len() == saved_gosub_len;
        match (&result, suspended_return) {
            (Ok(RunOutcome::Stop), Some((return_line, return_cmd_idx))) if !returned => {
                let return_cursor = Cursor {
                    line_idx: self.merge_line_index(return_line),
                    cmd_idx: return_cmd_idx,
                };
                // The recursive Rust call cannot remain suspended across CONT.
                // Replace its sentinel with the real BASIC return address so
                // execution can unwind normally after the stopped subroutine.
                self.gosub_stack[saved_gosub_len].return_cursor = return_cursor;
                self.gosub_stack[saved_gosub_len].return_plan = saved_line_plan.clone();
            }
            (Ok(RunOutcome::End), Some(_)) if !returned => {
                // Falling off the program (or END inside the subroutine) ends
                // the whole run; it must not resume the caller's IF clause.
                self.gosub_stack.truncate(saved_gosub_len);
                self.end_requested = true;
            }
            _ => self.gosub_stack.truncate(saved_gosub_len),
        }
        if let Some(Some(saved_len)) = saved_mouse_marker_len {
            if let Some(state) = self.debugger_state.as_mut() {
                state.mouse_isr_markers.truncate(saved_len);
            }
        }
        self.current_line = saved_current_line;
        self.active_line_plan = saved_line_plan;
        result?;
        Ok(())
    }

    #[inline(never)]
    fn execute_cached_inline_sub_call(
        &mut self,
        command: &str,
        cursor: &mut Cursor,
    ) -> BasicResult<()> {
        let return_line = self.current_line.unwrap_or_default();
        let return_cmd_idx = cursor.cmd_idx + 1;
        let old_lines = self.line_numbers_cache.clone();
        let result = if first_word_is(command, "GOSUB") {
            let line =
                self.line_reference(command[5..].trim(), false, ErrorCode::InvalidLineNumber)?;
            self.execute_inline_gosub_line(line, false, Some((return_line, return_cmd_idx)))
        } else {
            self.execute_cached_inline_on_sub_call(command, cursor, return_line, return_cmd_idx)
        };
        if !Rc::ptr_eq(&old_lines, &self.line_numbers_cache) && !self.restart_run_loop {
            cursor.line_idx = self.merge_line_index(return_line);
        }
        result
    }

    #[inline(never)]
    fn execute_cached_inline_on_sub_call(
        &mut self,
        command: &str,
        cursor: &mut Cursor,
        return_line: i32,
        return_cmd_idx: usize,
    ) -> BasicResult<()> {
        if command
            .trim_start()
            .to_ascii_uppercase()
            .starts_with("ON MOUSE ")
        {
            return self.execute_command(command, cursor, &[]);
        }
        let body = command[2..].trim();
        let upper = body.to_ascii_uppercase();
        let Some(pos) = upper.find(" GOSUB ") else {
            return Err(self.err(ErrorCode::Syntax));
        };
        let selector = self.eval_number(body[..pos].trim())? as i32;
        let targets = split_arguments(body[pos + 7..].trim());
        if selector <= 0 || selector as usize > targets.len() {
            return Ok(());
        }
        let line = self.line_reference(
            &targets[selector as usize - 1],
            false,
            ErrorCode::InvalidLineNumber,
        )?;
        self.execute_inline_gosub_line(line, false, Some((return_line, return_cmd_idx)))
    }

    fn execute_on_error(&mut self, command: &str) -> BasicResult<()> {
        let tail = command[8..].trim();
        let upper = tail.to_ascii_uppercase();
        if let Some(index) = self.current_routine_error_scope() {
            if upper == "RESUME NEXT" {
                let scope = &mut self.procedural_errors.as_mut().unwrap().scopes[index];
                scope.handler_line = None;
                scope.resume_next = true;
                scope.used = true;
                self.last_error = None;
                return Ok(());
            }
            if starts_keyword(&upper, "GOTO") {
                let line =
                    self.line_reference(tail[4..].trim(), false, ErrorCode::InvalidLineNumber)?;
                if line != 0 {
                    if self.line_index(line).is_none() {
                        return Err(self.err(ErrorCode::TargetLineNotFound));
                    }
                    if !self.line_belongs_to_error_scope(line, index) {
                        return Err(self.err(ErrorCode::InvalidTargetLine));
                    }
                }
                let scope = &mut self.procedural_errors.as_mut().unwrap().scopes[index];
                scope.handler_line = (line != 0).then_some(line);
                scope.resume_next = false;
                scope.used = true;
                self.last_error = None;
                return Ok(());
            }
            return Err(self.err(ErrorCode::Syntax));
        }
        if upper == "RESUME NEXT" {
            self.root_label_handler = None;
            self.error_handler_line = None;
            self.error_resume_next = true;
            return Ok(());
        }
        if starts_keyword(&upper, "GOTO") {
            let target = tail[4..].trim();
            let line = self.line_reference(target, false, ErrorCode::InvalidLineNumber)?;
            if line == 0 {
                self.root_label_handler = None;
                self.error_handler_line = None;
                self.error_resume_next = false;
                self.last_error = None;
                return Ok(());
            }
            if self.line_index(line).is_none() {
                return Err(self.err(ErrorCode::TargetLineNotFound));
            }
            if self.function_for_line(line).is_some() || self.sub_for_line(line).is_some() {
                return Err(self.err(ErrorCode::InvalidTargetLine));
            }
            self.error_handler_line = Some(line);
            self.root_label_handler = None;
            self.error_resume_next = false;
            return Ok(());
        }
        Err(self.err(ErrorCode::Syntax))
    }

    fn execute_error(&mut self, arg: &str) -> BasicResult<()> {
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }
        let number = trimmed
            .parse::<i32>()
            .map_err(|_| self.err(ErrorCode::InvalidValue))?;
        let err = ErrorCode::from_number(number)
            .map(|code| self.err(code))
            .unwrap_or_else(|| {
                self.err(ErrorCode::InvalidValue)
                    .with_detail(format!("Error {number}"))
            });
        Err(err)
    }

    fn execute_resume(&mut self, arg: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let active_scope = self
            .routine_error_depth
            .checked_sub(1)
            .filter(|index| self.routine_error_scopes()[*index].active);
        if let Some(index) = active_scope.or_else(|| self.current_routine_error_scope()) {
            if !self.routine_error_scopes()[index].active {
                return Err(self.err(ErrorCode::HandlerError));
            }
            let Some(state) = self.routine_error_scopes()[index].error.clone() else {
                return Err(self.err(ErrorCode::HandlerError));
            };
            let arg = arg.trim();
            let target = if arg.is_empty() || arg == "0" || arg.eq_ignore_ascii_case("NEXT") {
                None
            } else {
                let line = self.line_reference(arg, false, ErrorCode::InvalidLineNumber)?;
                if self.line_index(line).is_none() {
                    return Err(self.err(ErrorCode::TargetLineNotFound));
                }
                if !self.line_belongs_to_error_scope(line, index) {
                    return Err(self.err(ErrorCode::InvalidTargetLine));
                }
                Some(line)
            };
            if let Some(flow) = self.procedural_errors.as_mut().unwrap().scopes[index]
                .flow
                .take()
            {
                self.restore_routine_error_flow(flow);
            }
            if let Some(line) = target {
                self.jump_to_line_for_resume(line, cursor)?;
            } else {
                *cursor = if arg.eq_ignore_ascii_case("NEXT") {
                    state.next
                } else {
                    state.retry
                };
                self.return_line_plan = state.plan;
            }
            let scope = &mut self.procedural_errors.as_mut().unwrap().scopes[index];
            scope.active = false;
            scope.error = None;
            self.last_error = None;
            return Ok(());
        }
        let Some(state) = self.last_error.clone().filter(|_| self.handling_error) else {
            if self.error_resume_next && !self.handling_error {
                return Err(self.err(ErrorCode::HandlerError));
            }
            return Err(BasicError::new(ErrorCode::HandlerError)
                .with_detail("Error in error handler: RESUME without ERROR."));
        };
        let arg = arg.trim();
        if let Some(flow) = self
            .procedural_errors
            .as_mut()
            .and_then(|state| state.root_flow.take())
        {
            self.restore_routine_error_flow(flow);
        }
        if arg.is_empty() || arg == "0" {
            *cursor = state.retry;
            self.return_line_plan = state.plan.clone();
        } else if arg.eq_ignore_ascii_case("NEXT") {
            *cursor = state.next;
            self.return_line_plan = state.plan.clone();
        } else {
            let line = self.line_reference(arg, false, ErrorCode::InvalidLineNumber)?;
            self.jump_to_line_for_resume(line, cursor)?;
        }
        self.handling_error = false;
        self.last_error = None;
        Ok(())
    }

    fn execute_for(&mut self, args: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let compiled = compile_for_statement(args).map_err(|e| self.with_current_line(e))?;
        self.execute_compiled_for(&compiled, cursor)
    }

    fn execute_compiled_for(
        &mut self,
        compiled: &CompiledFor,
        cursor: &mut Cursor,
    ) -> BasicResult<()> {
        let start = compiled.start.eval(self).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })?;
        let end = compiled.end.eval(self).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })?;
        let step = if let Some(step) = &compiled.step {
            step.eval(self).map_err(|mut e| {
                if e.line.is_none() {
                    e.line = self.current_line;
                }
                e
            })?
        } else {
            1.0
        };
        let var_slot =
            self.numeric_variables
                .insert_cached(&compiled.var, &compiled.var_slot, start);
        let enters = if step >= 0.0 {
            start <= end
        } else {
            start >= end
        };
        if !enters {
            *cursor = self.find_after_matching_next(cursor)?;
            return Ok(());
        }
        self.for_stack.push(ForFrame {
            var: compiled.var.clone(),
            var_slot,
            end,
            step,
            call_depth: self.loop_call_depth(),
            resume: Cursor {
                line_idx: cursor.line_idx,
                cmd_idx: cursor.cmd_idx + 1,
            },
        });
        Ok(())
    }

    fn find_after_matching_next(&self, cursor: &Cursor) -> BasicResult<Cursor> {
        if self.current_line.is_none() {
            if let Some(commands) = &self.immediate_commands {
                return find_after_immediate_loop(
                    commands,
                    cursor,
                    CachedStructureKind::For,
                    CachedStructureKind::Next,
                    ErrorCode::ForWithoutNext,
                );
            }
        }
        if let Some(target) = self.next_after_for_cache.get(cursor) {
            return Ok(target.clone());
        }
        let mut depth = 0i32;
        for line_idx in cursor.line_idx..self.compiled_line_cache.len() {
            let commands = &self.compiled_line_cache[line_idx];
            let start_cmd = if line_idx == cursor.line_idx {
                cursor.cmd_idx + 1
            } else {
                0
            };
            for (cmd_idx, command) in commands.iter().enumerate().skip(start_cmd) {
                match classify_cached_structure(command.as_ref()) {
                    Some(CachedStructureKind::For) => depth += 1,
                    Some(CachedStructureKind::Next) => {
                        if depth == 0 {
                            return Ok(Cursor {
                                line_idx,
                                cmd_idx: cmd_idx + 1,
                            });
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
            }
        }
        Err(self.err(ErrorCode::ForWithoutNext))
    }

    fn execute_next(&mut self, arg: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let requested = arg.trim().to_ascii_uppercase();
        let frame_index = if requested.is_empty() {
            self.for_stack.len().checked_sub(1)
        } else {
            self.for_stack
                .iter()
                .rposition(|frame| frame.var.as_ref() == requested)
        };
        let Some(frame_index) = frame_index else {
            return Err(self.err(ErrorCode::NextWithoutFor));
        };
        if frame_index + 1 < self.for_stack.len() {
            self.for_stack.truncate(frame_index + 1);
        }
        let Some(frame) = self.for_stack.last() else {
            return Err(self.err(ErrorCode::NextWithoutFor));
        };
        let current = self
            .numeric_variables
            .add_to_slot(frame.var_slot, frame.step);
        let keep = if frame.step >= 0.0 {
            current <= frame.end
        } else {
            current >= frame.end
        };
        if keep {
            if frame.resume == *cursor {
                self.repeat_current_command = true;
            } else {
                *cursor = frame.resume;
            }
        } else {
            self.for_stack.pop();
        }
        Ok(())
    }

    fn execute_next_cached(
        &mut self,
        requested: Option<&str>,
        cursor: &mut Cursor,
    ) -> BasicResult<()> {
        let frame_index = match requested.filter(|name| !name.is_empty()) {
            None => self.for_stack.len().checked_sub(1),
            Some(name) => self
                .for_stack
                .iter()
                .rposition(|frame| frame.var.as_ref() == name),
        };
        let Some(frame_index) = frame_index else {
            return Err(self.err(ErrorCode::NextWithoutFor));
        };
        if frame_index + 1 < self.for_stack.len() {
            self.for_stack.truncate(frame_index + 1);
        }
        let Some(frame) = self.for_stack.last() else {
            return Err(self.err(ErrorCode::NextWithoutFor));
        };
        let current = self
            .numeric_variables
            .add_to_slot(frame.var_slot, frame.step);
        let keep = if frame.step >= 0.0 {
            current <= frame.end
        } else {
            current >= frame.end
        };
        if keep {
            if frame.resume == *cursor {
                self.repeat_current_command = true;
            } else {
                *cursor = frame.resume;
            }
        } else {
            self.for_stack.pop();
        }
        Ok(())
    }

    fn loop_call_depth(&self) -> usize {
        self.gosub_stack.len() + self.active_subs.len() + self.active_functions.len()
    }

    fn execute_continue(&mut self, cursor: &mut Cursor) -> BasicResult<()> {
        let call_depth = self.loop_call_depth();
        let (for_base, while_base) = self
            .gosub_stack
            .get(self.if_gosub_base..)
            .and_then(|frames| frames.last())
            .map_or((0, 0), |frame| (frame.for_depth, frame.while_depth));
        let enclosing_loop =
            |index, resume: Cursor, find_end: fn(&Self, &Cursor) -> BasicResult<Cursor>| {
                if cursor_before(cursor, &resume) {
                    return None;
                }
                // MERGE may remove an active loop's header while retaining its frame.
                let header = resume.cmd_idx.checked_sub(1).map(|cmd_idx| Cursor {
                    line_idx: resume.line_idx,
                    cmd_idx,
                });
                let mut end = find_end(self, header.as_ref().unwrap_or(cursor)).ok()?;
                end.cmd_idx -= 1;
                cursor_before(cursor, &end).then_some((resume, end, index))
            };
        let for_loop = self
            .for_stack
            .iter()
            .enumerate()
            .skip(for_base)
            .rev()
            .filter(|(_, frame)| frame.call_depth == call_depth)
            .find_map(|(index, frame)| {
                enclosing_loop(index, frame.resume, Self::find_after_matching_next)
            });
        let while_loop = self
            .while_stack
            .iter()
            .enumerate()
            .skip(while_base)
            .rev()
            .filter(|(_, frame)| frame.call_depth == call_depth)
            .find_map(|(index, frame)| {
                enclosing_loop(index, frame.resume, Self::find_after_matching_wend)
            });
        let (target, index, is_for) = match (for_loop, while_loop) {
            (Some((for_start, _, _)), Some((while_start, target, index)))
                if cursor_after(&while_start, &for_start) =>
            {
                (target, index, false)
            }
            (Some((_, target, index)), _) => (target, index, true),
            (None, Some((_, target, index))) => (target, index, false),
            (None, None) => {
                return Err(self
                    .err(ErrorCode::InvalidArgument)
                    .with_static_detail(StaticErrorDetail::ContinueWithoutLoop));
            }
        };

        self.reconcile_if_stack_for_jump(&target)?;
        if is_for {
            self.for_stack.truncate(index + 1);
        } else {
            self.while_stack.truncate(index + 1);
        }
        *cursor = target;
        Ok(())
    }

    fn execute_exit_for(&mut self, cursor: &mut Cursor) -> BasicResult<()> {
        let Some(frame) = self.for_stack.pop() else {
            return Err(self
                .err(ErrorCode::NextWithoutFor)
                .with_static_detail(StaticErrorDetail::ExitForWithoutLoop));
        };
        let target = self.find_after_matching_next(cursor)?;
        self.for_stack
            .retain(|other| !cursor_in_exited_block(&other.resume, &frame.resume, &target));
        self.while_stack
            .retain(|other| !cursor_in_exited_block(&other.resume, &frame.resume, &target));
        self.reconcile_if_stack_for_jump(&target)?;
        *cursor = target;
        Ok(())
    }

    fn execute_while(&mut self, expr: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let compiled =
            Rc::new(compile_number_expression(expr).map_err(|e| self.with_current_line(e))?);
        self.execute_compiled_while(compiled, cursor)
    }

    fn execute_compiled_while(
        &mut self,
        expr: Rc<CompiledNumberExpr>,
        cursor: &mut Cursor,
    ) -> BasicResult<()> {
        let header = Cursor {
            line_idx: cursor.line_idx,
            cmd_idx: cursor.cmd_idx,
        };
        if expr.eval(self).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })? != 0.0
        {
            if self
                .while_stack
                .last()
                .is_some_and(|frame| frame.header == header)
            {
                return Ok(());
            }
            self.while_stack.push(WhileFrame {
                expr,
                header,
                call_depth: self.loop_call_depth(),
                resume: Cursor {
                    line_idx: cursor.line_idx,
                    cmd_idx: cursor.cmd_idx + 1,
                },
            });
        } else {
            *cursor = self.find_after_matching_wend(cursor)?;
        }
        Ok(())
    }

    fn find_after_matching_wend(&self, cursor: &Cursor) -> BasicResult<Cursor> {
        if self.current_line.is_none() {
            if let Some(commands) = &self.immediate_commands {
                return find_after_immediate_loop(
                    commands,
                    cursor,
                    CachedStructureKind::While,
                    CachedStructureKind::Wend,
                    ErrorCode::WhileWithoutWend,
                );
            }
        }
        if let Some(target) = self.wend_after_while_cache.get(cursor) {
            return Ok(target.clone());
        }
        let mut depth = 0i32;
        for line_idx in cursor.line_idx..self.compiled_line_cache.len() {
            let commands = &self.compiled_line_cache[line_idx];
            let start_cmd = if line_idx == cursor.line_idx {
                cursor.cmd_idx + 1
            } else {
                0
            };
            for (cmd_idx, command) in commands.iter().enumerate().skip(start_cmd) {
                match classify_cached_structure(command.as_ref()) {
                    Some(CachedStructureKind::While) => depth += 1,
                    Some(CachedStructureKind::Wend) => {
                        if depth == 0 {
                            return Ok(Cursor {
                                line_idx,
                                cmd_idx: cmd_idx + 1,
                            });
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
            }
        }
        Err(self.err(ErrorCode::WhileWithoutWend))
    }

    fn execute_wend(&mut self, cursor: &mut Cursor) -> BasicResult<()> {
        let Some(frame) = self.while_stack.last().cloned() else {
            return Err(self.err(ErrorCode::WendWithoutWhile));
        };
        if frame.expr.eval(self).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })? != 0.0
        {
            if frame.resume == *cursor {
                self.repeat_current_command = true;
            } else {
                *cursor = frame.resume;
            }
        } else {
            self.while_stack.pop();
        }
        Ok(())
    }

    fn execute_exit_while(&mut self, cursor: &mut Cursor) -> BasicResult<()> {
        let Some(frame) = self.while_stack.pop() else {
            return Err(self
                .err(ErrorCode::WendWithoutWhile)
                .with_static_detail(StaticErrorDetail::ExitWhileWithoutLoop));
        };
        let target = self.find_after_matching_wend(cursor)?;
        self.for_stack
            .retain(|other| !cursor_in_exited_block(&other.resume, &frame.resume, &target));
        self.while_stack
            .retain(|other| !cursor_in_exited_block(&other.resume, &frame.resume, &target));
        self.reconcile_if_stack_for_jump(&target)?;
        *cursor = target;
        Ok(())
    }

    fn execute_dim(&mut self, args: &str) -> BasicResult<()> {
        for spec in split_arguments(args) {
            if spec.trim().is_empty() {
                continue;
            }
            let open = spec.find('(').ok_or_else(|| self.err(ErrorCode::Syntax))?;
            let close = spec.rfind(')').ok_or_else(|| self.err(ErrorCode::Syntax))?;
            let raw_name = spec[..open].trim();
            if !is_basic_identifier(raw_name) {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            self.identifier_case
                .entry(raw_name.to_ascii_uppercase())
                .or_insert_with(|| raw_name.to_string());
            let name = raw_name.to_ascii_uppercase();
            let dims = split_arguments(&spec[open + 1..close])
                .into_iter()
                .map(|arg| {
                    if arg.trim().is_empty() {
                        return Err(self.err(ErrorCode::NoDimension));
                    }
                    let n = self.eval_number(&arg)?;
                    array_dimension_bound(n).map_err(|error| self.with_current_line(error))
                })
                .collect::<BasicResult<Vec<_>>>()?;
            let array =
                ArrayValue::try_new(&name, dims).map_err(|error| self.with_current_line(error))?;
            self.arrays.insert(name, array);
        }
        Ok(())
    }

    fn execute_redim(&mut self, args: &str) -> BasicResult<()> {
        for spec in split_arguments(args) {
            if spec.trim().is_empty() {
                continue;
            }
            let open = spec.find('(').ok_or_else(|| self.err(ErrorCode::Syntax))?;
            let close = spec.rfind(')').ok_or_else(|| self.err(ErrorCode::Syntax))?;
            let raw_name = spec[..open].trim();
            if !is_basic_identifier(raw_name) {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            self.identifier_case
                .entry(raw_name.to_ascii_uppercase())
                .or_insert_with(|| raw_name.to_string());
            let name = raw_name.to_ascii_uppercase();
            let key = self.array_lookup_key(&name);
            if !self.arrays.contains_key(key.as_ref()) {
                return Err(self.err(ErrorCode::Undefined));
            }
            let dims = split_arguments(&spec[open + 1..close])
                .into_iter()
                .map(|arg| {
                    if arg.trim().is_empty() {
                        return Err(self.err(ErrorCode::NoDimension));
                    }
                    let n = self.eval_number(&arg)?;
                    array_dimension_bound(n).map_err(|error| self.with_current_line(error))
                })
                .collect::<BasicResult<Vec<_>>>()?;
            if self
                .arrays
                .get(key.as_ref())
                .is_some_and(|previous| previous.dims.len() != dims.len())
            {
                return Err(self.err(ErrorCode::InvalidDimensions));
            }
            let mut next = ArrayValue::try_new(key.as_ref(), dims)
                .map_err(|error| self.with_current_line(error))?;
            if let Some(previous) = self.arrays.get(key.as_ref()) {
                if previous.is_string() == next.is_string()
                    && previous.dims.len() == next.dims.len()
                {
                    for flat in 0..previous.data_len() {
                        let indexes = previous.indexes_for_flat(flat);
                        if next.flat_index(&indexes).is_ok() {
                            let value = previous.get(&indexes)?;
                            next.set(&indexes, value)?;
                        }
                    }
                }
            }
            self.arrays.insert(key.into_owned(), next);
        }
        Ok(())
    }

    fn execute_mat(&mut self, args: &str, cursor: &Cursor) -> BasicResult<()> {
        let trimmed = args.trim();
        let upper = trimmed.to_ascii_uppercase();
        if starts_keyword(&upper, "PLOT") {
            let plot = CompiledMatPlot::compile(trimmed[4..].trim())
                .map_err(|error| self.with_current_line(error))?;
            return self.execute_mat_plot(&plot);
        }
        if starts_keyword(&upper, "BASE") {
            let value = self.eval_number(trimmed[4..].trim())? as i32;
            if value != 0 && value != 1 {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            self.mat_base = value;
            return Ok(());
        }
        if starts_keyword(&upper, "PRINT") {
            return self.execute_mat_print(trimmed[5..].trim());
        }
        if starts_keyword(&upper, "READ") {
            return self.execute_mat_read(trimmed[4..].trim());
        }
        if starts_keyword(&upper, "INPUT") {
            return self.execute_mat_input(trimmed[5..].trim(), cursor);
        }
        if find_assignment_equal(trimmed).is_some() {
            return self.execute_mat_assignment(trimmed);
        }
        Err(self.err(ErrorCode::Syntax))
    }

    fn execute_mat_read(&mut self, args: &str) -> BasicResult<()> {
        let debug_write = self.debugger().is_some();
        for target in split_arguments(args) {
            let name = target.trim().to_ascii_uppercase();
            if !is_basic_identifier(&name) {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            let key = self.array_lookup_key(&name);
            let Some(array) = self.arrays.get(key.as_ref()) else {
                return Err(self.err(ErrorCode::Undefined));
            };
            if array.dims.len() > 2 {
                return Err(self.err(ErrorCode::InvalidDimensions));
            }
            let positions = self.mat_positions(key.as_ref(), MatOrientation::Normal)?;
            for indexes in positions {
                if self.data_pointer >= self.data.len() {
                    return Err(self.err(ErrorCode::DataExhausted));
                }
                let value = self.data[self.data_pointer].clone();
                self.data_pointer += 1;
                let array = self.arrays.get_cell_mut(key.as_ref()).unwrap();
                if array.is_string() != matches!(value, Value::Str(_)) {
                    return Err(self.err(ErrorCode::TypeMismatch));
                }
                array.set(&indexes, value).map_err(|mut e| {
                    if e.line.is_none() {
                        e.line = self.current_line;
                    }
                    e
                })?;
                if debug_write {
                    array.remember_debug_write(&name, &indexes);
                }
            }
        }
        Ok(())
    }

    fn execute_mat_input(&mut self, args: &str, cursor: &Cursor) -> BasicResult<()> {
        if args.trim().is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }

        let mut entries = Vec::new();
        for target in split_arguments(args) {
            let raw_name = target.trim();
            if raw_name.is_empty() || raw_name.contains('(') || raw_name.contains(')') {
                return Err(self.err(ErrorCode::Syntax));
            }
            if !is_basic_identifier(raw_name) {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            let name = raw_name.to_ascii_uppercase();
            let key = self.array_lookup_key(&name);
            let Some(array) = self.arrays.get(key.as_ref()) else {
                return Err(self.err(ErrorCode::Undefined));
            };
            if array.dims.len() > 2 {
                return Err(self.err(ErrorCode::InvalidDimensions));
            }
            entries.push(MatInputEntry {
                positions: self.mat_positions(&key, MatOrientation::Normal)?,
                name,
                position: 0,
            });
        }

        let mut queue: VecDeque<String> = VecDeque::new();
        let mut entry_idx = 0usize;
        while entry_idx < entries.len() {
            if entries[entry_idx].position >= entries[entry_idx].positions.len() {
                entry_idx += 1;
                continue;
            }

            let name = entries[entry_idx].name.clone();
            let position = entries[entry_idx].position;
            let indexes = entries[entry_idx].positions[position].clone();
            if queue.is_empty() {
                self.prepare_console_io()?;
                self.write(&self.mat_input_prompt(&name, &indexes));
                print!("{}", self.take_output());
                let _ = io::stdout().flush();

                let mut line = String::new();
                let bytes = {
                    let _runtime_raw_suspend = console::suspend_runtime_raw_mode().ok();
                    match io::stdin().read_line(&mut line) {
                        Ok(bytes) => bytes,
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => {
                            return self.check_user_interrupt(cursor);
                        }
                        Err(err) => {
                            return Err(self
                                .err(ErrorCode::InvalidValue)
                                .with_detail(err.to_string()));
                        }
                    }
                };
                self.check_user_interrupt(cursor)?;
                if bytes == 0 {
                    println!();
                }
                let line = line.trim_end_matches(&['\r', '\n'][..]);
                let (tokens, unbalanced_quotes) = tokenize_mat_input_line(line);
                if unbalanced_quotes {
                    return Err(self.err(ErrorCode::MissingQuotes));
                }
                queue = if tokens.is_empty() {
                    VecDeque::from([String::new()])
                } else {
                    VecDeque::from(tokens)
                };
            }

            let raw_token = queue.pop_front().unwrap_or_default();
            match self.assign_mat_input_value(&name, &indexes, &raw_token) {
                Ok(()) => entries[entry_idx].position += 1,
                Err(err) => {
                    if self.error_resume_next
                        || self.error_handler_line.is_some()
                        || self
                            .routine_error_scopes()
                            .iter()
                            .any(|scope| scope.resume_next || scope.handler_line.is_some())
                    {
                        self.fill_mat_input_defaults(&entries, entry_idx, position);
                        return Err(err);
                    }
                    self.write_line(&err.display_for_basic());
                    queue.clear();
                }
            }
        }
        Ok(())
    }

    fn mat_input_prompt(&self, name: &str, indexes: &[i32]) -> String {
        let index_text = indexes
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let raw = if index_text.is_empty() {
            name.to_string()
        } else {
            format!("{name}({index_text})")
        };
        format!("{}? ", apply_identifier_case(&raw, &self.identifier_case))
    }

    fn assign_mat_input_value(
        &mut self,
        name: &str,
        indexes: &[i32],
        raw_token: &str,
    ) -> BasicResult<()> {
        let debug_write = self.debugger().is_some();
        let raw = raw_token.trim();
        let is_string = self
            .array_ref(name)
            .ok_or_else(|| self.err(ErrorCode::Undefined))?
            .is_string();
        let value = if is_string {
            if raw.is_empty() {
                Value::string("")
            } else if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
                Value::string(raw[1..raw.len() - 1].to_string())
            } else {
                return Err(self.err(ErrorCode::MissingQuotes));
            }
        } else if raw.is_empty() {
            Value::number(0.0)
        } else {
            match self.eval_value(raw)? {
                Value::Number(n) => Value::number(n),
                Value::Str(_) | Value::ArrayRef(_) => return Err(self.err(ErrorCode::TypeMismatch)),
            }
        };

        let current_line = self.current_line;
        let key = self.array_lookup_key(name);
        let Some(array) = self.arrays.get_cell_mut(key.as_ref()) else {
            return Err(self.err(ErrorCode::Undefined));
        };
        array.set(indexes, value).map_err(|mut e| {
            if e.line.is_none() {
                e.line = current_line;
            }
            e
        })?;
        if debug_write {
            array.remember_debug_write(name, indexes);
        }
        Ok(())
    }

    fn fill_mat_input_defaults(
        &mut self,
        entries: &[MatInputEntry],
        start_entry: usize,
        start_position: usize,
    ) {
        let debug_write = self.debugger().is_some();
        for (idx, entry) in entries.iter().enumerate().skip(start_entry) {
            let Some(array) = self.array_ref(&entry.name) else {
                continue;
            };
            let default = if array.is_string() {
                Value::string("")
            } else {
                Value::number(0.0)
            };
            let position = if idx == start_entry {
                start_position
            } else {
                0
            };
            let name = self.array_lookup_key(&entry.name);
            for indexes in entry.positions.iter().skip(position) {
                if let Some(array) = self.arrays.get_cell_mut(name.as_ref()) {
                    let result = array.set(indexes, default.clone());
                    if debug_write && result.is_ok() {
                        array.remember_debug_write(&entry.name, indexes);
                    }
                }
            }
        }
    }

    fn execute_mat_print(&mut self, args: &str) -> BasicResult<()> {
        let (items, has_join) = split_mat_print_items(args.trim());
        if has_join {
            return self.execute_joined_mat_print(items);
        }
        let mut modifiers = PrintModifiers {
            escape_generation: self.print_escape_generation,
            ..PrintModifiers::default()
        };
        let mut printed_any = false;
        for (raw_item, sep) in items {
            let item = raw_item.trim();
            if item.is_empty() {
                continue;
            }
            if !self.apply_mat_print_modifier(item, sep, &mut modifiers)? {
                if printed_any {
                    self.write_line("");
                }
                let (orientation, reference) =
                    parse_mat_print_item(item).map_err(|e| self.with_current_line(e))?;
                let Some(source) = self.resolve_mat_print_source(reference, orientation)? else {
                    return Ok(());
                };
                let style = modifiers
                    .color_sequence
                    .as_deref()
                    .map(|sequence| PrintStyle {
                        sequence,
                        has_background: modifiers.background.is_some(),
                        escape_generation: modifiers.escape_generation,
                    });
                self.write_mat_array(
                    &source,
                    modifiers.using_format.as_deref(),
                    sep == Some(','),
                    style,
                )?;
                printed_any = true;
            }
            if self.end_requested || self.function_return_requested || self.sub_return_requested {
                return Ok(());
            }
        }
        Ok(())
    }

    fn apply_mat_print_modifier(
        &mut self,
        item: &str,
        separator: Option<char>,
        modifiers: &mut PrintModifiers,
    ) -> BasicResult<bool> {
        // Retain MAT PRINT's existing USING syntax and mask handling.
        if starts_keyword(&item.to_ascii_uppercase(), "USING") {
            if separator != Some(';') {
                return Err(self.err(ErrorCode::Syntax));
            }
            let fmt = self.eval_value(item[5..].trim())?.into_string()?;
            modifiers.using_format = (!fmt.is_empty()).then_some(fmt);
        } else if let Some(arguments) = whole_function_argument(item, "COLOR") {
            if separator == Some('|') {
                return Err(self.err(ErrorCode::Syntax));
            }
            self.print_color_item(arguments, modifiers, PrintDestination::Console(None))?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn execute_joined_mat_print(&mut self, items: Vec<(&str, Option<char>)>) -> BasicResult<()> {
        let mut modifiers = PrintModifiers {
            escape_generation: self.print_escape_generation,
            ..PrintModifiers::default()
        };
        let mut items = items.into_iter().peekable();
        let mut group: Vec<MatPrintBlock> = Vec::new();
        let mut printed_any = false;
        while let Some((raw_item, sep)) = items.next() {
            let item = raw_item.trim();
            if item.is_empty() {
                if sep == Some('|') {
                    return Err(self.err(ErrorCode::Syntax));
                }
                continue;
            }
            if self.apply_mat_print_modifier(item, sep, &mut modifiers)? {
                if self.end_requested || self.function_return_requested || self.sub_return_requested
                {
                    return Ok(());
                }
                continue;
            }
            if item.starts_with(['"', '(']) {
                let Some(left) = group.last_mut() else {
                    return Err(self.err(ErrorCode::Syntax));
                };
                if sep != Some('|') || left.separator.is_some() {
                    return Err(self.err(ErrorCode::Syntax));
                }
                let text = self.eval_value(item)?.into_string()?;
                if self.end_requested || self.function_return_requested || self.sub_return_requested
                {
                    return Ok(());
                }
                if text.chars().any(char::is_control) {
                    return Err(self.err(ErrorCode::InvalidValue));
                }
                left.separator = Some(text);
                continue;
            }

            let (orientation, reference) =
                parse_mat_print_item(item).map_err(|error| self.with_current_line(error))?;
            let wide = sep == Some(',');
            // A comma immediately before a join still selects wide fields for this array.
            let joins_next = if sep == Some('|') {
                true
            } else if items
                .peek()
                .is_some_and(|(item, separator)| item.trim().is_empty() && *separator == Some('|'))
            {
                items.next();
                true
            } else {
                false
            };
            let standalone = group.is_empty() && !joins_next;
            if standalone && printed_any {
                self.write_line("");
            }
            let Some(source) = self.resolve_mat_print_source(reference, orientation)? else {
                return Ok(());
            };
            if standalone {
                let style = modifiers
                    .color_sequence
                    .as_deref()
                    .map(|sequence| PrintStyle {
                        sequence,
                        has_background: modifiers.background.is_some(),
                        escape_generation: modifiers.escape_generation,
                    });
                self.write_mat_array(&source, modifiers.using_format.as_deref(), wide, style)?;
                printed_any = true;
                continue;
            }

            // Format this operand now, before later modifier expressions can change it.
            let (rows, cols) = source.shape();
            if group.first().is_some_and(|left| left.rows.len() != rows) {
                return Err(self.err(ErrorCode::InvalidDimensions));
            }
            let mut block = MatPrintBlock {
                rows: Vec::with_capacity(rows),
                has_columns: cols > 0,
                wide,
                color_sequence: modifiers.color_sequence.clone(),
                has_background: modifiers.background.is_some(),
                separator: None,
            };
            for row in 0..rows {
                let text = self.format_mat_print_row(
                    &source,
                    modifiers.using_format.as_deref(),
                    wide,
                    row,
                );
                if text.chars().any(char::is_control) {
                    return Err(self.err(ErrorCode::InvalidValue));
                }
                block.rows.push(text);
            }
            group.push(block);
            if !joins_next {
                if printed_any {
                    self.write_line("");
                }
                self.write_mat_print_group(&group, modifiers.escape_generation)?;
                group.clear();
                printed_any = true;
            }
        }
        if !group.is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }
        Ok(())
    }

    fn write_mat_print_group(
        &mut self,
        blocks: &[MatPrintBlock],
        escape_generation: u64,
    ) -> BasicResult<()> {
        for row in 0..blocks[0].rows.len() {
            let mut has_previous_column = false;
            for block in blocks {
                let style = block.color_sequence.as_deref().map(|sequence| PrintStyle {
                    sequence,
                    has_background: block.has_background,
                    escape_generation,
                });
                let destination = PrintDestination::Console(style);
                if block.has_columns {
                    if has_previous_column && !block.wide {
                        self.print_write(destination, MAT_PRINT_CELL_GAP)?;
                    }
                    self.print_write(destination, &block.rows[row])?;
                    has_previous_column = true;
                }
                if let Some(separator) = block.separator.as_deref() {
                    self.print_write(PrintDestination::Console(None), separator)?;
                    has_previous_column = false;
                }
            }
            self.write_line("");
        }
        Ok(())
    }

    fn write_mat_array(
        &mut self,
        source: &MatPrintSource,
        using_format: Option<&str>,
        wide: bool,
        style: Option<PrintStyle<'_>>,
    ) -> BasicResult<()> {
        let (rows, _) = source.shape();
        for r in 0..rows {
            let row = self.format_mat_print_row(source, using_format, wide, r);
            if let Some(style) = style {
                let destination = PrintDestination::Console(Some(style));
                self.print_write(destination, &row)?;
                self.print_newline(destination)?;
            } else {
                // Keep the ordinary row writer, but observe manual escapes even
                // before COLOR or inside a function called by an outer PRINT.
                if row.chars().any(starts_terminal_escape) {
                    self.print_escape_generation = self.print_escape_generation.wrapping_add(1);
                }
                self.write_line(&row);
            }
        }
        Ok(())
    }

    fn format_mat_print_row(
        &self,
        source: &MatPrintSource,
        using_format: Option<&str>,
        wide: bool,
        row: usize,
    ) -> String {
        let array = self.arrays.get(&source.key).unwrap();
        let (_, cols) = source.shape();
        let mut text = String::new();
        for col in 0..cols {
            let offset = source.offset(row, col);
            let cell = match &array.data {
                ArrayData::Number(values) => Cow::Owned(match using_format {
                    Some(format) => format_using(values[offset], format),
                    None => format_basic_number(values[offset]),
                }),
                ArrayData::Str(values) => Cow::Borrowed(values[offset].as_str()),
            };
            if wide {
                write!(text, "{cell:>22}").expect("writing to a String cannot fail");
            } else {
                if col > 0 {
                    text.push_str(MAT_PRINT_CELL_GAP);
                }
                text.push_str(&cell);
            }
        }
        text
    }

    fn mat_positions(&self, name: &str, orientation: MatOrientation) -> BasicResult<Vec<Vec<i32>>> {
        let name = name.to_ascii_uppercase();
        let key = self.array_lookup_key(&name);
        let (rows, cols) = self.mat_shape_for_print(key.as_ref(), orientation)?;
        let mut positions = Vec::with_capacity(rows * cols);
        for r in 0..rows {
            for c in 0..cols {
                positions.push(self.mat_indexes_for_print(key.as_ref(), orientation, r, c)?);
            }
        }
        Ok(positions)
    }

    fn mat_shape_for_print(
        &self,
        name: &str,
        orientation: MatOrientation,
    ) -> BasicResult<(usize, usize)> {
        let Some(array) = self.array_ref(name) else {
            return Err(self.err(ErrorCode::Undefined));
        };
        let lower = self.mat_base.max(0) as usize;
        let count = |bound: usize| {
            if bound < lower {
                0
            } else {
                bound - lower + 1
            }
        };
        match array.dims.as_slice() {
            [n] => {
                let len = count(*n);
                if orientation == MatOrientation::Col {
                    Ok((1, len))
                } else {
                    Ok((len, 1))
                }
            }
            [r, c] => {
                let rows = count(*r);
                let cols = count(*c);
                if orientation == MatOrientation::Col {
                    Ok((cols, rows))
                } else {
                    Ok((rows, cols))
                }
            }
            _ => Err(self.err(ErrorCode::InvalidDimensions)),
        }
    }

    fn mat_indexes_for_print(
        &self,
        name: &str,
        orientation: MatOrientation,
        row: usize,
        col: usize,
    ) -> BasicResult<Vec<i32>> {
        let Some(array) = self.array_ref(name) else {
            return Err(self.err(ErrorCode::Undefined));
        };
        let lower = self.mat_base.max(0) as usize;
        match array.dims.as_slice() {
            [_] => {
                let idx = if orientation == MatOrientation::Col {
                    col
                } else {
                    row
                };
                Ok(vec![(lower + idx) as i32])
            }
            [_, _] if orientation == MatOrientation::Col => {
                Ok(vec![(lower + col) as i32, (lower + row) as i32])
            }
            [_, _] => Ok(vec![(lower + row) as i32, (lower + col) as i32]),
            _ => Err(self.err(ErrorCode::InvalidDimensions)),
        }
    }

    fn execute_mat_assignment(&mut self, statement: &str) -> BasicResult<()> {
        let Some(pos) = find_assignment_equal(statement) else {
            return Err(self.err(ErrorCode::Syntax));
        };
        if self.try_mat_subarray_copy(statement[..pos].trim(), statement[pos + 1..].trim())? {
            return Ok(());
        }
        let target = statement[..pos].trim().to_ascii_uppercase();
        let rhs = statement[pos + 1..].trim();
        if !is_basic_identifier(&target) {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let target_key = self.array_lookup_key(&target);
        let rhs_upper = rhs.to_ascii_uppercase();
        if rhs_upper == "CON" {
            return self.mat_fill_array(target_key.as_ref(), Value::number(1.0));
        }
        if rhs_upper == "ZER" {
            return self.mat_fill_array(target_key.as_ref(), Value::number(0.0));
        }
        if rhs_upper == "IDN" {
            return self.mat_identity(target_key.as_ref());
        }
        if !self.arrays.contains_key(target_key.as_ref()) {
            self.arrays.insert(
                target_key.to_string(),
                ArrayValue::new(target_key.as_ref(), vec![10]),
            );
        }

        let expression = self.parse_mat_expr(rhs)?;
        if let Some(result) = self.try_execute_named_map(&target, &expression) {
            return result;
        }
        self.execute_mat_arithmetic(&target, target_key, &expression)
    }

    fn mat_random_fill(&mut self, target: &str) -> BasicResult<()> {
        let Some(array) = self.arrays.get_mut(target) else {
            return Err(self.err(ErrorCode::Undefined));
        };
        let ArrayData::Number(values) = &mut array.data else {
            return Err(self.err(ErrorCode::TypeMismatch));
        };
        let base_one = self.mat_base == 1;
        if base_one && (array.dims.is_empty() || array.dims.contains(&0)) {
            return Ok(());
        }
        self.rng.fill_matrix(values, &array.dims, base_one);
        array.clear_debug_write();
        Ok(())
    }

    fn mat_fill_array(&mut self, target: &str, value: Value) -> BasicResult<()> {
        let Some(array) = self.arrays.get_mut(target) else {
            return Err(self.err(ErrorCode::Undefined));
        };
        array.fill(value).map_err(|mut e| {
            if e.line.is_none() {
                e.line = self.current_line;
            }
            e
        })?;
        Ok(())
    }

    fn mat_identity(&mut self, target: &str) -> BasicResult<()> {
        let Some(array) = self.arrays.get(target) else {
            return Err(self.err(ErrorCode::Undefined));
        };
        if array.is_string() {
            return Err(self.err(ErrorCode::TypeMismatch));
        }
        if array.dims.len() != 2 || array.dims[0] != array.dims[1] {
            return Err(self.err(ErrorCode::MatIdnDimension));
        }
        let dim = array.dims[0];
        let target = target.to_string();
        self.mat_fill_array(&target, Value::number(0.0))?;
        let start = self.mat_base.max(0) as usize;
        for i in start..=dim {
            let array = self.arrays.get_mut(&target).unwrap();
            array
                .set(&[i as i32, i as i32], Value::number(1.0))
                .map_err(|mut e| {
                    if e.line.is_none() {
                        e.line = self.current_line;
                    }
                    e
                })?;
        }
        Ok(())
    }

    fn eval_mat_expr(&mut self, source: &str) -> BasicResult<MatExprValue> {
        self.parse_mat_expr(source)?
            .eval(self)
            .map_err(|error| self.with_current_line(error))
    }

    fn parse_mat_expr(&self, source: &str) -> BasicResult<mat_compiled::CompiledMatExpr> {
        mat_compiled::CompiledMatExpr::parse(source).map_err(|error| self.with_current_line(error))
    }

    fn mat_unary_minus(&mut self, value: MatExprValue) -> BasicResult<MatExprValue> {
        match value {
            MatExprValue::Scalar(value) => {
                Ok(MatExprValue::Scalar(Value::number(-value.as_number()?)))
            }
            MatExprValue::Matrix(mut array) => {
                if !matches!(array.dims.len(), 1 | 2) {
                    return Err(self.err(ErrorCode::InvalidDimensions));
                }
                let ArrayData::Number(values) = &mut array.data else {
                    return Err(self.err(ErrorCode::ForbiddenExpression));
                };
                for value in values {
                    *value = -*value;
                }
                Ok(MatExprValue::Matrix(array))
            }
        }
    }

    fn mat_binary(
        &mut self,
        left: MatExprValue,
        right: MatExprValue,
        op: char,
    ) -> BasicResult<MatExprValue> {
        match (left, right) {
            (MatExprValue::Scalar(l), MatExprValue::Scalar(r)) => {
                let value = match op {
                    '+' => match (l, r) {
                        (Value::Str(a), Value::Str(b)) => Value::string(format!("{a}{b}")),
                        (Value::Number(a), Value::Number(b)) => {
                            Value::number(checked_number(a + b)?)
                        }
                        _ => return Err(self.err(ErrorCode::TypeMismatch)),
                    },
                    '-' => Value::number(checked_number(l.as_number()? - r.as_number()?)?),
                    '*' => Value::number(checked_number(l.as_number()? * r.as_number()?)?),
                    '/' => {
                        let numerator = l.as_number()?;
                        let divisor = r.as_number()?;
                        if divisor == 0.0 {
                            return Err(self.err(ErrorCode::DivisionByZero));
                        }
                        Value::number(checked_number(numerator / divisor)?)
                    }
                    '^' => Value::number(checked_number(l.as_number()?.powf(r.as_number()?))?),
                    _ => return Err(self.err(ErrorCode::Syntax)),
                };
                Ok(MatExprValue::Scalar(value))
            }
            (MatExprValue::Matrix(matrix), MatExprValue::Scalar(scalar)) => {
                if matrix.is_string() {
                    if op != '+' {
                        return Err(self.err(ErrorCode::ForbiddenExpression));
                    }
                    return self.mat_string_matrix_scalar_add(matrix, scalar, false);
                }
                self.mat_matrix_scalar(matrix, scalar.as_number()?, op, false)
            }
            (MatExprValue::Scalar(scalar), MatExprValue::Matrix(matrix)) => {
                if matrix.is_string() {
                    if op != '+' {
                        return Err(self.err(ErrorCode::ForbiddenExpression));
                    }
                    return self.mat_string_matrix_scalar_add(matrix, scalar, true);
                }
                self.mat_matrix_scalar(matrix, scalar.as_number()?, op, true)
            }
            (MatExprValue::Matrix(left), MatExprValue::Matrix(right)) => match op {
                _ if op != '+' && (left.is_string() || right.is_string()) => {
                    Err(self.err(ErrorCode::ForbiddenExpression))
                }
                '+' if left.is_string() || right.is_string() => {
                    self.mat_string_matrix_add(left, right)
                }
                '+' => self.mat_numeric_elementwise(left, right, |a, b| a + b),
                '-' => self.mat_numeric_elementwise(left, right, |a, b| a - b),
                '*' => self.mat_matrix_multiply(&left, &right),
                '/' => self.mat_divide_arrays(left, &right),
                '^' => Err(self.err(ErrorCode::ForbiddenExpression)),
                _ => Err(self.err(ErrorCode::Syntax)),
            },
        }
    }

    fn mat_string_matrix_add(
        &mut self,
        mut left: ArrayValue,
        right: ArrayValue,
    ) -> BasicResult<MatExprValue> {
        if !left.is_string() || !right.is_string() {
            return Err(self.err(ErrorCode::TypeMismatch));
        }
        self.validate_mat_elementwise_shapes(&left.dims, &right.dims)?;
        let (ArrayData::Str(left_values), ArrayData::Str(right_values)) =
            (&mut left.data, &right.data)
        else {
            unreachable!();
        };
        if left.dims == right.dims {
            for (left, right) in left_values.iter_mut().zip(right_values.iter()) {
                left.push_str(right);
            }
        } else {
            for (flat, value) in left_values.iter_mut().enumerate() {
                let right_flat = self.mat_elementwise_right_index(&left.dims, &right.dims, flat)?;
                value.push_str(&right_values[right_flat]);
            }
        }
        Ok(MatExprValue::Matrix(left))
    }

    fn mat_string_matrix_scalar_add(
        &mut self,
        matrix: ArrayValue,
        scalar: Value,
        scalar_left: bool,
    ) -> BasicResult<MatExprValue> {
        if !matches!(matrix.dims.len(), 1 | 2) {
            return Err(self.err(ErrorCode::InvalidDimensions));
        }
        let scalar = scalar.into_string()?;
        let mut out = ArrayValue::try_new("$", matrix.dims.clone())
            .map_err(|error| self.with_current_line(error))?;
        for flat in 0..matrix.data_len() {
            let indexes = matrix.indexes_for_flat(flat);
            let text = matrix.get(&indexes)?.into_string()?;
            let value = if scalar_left {
                format!("{scalar}{text}")
            } else {
                format!("{text}{scalar}")
            };
            out.set(&indexes, Value::string(value))?;
        }
        Ok(MatExprValue::Matrix(out))
    }

    fn mat_matrix_scalar(
        &mut self,
        mut matrix: ArrayValue,
        scalar: f64,
        op: char,
        scalar_left: bool,
    ) -> BasicResult<MatExprValue> {
        if !matches!(matrix.dims.len(), 1 | 2) {
            return Err(self.err(ErrorCode::InvalidDimensions));
        }
        let ArrayData::Number(values) = &mut matrix.data else {
            return Err(self.err(ErrorCode::TypeMismatch));
        };
        if op == '/' && scalar_left && self.mat_base == 1 {
            let (stride, first_column) = Self::mat_base_one_row_layout(&matrix.dims);
            for row in values.chunks_exact_mut(stride).skip(1) {
                for divisor in &mut row[first_column..] {
                    *divisor = self.mat_array_quotient(scalar, *divisor)?;
                }
            }
            return Ok(MatExprValue::Matrix(matrix));
        }
        for value in values {
            let v = *value;
            *value = match op {
                '+' => Ok(v + scalar),
                '-' if scalar_left => Ok(scalar - v),
                '-' => Ok(v - scalar),
                '*' => Ok(v * scalar),
                '/' if scalar_left => self.mat_array_quotient(scalar, v),
                '/' => {
                    if scalar == 0.0 {
                        Err(self.err(ErrorCode::DivisionByZero))
                    } else {
                        Ok(v / scalar)
                    }
                }
                '^' if scalar_left => Ok(scalar.powf(v)),
                '^' => Ok(v.powf(scalar)),
                _ => Err(self.err(ErrorCode::ForbiddenExpression)),
            }?;
        }
        Ok(MatExprValue::Matrix(matrix))
    }

    fn mat_array_quotient(&self, numerator: f64, divisor: f64) -> BasicResult<f64> {
        if divisor == 0.0 {
            return Err(self.err(ErrorCode::DivisionByZero));
        }
        Ok(numerator / divisor)
    }

    fn mat_base_one_row_layout(dims: &[usize]) -> (usize, usize) {
        // The second value is the first active column. A vector has one
        // stored value per row, so only its first row needs to be skipped.
        dims.get(1).map_or((1, 0), |bound| (bound + 1, 1))
    }

    fn mat_divide_arrays(
        &self,
        mut left: ArrayValue,
        right: &ArrayValue,
    ) -> BasicResult<MatExprValue> {
        let (ArrayData::Number(left_values), ArrayData::Number(right_values)) =
            (&mut left.data, &right.data)
        else {
            return Err(self.err(ErrorCode::ForbiddenExpression));
        };
        self.validate_mat_elementwise_shapes(&left.dims, &right.dims)?;
        let use_avx = left_values.len() >= 32 && mat_divide::avx_available();
        let divide_row = |numerators: &mut [f64], divisors: &[f64]| -> BasicResult<()> {
            if use_avx && numerators.len() >= 32 && numerators.len() == divisors.len() {
                // The numerator is a private snapshot, so a late zero leaves
                // the BASIC destination unchanged.
                return mat_divide::divide(numerators, divisors)
                    .then_some(())
                    .ok_or_else(|| self.err(ErrorCode::DivisionByZero));
            }
            for (numerator, &divisor) in numerators.iter_mut().zip(divisors) {
                *numerator = self.mat_array_quotient(*numerator, divisor)?;
            }
            Ok(())
        };
        if self.mat_base == 0 {
            divide_row(left_values, right_values)?;
        } else {
            let (left_stride, left_column) = Self::mat_base_one_row_layout(&left.dims);
            let (right_stride, right_column) = Self::mat_base_one_row_layout(&right.dims);
            // Align active rows, including a vector paired with a one-column
            // matrix. Empty active blocks produce no pairs to divide.
            let left_rows = left_values.chunks_exact_mut(left_stride).skip(1);
            let right_rows = right_values.chunks_exact(right_stride).skip(1);
            for (left_row, right_row) in left_rows.zip(right_rows) {
                divide_row(&mut left_row[left_column..], &right_row[right_column..])?;
            }
        }
        Ok(MatExprValue::Matrix(left))
    }

    fn mat_numeric_elementwise(
        &self,
        mut left: ArrayValue,
        right: ArrayValue,
        operation: impl Fn(f64, f64) -> f64,
    ) -> BasicResult<MatExprValue> {
        self.validate_mat_elementwise_shapes(&left.dims, &right.dims)?;
        let (ArrayData::Number(left_values), ArrayData::Number(right_values)) =
            (&mut left.data, &right.data)
        else {
            return Err(self.err(ErrorCode::TypeMismatch));
        };
        if left.dims == right.dims {
            for (a, b) in left_values.iter_mut().zip(right_values) {
                *a = operation(*a, *b);
            }
        } else {
            for (flat, value) in left_values.iter_mut().enumerate() {
                let right_flat = self.mat_elementwise_right_index(&left.dims, &right.dims, flat)?;
                *value = operation(*value, right_values[right_flat]);
            }
        }
        Ok(MatExprValue::Matrix(left))
    }

    fn validate_mat_elementwise_shapes(&self, left: &[usize], right: &[usize]) -> BasicResult<()> {
        if left == right {
            return if matches!(left.len(), 1 | 2) {
                Ok(())
            } else {
                Err(self.err(ErrorCode::InvalidDimensions))
            };
        }
        let shape = |dims: &[usize]| -> BasicResult<(usize, usize)> {
            let lower = self.mat_base.max(0) as usize;
            let count = |bound: usize| (bound + 1).saturating_sub(lower);
            let (rows, cols) = match dims {
                [row] => (count(*row), 1),
                [row, col] => (count(*row), count(*col)),
                _ => return Err(self.err(ErrorCode::InvalidDimensions)),
            };
            Ok(if rows == 0 || cols == 0 {
                (0, 0)
            } else {
                (rows, cols)
            })
        };
        if shape(left)? != shape(right)? {
            return Err(self.err(ErrorCode::InvalidDimensions));
        }
        Ok(())
    }

    // Elementwise results keep the left operand's rank and stored borders.
    // A vector selects the active column of a matrix; a matrix uses a vector's
    // row value for each column, matching the Python MAT indexing convention.
    fn mat_elementwise_right_index(
        &self,
        left: &[usize],
        right: &[usize],
        flat: usize,
    ) -> BasicResult<usize> {
        let (row, col) = if left.len() == 1 {
            (flat, self.mat_base.max(0) as usize)
        } else {
            (flat / (left[1] + 1), flat % (left[1] + 1))
        };
        match right {
            [bound] if row <= *bound => Ok(row),
            [row_bound, col_bound] if row <= *row_bound && col <= *col_bound => {
                Ok(row * (col_bound + 1) + col)
            }
            _ => Err(self.err(ErrorCode::InvalidDimensions)),
        }
    }

    fn mat_value_to_numeric_matrix(&self, value: MatExprValue) -> BasicResult<NumericMatrix> {
        match value {
            MatExprValue::Matrix(array) => self.owned_array_to_numeric_matrix(array),
            MatExprValue::Scalar(_) => Err(self.err(ErrorCode::ForbiddenExpression)),
        }
    }

    // MAT expression operands are already snapshots: reuse their numeric buffers
    // without mutating live arrays or changing evaluation/aliasing semantics.
    fn owned_array_to_numeric_matrix(&self, array: ArrayValue) -> BasicResult<NumericMatrix> {
        if array.is_string() {
            return Err(self.err(ErrorCode::TypeMismatch));
        }
        let lower = self.mat_base.max(0) as usize;
        let count = |bound: usize| (bound + 1).saturating_sub(lower);
        let (rows, cols, stride) = match array.dims.as_slice() {
            [n] => (count(*n), 1, 1),
            [r, c] => (count(*r), count(*c), c + 1),
            _ => return Err(self.err(ErrorCode::InvalidDimensions)),
        };
        let ArrayData::Number(mut data) = array.data else {
            unreachable!();
        };
        if lower != 0 {
            if array.dims.len() == 1 {
                data.copy_within(lower..lower + rows, 0);
            } else if cols != 0 {
                for r in 0..rows {
                    let start = (lower + r) * stride + lower;
                    data.copy_within(start..start + cols, r * cols);
                }
            }
            data.truncate(rows * cols);
        }
        Ok(NumericMatrix { rows, cols, data })
    }

    fn array_to_numeric_matrix(&self, array: &ArrayValue) -> BasicResult<NumericMatrix> {
        if array.is_string() {
            return Err(self.err(ErrorCode::TypeMismatch));
        }
        if !matches!(array.dims.len(), 1 | 2) {
            return Err(self.err(ErrorCode::InvalidDimensions));
        }
        self.owned_array_to_numeric_matrix(array.clone())
    }

    fn invert_numeric_matrix(&self, matrix: NumericMatrix) -> BasicResult<ArrayValue> {
        self.invert_numeric_matrix_with_avx(matrix, true)
    }

    fn invert_numeric_matrix_with_avx(
        &self,
        matrix: NumericMatrix,
        allow_avx: bool,
    ) -> BasicResult<ArrayValue> {
        if matrix.rows != matrix.cols {
            return Err(self.err(ErrorCode::InvalidDimensions));
        }
        let n = matrix.rows;
        let mut a = matrix.data;
        // Positive f64 bit patterns have their numeric ordering; NaN and
        // infinity follow every finite magnitude. Validate the aggregate once
        // instead of classifying and comparing floats for each input element.
        let mut largest_bits = 0_u64;
        for &value in &a {
            largest_bits = largest_bits.max(value.to_bits() & 0x7fffffffffffffff);
        }
        let largest = f64::from_bits(largest_bits);
        if !largest.is_finite() {
            return Err(self.err(ErrorCode::InvalidValue));
        }
        // Ordinary matrices retain the original Gauss-Jordan arithmetic.
        // For extreme magnitudes, a power-of-two normalization avoids overflow
        // without adding rounding to representable input values.
        let scale = if largest > 3.273390607896142e150
            || (largest != 0.0 && largest < 3.054936363499605e-151)
        {
            let bits = largest.to_bits();
            let exponent = if bits >> 52 != 0 {
                (bits >> 52) as i32 - 1023
            } else {
                63 - bits.leading_zeros() as i32 - 1074
            };
            let exponent = (-exponent).clamp(-1023, 1023);
            let scale = if exponent >= -1022 {
                f64::from_bits(((exponent + 1023) as u64) << 52)
            } else {
                f64::from_bits(1 << 51)
            };
            // Widely separated magnitudes can lose a small coefficient during
            // global scaling. Keep the original kernel in that case; its phase
            // and final checks still reject non-representable intermediates.
            if a.iter().any(|&value| (value * scale) / scale != value) {
                1.0
            } else {
                for value in &mut a {
                    *value *= scale;
                }
                scale
            }
        } else {
            1.0
        };
        let mut inv = checked_zeroed_numeric_matrix_buffer(self.mat_base, n, n)
            .map_err(|error| self.with_current_line(error))?;
        for i in 0..n {
            inv[i * n + i] = 1.0;
        }
        if allow_avx && mat_elimination::enabled(n) {
            let threads = mat_elimination::inverse_threads(&a, n);
            mat_elimination::run(threads, |workers| {
                self.eliminate_inverse(&mut a, &mut inv, n, Some(workers))
            })?;
        } else {
            self.eliminate_inverse(&mut a, &mut inv, n, None)?;
        }
        if a.iter().chain(&inv).any(|value| !value.is_finite()) {
            return Err(self.err(ErrorCode::InvalidValue));
        }
        if scale != 1.0 {
            for value in &mut inv {
                let restored = *value * scale;
                if !restored.is_finite() || (restored == 0.0 && *value != 0.0) {
                    return Err(self.err(ErrorCode::InvalidValue));
                }
                *value = restored;
            }
        }
        ArrayValue::from_numeric_matrix("", self.mat_base, n, n, inv)
            .map_err(|error| self.with_current_line(error))
    }

    fn eliminate_inverse(
        &self,
        a: &mut [f64],
        inv: &mut [f64],
        n: usize,
        mut workers: Option<&mut mat_elimination::Workers<'_>>,
    ) -> BasicResult<()> {
        for col in 0..n {
            let mut pivot = col;
            let mut pivot_abs = a[col * n + col].abs();
            for row in col + 1..n {
                let value = a[row * n + col].abs();
                if value > pivot_abs {
                    pivot = row;
                    pivot_abs = value;
                }
            }
            if pivot_abs == 0.0 || !pivot_abs.is_finite() {
                return Err(self.err(ErrorCode::InvalidValue));
            }
            if pivot != col {
                for c in 0..n {
                    a.swap(col * n + c, pivot * n + c);
                    inv.swap(col * n + c, pivot * n + c);
                }
            }
            let pivot_value = a[col * n + col];
            let pivot_inv = 1.0 / pivot_value;
            if !pivot_inv.is_finite() {
                return Err(self.err(ErrorCode::InvalidValue));
            }
            for c in 0..n {
                a[col * n + c] *= pivot_inv;
                inv[col * n + c] *= pivot_inv;
            }
            if let Some(workers) = workers.as_deref_mut() {
                workers.update(a, Some(inv), n, col);
                continue;
            }
            for row in 0..n {
                if row == col {
                    continue;
                }
                let factor = a[row * n + col];
                if factor == 0.0 {
                    continue;
                }
                for c in 0..n {
                    a[row * n + c] -= factor * a[col * n + c];
                    inv[row * n + c] -= factor * inv[col * n + c];
                }
            }
        }
        Ok(())
    }

    // This representation is used only after a product leaves the normal f64
    // range. The mantissa remains in [1,2) in magnitude, with a separate binary
    // exponent, so later factors can recover an otherwise representable result.
    fn multiply_scaled_numeric_product(product: &mut (f64, i64), value: f64) {
        let mut bits = value.to_bits();
        let mut correction = 0;
        if bits & 0x7ff0000000000000 == 0 {
            bits = (value * 4503599627370496.0).to_bits(); // 2^52, exact
            correction = -52;
        }
        let exponent = ((bits >> 52) & 0x7ff) as i64 - 1023 + correction;
        let mantissa = f64::from_bits((bits & 0x800fffffffffffff) | 0x3ff0000000000000);
        product.0 *= mantissa;
        product.1 += exponent;
        if product.0.abs() >= 2.0 {
            product.0 *= 0.5;
            product.1 += 1;
        }
    }

    fn scaled_numeric_product_value(product: (f64, i64)) -> f64 {
        if product.1 > 1023 {
            return product.0 * f64::INFINITY;
        }
        if product.1 < -1075 {
            return product.0 * 0.0;
        }
        if product.1 < -1022 {
            // First multiplication is exact and normal; only the second rounds
            // into the subnormal range, including ties at half the minimum.
            let factor = f64::from_bits(((product.1 + 1022 + 1023) as u64) << 52);
            return (product.0 * f64::MIN_POSITIVE) * factor;
        }
        product.0 * f64::from_bits(((product.1 + 1023) as u64) << 52)
    }

    fn determinant_numeric_matrix(&self, matrix: NumericMatrix) -> BasicResult<f64> {
        if matrix.rows != matrix.cols {
            return Err(self.err(ErrorCode::InvalidDimensions));
        }
        let n = matrix.rows;
        let mut a = matrix.data;
        if mat_elimination::enabled(n) {
            let threads = mat_elimination::determinant_threads(n);
            Ok(mat_elimination::run(threads, |workers| {
                Self::eliminate_determinant(&mut a, n, Some(workers))
            }))
        } else {
            Ok(Self::eliminate_determinant(&mut a, n, None))
        }
    }

    fn eliminate_determinant(
        a: &mut [f64],
        n: usize,
        mut workers: Option<&mut mat_elimination::Workers<'_>>,
    ) -> f64 {
        let mut det = 1.0;
        let mut sign = 1.0;
        let mut needs_scaled_product = false;
        for col in 0..n {
            let mut pivot = col;
            let mut pivot_abs = a[col * n + col].abs();
            for row in col + 1..n {
                let value = a[row * n + col].abs();
                if value > pivot_abs {
                    pivot = row;
                    pivot_abs = value;
                }
            }
            if pivot_abs == 0.0 {
                return 0.0;
            }
            if pivot != col {
                for c in 0..n {
                    a.swap(col * n + c, pivot * n + c);
                }
                sign = -sign;
            }
            let pivot_value = a[col * n + col];
            det *= pivot_value;
            needs_scaled_product |= !det.is_normal();
            if let Some(workers) = workers.as_deref_mut() {
                workers.update(a, None, n, col);
                continue;
            }
            for row in col + 1..n {
                let factor = a[row * n + col] / pivot_value;
                for c in col + 1..n {
                    a[row * n + c] -= factor * a[col * n + c];
                }
                a[row * n + col] = 0.0;
            }
        }
        if needs_scaled_product {
            let mut product = (1.0, 0);
            for index in 0..n {
                let pivot = a[index * n + index];
                // Preserve existing DET NaN/Inf behavior if elimination itself
                // cannot represent a pivot; this fallback fixes the product.
                if !pivot.is_finite() {
                    return det * sign;
                }
                Self::multiply_scaled_numeric_product(&mut product, pivot);
            }
            return Self::scaled_numeric_product_value(product) * sign;
        }
        det * sign
    }

    fn execute_read(&mut self, args: &str) -> BasicResult<()> {
        let targets = compile_read_targets(args).map_err(|error| self.with_current_line(error))?;
        self.execute_read_targets(&targets)
    }

    fn execute_read_targets(&mut self, targets: &[String]) -> BasicResult<()> {
        for target in targets {
            if self.data_pointer >= self.data.len() {
                return Err(self.err(ErrorCode::DataExhausted));
            }
            let value = self.data[self.data_pointer].clone();
            self.data_pointer += 1;
            self.assign(target, value)?;
        }
        Ok(())
    }

    fn execute_randomize(&mut self, arg: &str) -> BasicResult<()> {
        if arg.trim().is_empty() {
            let seed = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as u64;
            self.rng = SimpleRng::new(seed);
        } else {
            let seed = self.eval_number(arg)? as u64;
            self.rng = SimpleRng::new(seed);
        }
        Ok(())
    }

    fn execute_pause(&mut self, arg: &str, cursor: &mut Cursor) -> BasicResult<()> {
        self.prepare_debug_console_io();
        let running_program = self.run_depth > 0;
        if arg.trim().is_empty() {
            loop {
                std::thread::sleep(Duration::from_millis(2));
                self.check_user_interrupt(cursor)?;
                if running_program && self.process_timers(cursor)? {
                    break;
                }
                self.check_user_interrupt(cursor)?;
                if self.pause_user_input_ready()? {
                    break;
                }
                self.check_user_interrupt(cursor)?;
                if running_program
                    && (self.end_requested
                        || self.stopped_cursor.is_some()
                        || self.function_return_requested
                        || self.sub_return_requested)
                {
                    break;
                }
            }
            return Ok(());
        }

        let pause_cursor = *cursor;
        let ms = nonnegative_millis_arg(self.eval_number(arg)?)?;
        let deadline = match self.pause_deadline {
            Some((saved_cursor, saved_deadline)) if saved_cursor == pause_cursor => saved_deadline,
            _ => {
                let deadline = Instant::now() + Duration::from_millis(ms);
                self.pause_deadline = Some((pause_cursor, deadline));
                deadline
            }
        };
        let wait_result = (|| -> BasicResult<bool> {
            while Instant::now() < deadline {
                let now = Instant::now();
                let remaining = deadline.saturating_duration_since(now);
                std::thread::sleep(remaining.min(Duration::from_millis(2)));
                self.check_user_interrupt(cursor)?;
                if running_program && self.process_timers(cursor)? {
                    return Ok(true);
                }
                self.check_user_interrupt(cursor)?;
                if self.pause_user_input_ready()? {
                    break;
                }
                self.check_user_interrupt(cursor)?;
                if running_program
                    && (self.end_requested
                        || self.stopped_cursor.is_some()
                        || self.function_return_requested
                        || self.sub_return_requested)
                {
                    break;
                }
            }
            Ok(false)
        })();
        let interrupted_by_timer = matches!(wait_result, Ok(true));
        if !running_program || !interrupted_by_timer {
            if self
                .pause_deadline
                .is_some_and(|(saved_cursor, _)| saved_cursor == pause_cursor)
            {
                self.pause_deadline = None;
            }
        }
        wait_result.map(|_| ())
    }

    fn clear_input_buffer(&mut self) {
        console::flush_pending_input();
        self.key_queue.clear();
        if let Some(window) = self.graphics_window.as_mut() {
            window.clear_transient_input();
        }
    }

    fn pause_user_input_ready(&mut self) -> BasicResult<bool> {
        if self.pause_uses_graphics_input() {
            #[cfg(target_os = "linux")]
            let _repeat = self
                .graphics_window
                .as_ref()
                .and_then(GraphicsWindow::allow_key_repeats);
            self.resume_graphics_presentation()?;
            self.refocus_graphics_after_debug_if_needed();
            self.pump_graphics_window_now()?;
            return Ok(self
                .graphics_window
                .as_mut()
                .is_some_and(GraphicsWindow::consume_pause_key));
        }

        if !self.key_queue.is_empty() {
            self.key_queue.clear();
            return Ok(true);
        }
        self.scan_console_key_once();
        if !self.key_queue.is_empty() {
            self.key_queue.clear();
            return Ok(true);
        }
        Ok(false)
    }

    fn pause_uses_graphics_input(&self) -> bool {
        self.graphics_window.is_some()
            && self.graphics_window_enabled
            && !self.graphics_window_suppressed
            && self.current_run_uses_graphics_window()
    }

    fn execute_timer(&mut self, args: &str, repeat: bool) -> BasicResult<()> {
        let upper = args.to_ascii_uppercase();
        let Some(pos) = upper.find(" GOSUB ") else {
            return Err(self.err(ErrorCode::Syntax));
        };
        let before = args[..pos].trim();
        let target_source = args[pos + 7..].trim();
        let numeric_target = parse_line_number_literal(target_source);
        let symbolic_target = numeric_target.is_none();
        let target = if let Some(line) = numeric_target {
            line
        } else {
            self.line_reference(target_source, true, ErrorCode::InvalidLineNumber)?
        };
        let target_cursor = self
            .cursor_for_line(target)
            .ok_or_else(|| self.err(ErrorCode::TargetLineNotFound))?;
        self.validate_function_jump(target, &target_cursor, true)?;
        if symbolic_target {
            self.validate_callback_target(target)?;
        }
        let parts = split_arguments(before);
        if parts.is_empty() || parts.len() > 2 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let ticks = self.eval_number(&parts[0])?.max(0.0) as i32;
        let timer_no = if parts.len() == 2 {
            self.eval_number(&parts[1])? as i32
        } else {
            0
        };
        if !(0..=3).contains(&timer_no) {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let key = CallbackId::Timer(timer_no);
        let binding = symbolic_target.then(|| SymbolicCallback {
            name: target_source.to_string(),
            line: target,
            generation: self.label_generation,
        });
        self.set_callback_binding(key, binding);
        let interval = Duration::from_millis((ticks as u64).saturating_mul(20));
        self.timers.retain(|timer| timer.number != timer_no);
        self.timers.push(BasicTimer {
            number: timer_no,
            interval,
            next_fire: Instant::now() + interval,
            target,
            repeat,
            active: true,
        });
        Ok(())
    }

    fn execute_cancel(&mut self, args: &str) -> BasicResult<()> {
        let parts = split_arguments(args);
        if parts.len() != 1 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let timer_no = self.eval_number(&parts[0])? as i32;
        if !(0..=3).contains(&timer_no) {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        self.timers.retain(|timer| timer.number != timer_no);
        self.set_callback_binding(CallbackId::Timer(timer_no), None);
        Ok(())
    }

    fn process_timers(&mut self, cursor: &mut Cursor) -> BasicResult<bool> {
        self.audio.tick();
        if self.run_depth == 0 || self.active_module.is_some() {
            return Ok(false);
        }
        if !self.interrupts_enabled {
            return Ok(false);
        }
        if self.timers.is_empty() {
            return self.process_sound_events(cursor);
        }
        let now = Instant::now();
        let Some(index) = self
            .timers
            .iter()
            .enumerate()
            .filter(|(_, timer)| {
                timer.active
                    && now >= timer.next_fire
                    && timer.number > self.current_interrupt_priority
            })
            .max_by_key(|(_, timer)| timer.number)
            .map(|(index, _)| index)
        else {
            return self.process_sound_events(cursor);
        };
        let priority = self.timers[index].number;
        let target =
            self.callback_target(&CallbackId::Timer(priority), self.timers[index].target)?;
        if self.timers[index].repeat {
            if self.timers[index].interval.is_zero() {
                self.timers[index].next_fire = now + Duration::from_micros(100);
            } else {
                let mut next = self.timers[index].next_fire + self.timers[index].interval;
                while next <= now {
                    next += self.timers[index].interval;
                }
                self.timers[index].next_fire = next;
            }
        } else {
            self.timers[index].active = false;
        }
        let Some(target_cursor) = self.cursor_for_line(target) else {
            return Err(self.err(ErrorCode::TargetLineNotFound));
        };
        self.validate_function_jump(target, &target_cursor, true)?;
        let base_depth = self.gosub_stack.len();
        self.timer_isr_stack.push(TimerInterruptState {
            priority: self.current_interrupt_priority,
            interrupts_enabled: self.interrupts_enabled,
        });
        self.current_interrupt_priority = priority;
        self.push_gosub_return(*cursor);
        self.timer_isr_markers.push(base_depth);
        *cursor = target_cursor;
        Ok(true)
    }

    fn remain_value(&self, timer_no: i32) -> BasicResult<f64> {
        if !(0..=3).contains(&timer_no) {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let Some(timer) = self
            .timers
            .iter()
            .find(|timer| timer.active && timer.number == timer_no)
        else {
            return Ok(0.0);
        };
        let remaining = timer.next_fire.saturating_duration_since(Instant::now());
        Ok((remaining.as_secs_f64() / 0.02).ceil())
    }

    fn clear_sub_catalog(&mut self) {
        self.subs.clear();
        self.sub_runtime.sub_catalog_id = NEXT_SUB_CATALOG_ID.fetch_add(1, Ordering::Relaxed);
    }

    fn ensure_routine_catalog(&mut self) -> BasicResult<()> {
        if self.routines_prepared {
            return Ok(());
        }
        if self.command_cache.is_empty() && !self.program.is_empty() {
            self.rebuild_command_cache();
        }
        self.functions = self.immediate_functions.clone();
        self.single_line_function_cache.clear();
        self.clear_sub_catalog();
        self.fn_line_owner.clear();
        self.sub_line_owner.clear();
        self.routine_definition_skips.clear();
        let saved_line = self.current_line;
        let result = self
            .collect_program_routines()
            .and_then(|imports| {
                self.prepare_line_labels()?;
                self.prepare_imports(imports)
            })
            .map_err(|error| self.with_current_line(error));
        self.current_line = saved_line;
        if result.is_err() {
            // A failed preflight must not leave a partially usable catalog.
            self.functions = self.immediate_functions.clone();
            self.clear_sub_catalog();
            self.fn_line_owner.clear();
            self.sub_line_owner.clear();
            self.routine_definition_skips.clear();
            self.imported_modules.clear();
        } else {
            self.routines_prepared = true;
        }
        result
    }

    fn label_scope(&self, line: i32) -> String {
        if let Some(name) = self.function_for_line(line) {
            format!("FN {name}")
        } else if let Some(name) = self.sub_for_line(line) {
            format!("SUB {name}")
        } else {
            "root".to_string()
        }
    }

    fn write_trace_line(&mut self, line: i32) {
        let source = self
            .active_line_plan
            .as_ref()
            .map(|plan| plan.source.as_ref())
            .unwrap_or_else(|| self.program.get(line).unwrap_or(""));
        let text = if let Some(label) = crate::labels::label_definition(source) {
            console::trace_label_text(self.ansi_output, line, label)
        } else {
            console::trace_text(self.ansi_output, line)
        };
        self.write(&text);
    }

    fn symbolic_command(&self, source: &str, inline_sub_call: bool) -> Option<CachedCommand> {
        // Transfers load another catalog, and prompt tools resolve their operands
        // only when invoked. Keep this wrapper on actual runtime destinations.
        if !matches!(
            source
                .split_whitespace()
                .next()?
                .to_ascii_uppercase()
                .as_str(),
            "GOTO" | "GOSUB" | "RESUME" | "ON" | "AFTER" | "EVERY"
        ) {
            return None;
        }
        if !crate::labels::target_ranges(source)
            .iter()
            .any(|range| crate::labels::label_identifier(&source[range.clone()]))
        {
            return None;
        }
        Some(CachedCommand::Symbolic(Rc::new(SymbolicCommand {
            source: Rc::from(crate::labels::normalize_control_source(source)),
            line: self.compiling_line.or(self.current_line).unwrap_or(0),
            inline_sub_call,
            bound: RefCell::new(None),
        })))
    }

    fn bind_symbolic_command(
        &mut self,
        symbolic: &SymbolicCommand,
    ) -> BasicResult<Rc<CachedCommand>> {
        if let Some((generation, _, command)) = symbolic.bound.borrow().as_ref() {
            if *generation == self.label_generation {
                return Ok(command.clone());
            }
        }
        // Retained tails keep the lexical scope from their initial preparation,
        // even when MERGE deletes or replaces their original numbered line.
        let scope = if crate::labels::global_target(&symbolic.source) {
            "root".to_string()
        } else {
            symbolic
                .bound
                .borrow()
                .as_ref()
                .map(|(_, scope, _)| scope.clone())
                .unwrap_or_else(|| self.label_scope(symbolic.line))
        };
        let callback = crate::labels::global_target(&symbolic.source);
        let mut resolved = symbolic.source.to_string();
        for range in crate::labels::target_ranges(&symbolic.source)
            .into_iter()
            .rev()
        {
            let name = &symbolic.source[range.clone()];
            if !crate::labels::label_identifier(name) {
                continue;
            }
            let Some(&line) = self
                .line_labels
                .get(&(scope.clone(), name.to_ascii_uppercase()))
            else {
                return Err(BasicError::new(ErrorCode::TargetLineNotFound)
                    .with_detail(format!("Undefined label '{name}' in scope {scope}"))
                    .at_line(symbolic.line));
            };
            if callback {
                // The callback retains the name, not just this registration's
                // number, so an armed handler can rebind after MERGE/RENUM.
                self.validate_callback_target(line)?;
                continue;
            }
            resolved.replace_range(range, &line.to_string());
        }
        let command = Rc::new(if symbolic.inline_sub_call {
            CachedCommand::InlineSubCall(Rc::from(resolved))
        } else if resolved == symbolic.source.as_ref() {
            CachedCommand::Raw(Rc::from(resolved))
        } else {
            self.compile_cached_command(&resolved)
        });
        *symbolic.bound.borrow_mut() = Some((self.label_generation, scope, command.clone()));
        Ok(command)
    }

    fn prepare_line_labels(&mut self) -> BasicResult<()> {
        self.line_labels.clear();
        for &line in self.line_numbers_cache.iter() {
            let code = self.program.get(line).unwrap_or("");
            if let Some(name) = crate::labels::label_definition(code) {
                let scope = self.label_scope(line);
                let key = (scope.clone(), name.to_ascii_uppercase());
                if let Some(previous) = self.line_labels.insert(key, line) {
                    return Err(BasicError::new(ErrorCode::Syntax)
                        .with_detail(format!("Duplicate label '{name}' in scope {scope} (first declared at line {previous})"))
                        .at_line(line));
                }
            } else if let Some((prefix, _)) = code.trim().split_once(':') {
                let candidate = prefix.trim();
                let first = candidate
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_uppercase();
                // A colon after a command keeps its existing meaning. A bare
                // attempted declaration, including malformed names and reserved
                // functions such as SIN, must fail before program side effects.
                if !candidate.is_empty()
                    && !language::is_keyword(&first)
                    && !candidate.contains('=')
                    && !candidate.starts_with(['\'', '"', '?'])
                {
                    let scope = self.label_scope(line);
                    return Err(BasicError::new(ErrorCode::Syntax)
                        .with_detail(format!(
                            "Invalid label declaration '{candidate}' in scope {scope}"
                        ))
                        .at_line(line));
                }
            }
        }
        let commands = self.compiled_line_cache.clone();
        for line in commands.iter() {
            for command in line.iter() {
                if let CachedCommand::Symbolic(symbolic) = command.as_ref() {
                    self.bind_symbolic_command(symbolic)?;
                }
            }
        }
        Ok(())
    }

    fn collect_program_routines(&mut self) -> BasicResult<Vec<ImportDeclaration>> {
        let lines = self.line_numbers_cache.clone();
        let compiled_lines = self.compiled_line_cache.clone();
        let mut imports = Vec::new();
        let mut aliases = HashSet::new();
        let mut if_depth = 0usize;
        let mut for_names: Vec<String> = Vec::new();
        let mut while_depth = 0usize;
        let mut cursor = Cursor {
            line_idx: 0,
            cmd_idx: 0,
        };
        while cursor.line_idx < lines.len() {
            let line = lines[cursor.line_idx];
            self.current_line = Some(line);
            let commands = &compiled_lines[cursor.line_idx];
            if cursor.cmd_idx >= commands.len() {
                cursor.line_idx += 1;
                cursor.cmd_idx = 0;
                continue;
            }
            if cursor.cmd_idx == 0 {
                for source in self.command_cache.get(&line).into_iter().flatten() {
                    reject_conditional_routine_definitions(
                        source,
                        ErrorCode::RoutineDefinitionNotAtTopLevel,
                    )
                    .map_err(|error| error.at_line(line))?;
                    if import_argument(source).is_none() && imports::contains_import(source) {
                        return Err(self
                            .err(ErrorCode::Syntax)
                            .with_detail("IMPORT must be a standalone top-level declaration."));
                    }
                }
            }
            let command = commands[cursor.cmd_idx].as_ref();
            if let CachedCommand::Raw(source) = command {
                if let Some(argument) = import_argument(source) {
                    if self.active_module.is_some()
                        || if_depth > 0
                        || !for_names.is_empty()
                        || while_depth > 0
                        || commands.len() != 1
                    {
                        return Err(self.err(ErrorCode::Syntax).with_detail(
                            "IMPORT must be a standalone declaration in the main program.",
                        ));
                    }
                    let import = ImportDeclaration::parse(line, argument)?;
                    if !aliases.insert(import.alias.clone()) {
                        return Err(self
                            .err(ErrorCode::Syntax)
                            .with_detail(format!("Duplicate IMPORT alias '{}'.", import.alias)));
                    }
                    imports.push(import);
                    cursor.cmd_idx += 1;
                    continue;
                }
                if first_word_is(source, "DEF") {
                    if if_depth > 0 || !for_names.is_empty() || while_depth > 0 {
                        return Err(self.err(ErrorCode::RoutineDefinitionNotAtTopLevel));
                    }
                    let definition = cursor;
                    self.register_routine_definition(source, &mut cursor)?;
                    if cursor == definition {
                        cursor = self.cursor_after_cached_command(Cursor {
                            line_idx: cursor.line_idx,
                            cmd_idx: cursor.cmd_idx + 1,
                        });
                    } else {
                        let end = if cursor.cmd_idx == 0 {
                            cursor.line_idx - 1
                        } else {
                            cursor.line_idx
                        };
                        for &body_line in &lines[definition.line_idx..=end] {
                            if self
                                .command_cache
                                .get(&body_line)
                                .into_iter()
                                .flatten()
                                .any(|command| imports::contains_import(command))
                            {
                                return Err(BasicError::new(ErrorCode::Syntax)
                                    .with_detail("IMPORT cannot appear inside a routine.")
                                    .at_line(body_line));
                            }
                        }
                        let nested_error = if source.to_ascii_uppercase().starts_with("DEF SUB") {
                            ErrorCode::SubroutineForbidden
                        } else {
                            ErrorCode::FunctionForbidden
                        };
                        for trailing in &commands[definition.cmd_idx + 1..] {
                            if let CachedCommand::Raw(source) = trailing.as_ref() {
                                if first_word_is(source, "DEF") {
                                    return Err(self.err(nested_error));
                                }
                                reject_conditional_routine_definitions(source, nested_error)
                                    .map_err(|error| error.at_line(line))?;
                            }
                        }
                        for body_idx in definition.line_idx + 1..cursor.line_idx {
                            let body_line = lines[body_idx];
                            for body_command in
                                self.command_cache.get(&body_line).into_iter().flatten()
                            {
                                if first_word_is(body_command, "DEF") {
                                    return Err(BasicError::new(nested_error).at_line(body_line));
                                }
                                reject_conditional_routine_definitions(body_command, nested_error)
                                    .map_err(|error| error.at_line(body_line))?;
                            }
                        }
                    }
                    self.routine_definition_skips.insert(definition, cursor);
                    continue;
                }
            }
            if self.active_module.is_some()
                && !self
                    .command_cache
                    .get(&line)
                    .and_then(|commands| commands.get(cursor.cmd_idx))
                    .is_some_and(|source| first_word_is(source, "REM"))
            {
                return Err(self.err(ErrorCode::Syntax).with_detail(
                    "A library may contain only comments and routine definitions at top level.",
                ));
            }
            match classify_cached_structure(command) {
                Some(CachedStructureKind::IfStart) => if_depth += 1,
                Some(CachedStructureKind::EndIf) => if_depth = if_depth.saturating_sub(1),
                Some(CachedStructureKind::For) => {
                    let name = match command {
                        CachedCommand::For(header) => header.var.to_string(),
                        CachedCommand::Raw(source) => source[3..]
                            .split('=')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_ascii_uppercase(),
                        _ => unreachable!(),
                    };
                    for_names.push(name);
                }
                Some(CachedStructureKind::Next) => {
                    let requested = match command {
                        CachedCommand::Next(name) => name.as_deref().unwrap_or(""),
                        CachedCommand::Raw(source) => &source[4..],
                        _ => unreachable!(),
                    };
                    for name in requested.split(',') {
                        let name = name.trim();
                        if name.is_empty() {
                            for_names.pop();
                        } else if let Some(index) = for_names
                            .iter()
                            .rposition(|open| open.eq_ignore_ascii_case(name))
                        {
                            // NEXT naming an outer loop discards inner frames.
                            for_names.truncate(index);
                        }
                    }
                }
                Some(CachedStructureKind::While) => while_depth += 1,
                Some(CachedStructureKind::Wend) => while_depth = while_depth.saturating_sub(1),
                _ => {}
            }
            cursor.cmd_idx += 1;
        }
        Ok(imports)
    }

    fn execute_def(&mut self, command: &str, cursor: &mut Cursor) -> BasicResult<()> {
        if self.current_line.is_some() {
            if let Some(after) = self.routine_definition_skips.get(cursor) {
                *cursor = *after;
                return Ok(());
            }
            return Err(self.err(ErrorCode::RoutineDefinitionNotAtTopLevel));
        }
        // Direct mode supports only single-line functions. Program declarations
        // have already been collected, so the same uniqueness rule applies.
        if !command.to_ascii_uppercase().starts_with("DEF FN") || !command.contains('=') {
            return Err(self.err(ErrorCode::NonImmediateCommand));
        }
        self.register_routine_definition(command, cursor)?;
        let rest = &command.trim()[4..];
        let (name, _) = parse_function_header(rest.split('=').next().unwrap_or("").trim())?;
        self.immediate_functions
            .insert(name.clone(), self.functions[&name].clone());
        Ok(())
    }

    fn register_routine_definition(
        &mut self,
        command: &str,
        cursor: &mut Cursor,
    ) -> BasicResult<()> {
        let text = command.trim();
        let upper = text.to_ascii_uppercase();
        if upper.starts_with("DEF SUB") {
            return self.execute_def_sub(text, cursor);
        }
        if !upper.starts_with("DEF FN") {
            return Err(self.err(ErrorCode::Syntax));
        }
        let rest = &text[4..];
        let (header, expr) = if let Some(eq) = rest.find('=') {
            (rest[..eq].trim(), Some(rest[eq + 1..].trim().to_string()))
        } else {
            (rest.trim(), None)
        };
        let (name, params) = parse_function_header(header)?;
        if self.functions.contains_key(&name) {
            return Err(self.err(ErrorCode::DuplicateRoutineDefinition));
        }
        if let Some(expr) = expr {
            self.detach_multiline_function(&name);
            self.single_line_function_cache.remove(name.as_str());
            let fn_name = Rc::<str>::from(name.as_str());
            self.functions.insert(
                name,
                UserFunction::Single {
                    name: fn_name,
                    params: Rc::from(params.into_boxed_slice()),
                    expr,
                },
            );
            return Ok(());
        }
        let end = self.find_matching_routine_end(cursor, "FNEND", ErrorCode::FnEndWithoutDef)?;
        let start = Cursor {
            line_idx: cursor.line_idx + 1,
            cmd_idx: 0,
        };
        let local_specs =
            self.collect_leading_local_specs(start.line_idx, end.line_idx, "FNEND")?;
        self.validate_local_specs(&name, &params, &local_specs)?;
        self.detach_multiline_function(&name);
        for &line in &self.line_numbers_cache[start.line_idx..=end.line_idx] {
            self.fn_line_owner.insert(line, name.clone());
        }
        let fn_name = Rc::<str>::from(name.as_str());
        let uses_error_handling = self.routine_uses_error_handling(start, end);
        self.single_line_function_cache.remove(name.as_str());
        self.functions.insert(
            name,
            UserFunction::Multi {
                name: fn_name,
                params: Rc::from(params.into_boxed_slice()),
                local_specs: Rc::from(local_specs.into_boxed_slice()),
                start,
                end: end.clone(),
                uses_error_handling,
            },
        );
        *cursor = self.cursor_after_cached_command(Cursor {
            line_idx: end.line_idx,
            cmd_idx: end.cmd_idx + 1,
        });
        Ok(())
    }

    fn execute_def_sub(&mut self, command: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let header = command[7..].trim();
        let (name, params) = parse_sub_header(header)?;
        if self.subs.contains_key(&name) {
            return Err(self.err(ErrorCode::DuplicateRoutineDefinition));
        }
        let end = self.find_matching_routine_end(cursor, "SUBEND", ErrorCode::SubEndWithoutDef)?;
        let start = Cursor {
            line_idx: cursor.line_idx + 1,
            cmd_idx: 0,
        };
        let local_specs =
            self.collect_leading_local_specs(start.line_idx, end.line_idx, "SUBEND")?;
        self.validate_local_specs(&name, &params, &local_specs)?;
        self.detach_multiline_sub(&name);
        for &line in &self.line_numbers_cache[start.line_idx..=end.line_idx] {
            self.sub_line_owner.insert(line, name.clone());
        }
        let sub_name = Rc::<str>::from(name.as_str());
        let uses_error_handling = self.routine_uses_error_handling(start, end);
        self.subs.insert(
            name,
            Rc::new(UserSub {
                name: sub_name,
                binding_plan: SubBindingPlan::new(&params, &local_specs),
                params,
                start,
                end: end.clone(),
                uses_error_handling,
            }),
        );
        *cursor = self.cursor_after_cached_command(Cursor {
            line_idx: end.line_idx,
            cmd_idx: end.cmd_idx + 1,
        });
        Ok(())
    }

    fn execute_fnend(&mut self) -> BasicResult<()> {
        if self.inside_multiline_function() {
            self.function_return_requested = true;
            Ok(())
        } else {
            Err(self.err(ErrorCode::FnEndWithoutDef))
        }
    }

    fn execute_fnexit(&mut self) -> BasicResult<()> {
        self.execute_fnend()
    }

    fn execute_subend(&mut self) -> BasicResult<()> {
        if self.inside_multiline_sub() {
            self.sub_return_requested = true;
            Ok(())
        } else {
            Err(self.err(ErrorCode::SubEndWithoutDef))
        }
    }

    fn execute_subexit(&mut self) -> BasicResult<()> {
        self.execute_subend()
    }

    fn execute_local(&mut self) -> BasicResult<()> {
        if self.inside_multiline_routine() {
            Ok(())
        } else {
            Err(self.err(ErrorCode::Syntax))
        }
    }

    fn find_matching_routine_end(
        &self,
        cursor: &Cursor,
        terminator: &str,
        error: ErrorCode,
    ) -> BasicResult<Cursor> {
        let lines = &self.line_numbers_cache;
        for line_idx in cursor.line_idx + 1..lines.len() {
            let line_no = lines[line_idx];
            let commands = if let Some(cached) = self.command_cache.get(&line_no) {
                cached.iter().map(|s| s.to_string()).collect::<Vec<_>>()
            } else {
                split_commands(self.program.get(line_no).unwrap_or(""))
            };
            if commands.len() == 1 && commands[0].trim().eq_ignore_ascii_case(terminator) {
                return Ok(Cursor {
                    line_idx,
                    cmd_idx: 0,
                });
            }
        }
        Err(self.err(error))
    }

    fn collect_leading_local_specs(
        &self,
        start_line_idx: usize,
        end_line_idx: usize,
        terminator: &str,
    ) -> BasicResult<Vec<LocalSpec>> {
        let mut local_specs = Vec::new();
        let mut seen_nonlocal = false;
        let mut seen_specs: Vec<(bool, String)> = Vec::new();
        let lines = &self.line_numbers_cache;

        for line_idx in start_line_idx..=end_line_idx {
            let Some(line_no) = lines.get(line_idx).copied() else {
                break;
            };
            let commands = if let Some(cached) = self.command_cache.get(&line_no) {
                cached.iter().map(|s| s.to_string()).collect::<Vec<_>>()
            } else {
                split_commands(self.program.get(line_no).unwrap_or(""))
            };
            for command in commands {
                let trimmed = command.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if trimmed.eq_ignore_ascii_case(terminator) {
                    return Ok(local_specs);
                }
                if first_word_is(trimmed, "REM")
                    || crate::labels::label_definition(trimmed).is_some()
                {
                    continue;
                }
                if first_word_is(trimmed, "LOCAL") {
                    if seen_nonlocal {
                        return Err(BasicError::new(ErrorCode::LocalNotAtStart).at_line(line_no));
                    }
                    let parsed = parse_local_specs(trimmed[5..].trim()).map_err(|mut e| {
                        if e.line.is_none() {
                            e.line = Some(line_no);
                        }
                        e
                    })?;
                    for spec in parsed {
                        let name = local_spec_name(&spec).to_string();
                        let is_array = matches!(&spec, LocalSpec::Array { .. });
                        if seen_specs.iter().any(|(existing_is_array, existing_name)| {
                            *existing_is_array == is_array && existing_name == &name
                        }) {
                            return Err(
                                BasicError::new(ErrorCode::InvalidArgument).at_line(line_no)
                            );
                        }
                        seen_specs.push((is_array, name));
                        local_specs.push(spec);
                    }
                    continue;
                }
                seen_nonlocal = true;
            }
        }
        Ok(local_specs)
    }

    fn validate_local_specs(
        &self,
        routine_name: &str,
        params: &[String],
        local_specs: &[LocalSpec],
    ) -> BasicResult<()> {
        for spec in local_specs {
            let name = local_spec_name(spec);
            if name.eq_ignore_ascii_case(routine_name)
                || params.iter().any(|param| param.eq_ignore_ascii_case(name))
            {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
        }
        Ok(())
    }

    fn cursor_after_cached_command(&self, mut cursor: Cursor) -> Cursor {
        let len = self
            .compiled_line_cache
            .get(cursor.line_idx)
            .map_or(0, |commands| commands.len());
        if cursor.cmd_idx >= len {
            cursor.line_idx += 1;
            cursor.cmd_idx = 0;
        }
        cursor
    }

    fn detach_multiline_function(&mut self, name: &str) {
        let Some(UserFunction::Multi { start, end, .. }) = self.functions.get(name).cloned() else {
            return;
        };
        for idx in start.line_idx..=end.line_idx {
            if let Some(line) = self.program.line_numbers().get(idx).copied() {
                self.fn_line_owner.remove(&line);
            }
        }
    }

    fn detach_multiline_sub(&mut self, name: &str) {
        let Some(sub) = self.subs.get(name).cloned() else {
            return;
        };
        for idx in sub.start.line_idx..=sub.end.line_idx {
            if let Some(line) = self.program.line_numbers().get(idx).copied() {
                self.sub_line_owner.remove(&line);
            }
        }
    }

    fn inside_multiline_function(&self) -> bool {
        if self.handling_error {
            return self.handler_inside_multiline_routine(true);
        }
        self.active_function_frame().is_some()
    }

    fn inside_multiline_sub(&self) -> bool {
        if self.handling_error {
            return self.handler_inside_multiline_routine(false);
        }
        self.active_sub_name().is_some()
    }

    #[cold]
    #[inline(never)]
    fn handler_inside_multiline_routine(&self, is_function: bool) -> bool {
        let Some(line) = self.current_line else {
            return false;
        };
        if is_function {
            self.active_function_name()
                .is_some_and(|name| self.function_for_line(line) == Some(name))
        } else {
            self.active_sub_name()
                .is_some_and(|name| self.sub_for_line(line) == Some(name))
        }
    }

    fn inside_multiline_routine(&self) -> bool {
        self.inside_multiline_function() || self.inside_multiline_sub()
    }

    fn active_function_name(&self) -> Option<&str> {
        self.active_function_frame()
            .map(|frame| frame.name.as_ref())
    }

    fn active_function_frame(&self) -> Option<&ActiveFunctionFrame> {
        let base = self
            .active_module
            .as_ref()
            .map_or(0, |module| module.function_base);
        self.active_functions.get(base..)?.last()
    }

    fn active_function_frame_mut(&mut self) -> Option<&mut ActiveFunctionFrame> {
        let base = self
            .active_module
            .as_ref()
            .map_or(0, |module| module.function_base);
        self.active_functions.get_mut(base..)?.last_mut()
    }

    fn active_sub_name(&self) -> Option<&str> {
        let base = self
            .active_module
            .as_ref()
            .map_or(0, |module| module.sub_base);
        self.active_subs
            .get(base..)?
            .last()
            .map(|frame| frame.name.as_ref())
    }

    fn function_for_line(&self, line: i32) -> Option<&str> {
        self.fn_line_owner.get(&line).map(String::as_str)
    }

    fn sub_for_line(&self, line: i32) -> Option<&str> {
        self.sub_line_owner.get(&line).map(String::as_str)
    }

    fn line_belongs_to_error_scope(&self, line: i32, index: usize) -> bool {
        let scope = &self.routine_error_scopes()[index];
        let owner = if scope.is_function {
            self.function_for_line(line)
        } else {
            self.sub_for_line(line)
        };
        owner == Some(scope.name.as_ref())
    }

    fn current_routine_error_scope(&self) -> Option<usize> {
        let index = self.routine_error_depth.checked_sub(1)?;
        self.current_line
            .filter(|line| self.line_belongs_to_error_scope(*line, index))
            .map(|_| index)
    }

    fn routine_error_scopes(&self) -> &[RoutineErrorScope] {
        self.procedural_errors
            .as_ref()
            .map_or(&[], |state| &state.scopes)
    }

    fn routine_uses_error_handling(&self, start: Cursor, end: Cursor) -> bool {
        self.compiled_line_cache[start.line_idx..=end.line_idx]
            .iter()
            .flat_map(|commands| commands.iter())
            .any(|command| match command.as_ref() {
                CachedCommand::Raw(source) => {
                    starts_keyword(&source.to_ascii_uppercase(), "ON ERROR")
                        || first_word_is(source, "RESUME")
                }
                CachedCommand::Symbolic(symbolic) => {
                    starts_keyword(&symbolic.source.to_ascii_uppercase(), "ON ERROR")
                        || first_word_is(&symbolic.source, "RESUME")
                }
                _ => false,
            })
    }

    fn push_routine_error_scope(&mut self, name: Rc<str>, is_function: bool) {
        let scope = RoutineErrorScope {
            name,
            is_function,
            handler_line: None,
            resume_next: false,
            active: false,
            used: false,
            error: None,
            flow: None,
            saved_visible_error: self.last_error.clone(),
        };
        let state = self.procedural_errors.get_or_insert_with(Box::default);
        state.scopes.push(scope);
        self.routine_error_depth = state.scopes.len();
    }

    #[cold]
    #[inline(never)]
    fn run_routine_with_error_scope(
        &mut self,
        name: Rc<str>,
        is_function: bool,
        start: Cursor,
    ) -> BasicResult<RunOutcome> {
        self.push_routine_error_scope(name, is_function);
        let result = self.run_from(start);
        self.pop_routine_error_scope();
        result
    }

    fn pop_routine_error_scope(&mut self) {
        let state = self.procedural_errors.as_mut();
        let scope = state.and_then(|state| state.scopes.pop());
        self.routine_error_depth = self.routine_error_scopes().len();
        if let Some(scope) = scope {
            // A child handler leaves its caller's visible and pending error intact.
            if scope.used
                || self.handling_error
                || self.routine_error_scopes().iter().any(|scope| scope.active)
            {
                self.last_error = scope.saved_visible_error;
            }
        }
    }

    fn restore_routine_error_flow(&mut self, flow: RoutineErrorFlow) {
        if self.gosub_stack.len() > flow.gosub_stack.len() {
            self.unwind_interrupts_to_gosub_depth(flow.gosub_stack.len());
        }
        self.for_stack = flow.for_stack;
        self.while_stack = flow.while_stack;
        self.if_stack = flow.if_stack;
        self.gosub_stack = flow.gosub_stack;
        self.if_gosub_base = flow.if_gosub_base;
        self.pending_if_branch = flow.pending_if_branch;
    }

    fn capture_routine_error_flow(&mut self) -> RoutineErrorFlow {
        let flow = RoutineErrorFlow {
            for_stack: self.for_stack.clone(),
            while_stack: self.while_stack.clone(),
            if_stack: std::mem::take(&mut self.if_stack),
            gosub_stack: self.gosub_stack.clone(),
            if_gosub_base: self.if_gosub_base,
            pending_if_branch: self.pending_if_branch.take(),
        };
        self.if_gosub_base = self.gosub_stack.len();
        flow
    }

    fn return_value_for_active_function(&mut self, lhs: &str, value: &Value) {
        let Some(frame) = self.active_function_frame_mut() else {
            return;
        };
        if lhs.trim().eq_ignore_ascii_case(frame.name.as_ref()) {
            frame.return_value = Some(value.clone());
        }
    }

    fn return_number_value_for_active_function(&mut self, lhs: &str, value: f64) {
        let Some(frame) = self.active_function_frame_mut() else {
            return;
        };
        if lhs.trim().eq_ignore_ascii_case(frame.name.as_ref()) {
            frame.return_value = Some(Value::number(value));
        }
    }

    fn return_array_for_active_function(&mut self, name: &str) {
        let Some(frame) = self.active_function_frame_mut() else {
            return;
        };
        if name.trim().eq_ignore_ascii_case(frame.name.as_ref()) {
            frame.return_value = Some(Value::ArrayRef(name.to_ascii_uppercase()));
        }
    }

    fn active_function_variable(&self, name: &str) -> Option<Value> {
        let frame = self.active_function_frame()?;
        if !frame.name.as_ref().eq_ignore_ascii_case(name) {
            return None;
        }
        if let Some(value) = &frame.return_value {
            return Some(value.clone());
        }
        if name.ends_with('$') {
            Some(Value::string(
                self.string_variables.get(name).cloned().unwrap_or_default(),
            ))
        } else {
            Some(Value::number(
                self.numeric_variables.get(name).copied().unwrap_or(0.0),
            ))
        }
    }

    fn active_function_return_value(&self, name: &str) -> Option<Value> {
        let frame = self.active_function_frame()?;
        if frame.name.as_ref().eq_ignore_ascii_case(name) {
            frame.return_value.clone()
        } else {
            None
        }
    }

    fn requested_graphics_fullscreen(&self) -> bool {
        self.graphics_window
            .as_ref()
            .map_or(self.graphics_fullscreen_requested, |window| {
                window.fullscreen_requested()
            })
    }

    fn discard_graphics_window_preserving_presentation(&mut self) {
        self.graphics_fullscreen_requested = self.requested_graphics_fullscreen();
        if let Some(window) = self.graphics_window.as_ref() {
            self.graphics_window_position = window.position_for_recreation();
        }
        // Drop the old native window before creating its replacement.
        self.graphics_window = None;
    }

    fn create_graphics_window(&mut self) -> BasicResult<()> {
        self.discard_graphics_window_preserving_presentation();
        let mut window = GraphicsWindow::new(&self.graphics)?;
        // The first blit pumps native events. A close during that blit can
        // already have destroyed the window and its cursor controller.
        if !window.is_open() {
            self.mark_graphics_window_user_closed();
            return Ok(());
        }
        window.set_mouse_cursor_visible(self.graphics_mouse_cursor_visible)?;
        if let Some(position) = self.graphics_window_position {
            window.restore_position(position)?;
        }
        window.set_fullscreen_request(self.graphics_fullscreen_requested);
        if self.current_line.is_some() && self.graphics_drawing_may_focus() {
            window.focus();
        }
        window.clear_transient_input();
        self.graphics_window = Some(window);
        self.graphics_window_position = None;
        if self.graphics_drawing_may_focus() {
            self.resume_graphics_presentation()?;
        }
        self.graphics.clear_buffer_dirty();
        self.graphics_window_dirty = false;
        self.graphics_window_pump_check_skip = 0;
        self.last_graphics_window_pump = Instant::now();
        self.last_graphics_window_present = Instant::now() - Duration::from_millis(16);
        Ok(())
    }

    fn resume_graphics_presentation(&mut self) -> BasicResult<()> {
        if let Some(window) = self.graphics_window.as_mut() {
            let returning_to_fullscreen = window.fullscreen_requested() && !window.is_fullscreen();
            window.resume_fullscreen()?;
            if returning_to_fullscreen {
                window.present(&self.graphics)?;
                window.focus();
            }
            window.resume_pointer_confinement_for_graphics();
        }
        Ok(())
    }

    fn ensure_graphics_window(&mut self) -> BasicResult<()> {
        if self.graphics_window_blocked() {
            return Ok(());
        }
        self.prepare_graphics_window_use_by_current_run()?;
        if self.graphics_window_blocked() {
            return Ok(());
        }
        self.pump_graphics_window_if_due()?;
        if self.graphics_window_blocked() {
            return Ok(());
        }
        let recreate = self
            .graphics_window
            .as_ref()
            .is_none_or(|window| !window.matches_size(&self.graphics));
        if recreate {
            self.create_graphics_window()?;
            self.process_mouse_event()?;
        }
        Ok(())
    }

    fn refresh_graphics_window(&mut self) -> BasicResult<()> {
        if self.graphics_window_blocked() {
            return Ok(());
        }
        self.graphics_window_dirty = true;
        if self.current_line.is_none() {
            self.present_graphics_window()
        } else {
            self.ensure_graphics_window()?;
            self.pump_graphics_window_if_due()
        }
    }

    fn refresh_graphics_window_after_ensure(&mut self) -> BasicResult<()> {
        if self.graphics_window_blocked() {
            return Ok(());
        }
        self.graphics_window_dirty = true;
        if self.current_line.is_none() {
            self.present_graphics_window()
        } else {
            self.pump_graphics_window_if_due()
        }
    }

    fn present_graphics_window(&mut self) -> BasicResult<()> {
        self.present_graphics_window_impl(false, false, ())
    }

    fn present_graphics_window_impl(
        &mut self,
        synchronized: bool,
        bare_frame: bool,
        wait: impl profile::FrameWait,
    ) -> BasicResult<()> {
        if self.graphics_window_blocked() {
            return Ok(());
        }
        self.prepare_graphics_window_use_by_current_run()?;
        if self.graphics_window_blocked() {
            return Ok(());
        }
        let recreate = self
            .graphics_window
            .as_ref()
            .is_none_or(|window| !window.matches_size(&self.graphics));
        if recreate {
            self.create_graphics_window()?;
            if !synchronized {
                return Ok(());
            }
        }
        let mut user_closed = false;
        if let Some(window) = self.graphics_window.as_mut() {
            if !window.is_open() {
                user_closed = true;
            } else {
                let presentation = if synchronized {
                    window.present_synchronized(&self.graphics, wait)
                } else if bare_frame {
                    window.present_bare_frame(&self.graphics)
                } else {
                    window.present(&self.graphics)
                };
                let mouse_state = match presentation {
                    Ok(mouse) => mouse,
                    Err(error) => {
                        if synchronized {
                            self.graphics_sync_enabled = false;
                            window.disable_sync();
                        }
                        return Err(error);
                    }
                };
                self.graphics.clear_buffer_dirty();
                user_closed = !window.is_open();
                let wheel_events = window.take_wheel_events();
                self.update_mouse_state(mouse_state);
                self.queue_mouse_wheel_events(wheel_events);
            }
        }
        if user_closed {
            self.mark_graphics_window_user_closed();
        } else if self.graphics_window.is_some() {
            self.graphics_window_dirty = false;
            self.graphics_window_pump_check_skip = 0;
            self.last_graphics_window_pump = Instant::now();
            self.last_graphics_window_present = Instant::now();
            self.process_mouse_event()?;
        }
        Ok(())
    }

    fn execute_frame(
        &mut self,
        arg: &str,
        cursor: &mut Cursor,
        wait: impl profile::FrameWait,
    ) -> BasicResult<()> {
        let arg = arg.trim();
        if arg.is_empty() {
            self.graphics_window_dirty = true;
            self.record_frame_command_present_at(Instant::now());
            self.present_graphics_window_impl(self.graphics_sync_enabled, true, wait)?;
            return Ok(());
        }

        let parts = split_arguments(arg);
        let before_wait = *cursor;
        let frame_time = match parts.len() {
            1 => self
                .wait_for_frame_rate(&parts[0], cursor, wait)?
                .unwrap_or_else(Instant::now),
            _ => return Err(self.err(ErrorCode::ArgumentMismatch)),
        };
        if *cursor != before_wait {
            return Ok(());
        }

        self.graphics_window_dirty = true;
        self.record_frame_command_present_at(frame_time);
        self.present_graphics_window_impl(self.graphics_sync_enabled, false, wait)?;
        Ok(())
    }

    fn record_frame_command_present_at(&mut self, timestamp: Instant) {
        if self.graphics_window_enabled
            && !self.graphics_window_suppressed
            && self.graphics_window.is_some()
        {
            self.last_frame_command_present = Some(timestamp);
        }
    }

    fn wait_for_frame_rate(
        &mut self,
        fps_arg: &str,
        cursor: &mut Cursor,
        wait: impl profile::FrameWait,
    ) -> BasicResult<Option<Instant>> {
        let fps = self.eval_number(fps_arg)?;
        if !fps.is_finite() || fps <= 0.0 {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        if !self.graphics_window_enabled || self.graphics_window_suppressed {
            return Ok(None);
        }
        let Some(last_present) = self.last_frame_command_present else {
            return Ok(None);
        };
        let seconds_per_frame = 1.0 / fps;
        if !seconds_per_frame.is_finite() || seconds_per_frame > u64::MAX as f64 {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let frame_interval = Duration::from_secs_f64(seconds_per_frame);
        let Some(deadline) = last_present.checked_add(frame_interval) else {
            return Err(self.err(ErrorCode::InvalidArgument));
        };
        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            wait.during(|| std::thread::sleep(remaining.min(Duration::from_millis(2))));
            self.check_user_interrupt(cursor)?;
            if self.process_timers(cursor)? {
                return Ok(Some(Instant::now()));
            }
            self.check_user_interrupt(cursor)?;
            if self.end_requested
                || self.stopped_cursor.is_some()
                || self.function_return_requested
                || self.sub_return_requested
            {
                break;
            }
        }
        let now = Instant::now();
        if now.saturating_duration_since(deadline) > frame_interval {
            Ok(Some(now))
        } else {
            Ok(Some(deadline))
        }
    }

    fn pump_graphics_window_if_due(&mut self) -> BasicResult<()> {
        if !self.graphics_window_enabled
            || self.graphics_window_suppressed
            || self.graphics_window.is_none()
        {
            return Ok(());
        }
        if self.current_line.is_some() && !self.graphics_window_used_this_run {
            self.stale_graphics_window_poll_counter =
                self.stale_graphics_window_poll_counter.wrapping_add(1);
            if self.stale_graphics_window_poll_counter & 0x3fff != 0 {
                return Ok(());
            }
        }
        if self.current_line.is_some()
            && self.graphics_window_used_this_run
            && self.last_frame_command_present.is_some()
        {
            if self.graphics_window_pump_check_skip > 0 {
                self.graphics_window_pump_check_skip -= 1;
                return Ok(());
            }
            self.graphics_window_pump_check_skip = FRAME_DRIVEN_PUMP_CHECK_SKIP;
        }
        if self.last_graphics_window_pump.elapsed() < self.graphics_window_pump_interval() {
            return Ok(());
        }
        self.pump_graphics_window_now()
    }

    fn graphics_window_pump_interval(&self) -> Duration {
        if self.current_line.is_some() && !self.graphics_window_used_this_run {
            STALE_GRAPHICS_WINDOW_PUMP_INTERVAL
        } else {
            ACTIVE_GRAPHICS_WINDOW_PUMP_INTERVAL
        }
    }

    fn pump_graphics_window_now(&mut self) -> BasicResult<()> {
        self.last_graphics_window_pump = Instant::now();
        if self.current_line.is_some() && !self.graphics_window_used_this_run {
            let mut user_closed = false;
            if let Some(window) = self.graphics_window.as_mut() {
                user_closed = !window.pump_lifecycle(&self.graphics)?;
            }
            if user_closed {
                self.mark_graphics_window_user_closed();
            }
            return Ok(());
        }

        let mut user_closed = false;
        let mut mouse_state = None;
        let mut wheel_events = Vec::new();
        if let Some(window) = self.graphics_window.as_mut() {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            {
                mouse_state = Some(window.pump_events_or_present_pending()?);
            }
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            {
                mouse_state = Some(window.pump_events());
            }
            if window.is_open() && window.presentation_needs_refresh() {
                // A fullscreen transition can invalidate the native scaled
                // image even while BASIC is waiting without executing FRAME.
                mouse_state = Some(window.present(&self.graphics)?);
            } else {
                #[cfg(windows)]
                window.present_pending_frame(false)?;
            }
            wheel_events = window.take_wheel_events();
            if !window.is_open() {
                user_closed = true;
            }
        }
        if let Some(mouse_state) = mouse_state {
            self.update_mouse_state(mouse_state);
            self.queue_mouse_wheel_events(wheel_events);
        }
        if user_closed {
            self.mark_graphics_window_user_closed();
        } else {
            self.process_mouse_event()?;
        }
        Ok(())
    }

    fn process_mouse_event(&mut self) -> BasicResult<()> {
        if !self.interrupts_enabled
            || self.active_module.is_some()
            || self.run_depth == 0
            || !self.current_run_uses_graphics_window()
            || self.handling_mouse_event
        {
            return Ok(());
        }
        let event = if let Some(event) = self.mouse_event_queue.pop_front() {
            event
        } else if !self.mouse_state.event.is_empty() && !self.mouse_event_consumed {
            QueuedMouseEvent::Pointer(self.mouse_state.event.clone())
        } else {
            return Ok(());
        };
        let Some(target) = self.mouse_handlers.get(event.name()).copied() else {
            return Ok(());
        };
        let target = self.callback_target(&CallbackId::Mouse(event.name().to_string()), target)?;
        let wheel = match event {
            QueuedMouseEvent::Wheel(wheel) => Some(wheel),
            QueuedMouseEvent::Pointer(_) => None,
        };
        self.mouse_wheel_event = wheel;
        self.handling_mouse_event = true;
        let result = self.execute_inline_gosub(&target.to_string(), true);
        self.handling_mouse_event = false;
        self.mouse_wheel_event = None;
        if wheel.is_none() {
            self.mouse_event_consumed = true;
        }
        result
    }

    fn update_mouse_state(&mut self, mouse_state: MouseSnapshot) {
        let event = mouse_state.event.clone();
        self.mouse_state = mouse_state;
        if event.is_empty() {
            return;
        }
        self.mouse_event_consumed = false;
        if self.run_depth > 0
            && self.current_run_uses_graphics_window()
            && self.mouse_handlers.contains_key(&event)
        {
            self.mouse_event_queue
                .push_back(QueuedMouseEvent::Pointer(event));
        }
    }

    fn queue_mouse_wheel_events(&mut self, events: Vec<MouseWheelEvent>) {
        if !events.is_empty()
            && self.run_depth > 0
            && self.current_run_uses_graphics_window()
            && self.mouse_handlers.contains_key("WHEEL")
        {
            self.mouse_event_queue
                .extend(events.into_iter().map(QueuedMouseEvent::Wheel));
        }
    }

    fn pump_graphics_window_for_console(&mut self) -> io::Result<()> {
        // Closing the last window can leave AppKit work pending after RUN.
        #[cfg(target_os = "macos")]
        if self.graphics_window.is_none() {
            minifb::poll_macos_app_events();
        }
        if let Some(window) = self.graphics_window.as_mut() {
            window.suspend_pointer_confinement_for_console();
        }
        self.audio.poll_after_program();
        self.pump_graphics_window_if_due()
            .map_err(|err| io::Error::new(io::ErrorKind::Other, err.display_for_basic()))?;
        if console::take_interrupt_requested() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Ctrl-C"));
        }
        Ok(())
    }

    fn pump_graphics_window_for_editor(&mut self) -> io::Result<()> {
        if let Some(window) = self.graphics_window.as_mut() {
            window.suspend_pointer_confinement_for_console();
        }
        if !self.graphics_window_enabled
            || self.graphics_window_suppressed
            || self.graphics_window.is_none()
        {
            return Ok(());
        }
        if self.last_graphics_window_pump.elapsed() < ACTIVE_GRAPHICS_WINDOW_PUMP_INTERVAL {
            return Ok(());
        }
        self.last_graphics_window_pump = Instant::now();

        let mut user_closed = false;
        if let Some(window) = self.graphics_window.as_mut() {
            user_closed = !window
                .pump_lifecycle(&self.graphics)
                .map_err(|err| io::Error::new(io::ErrorKind::Other, err.display_for_basic()))?;
        }
        if user_closed {
            self.mark_graphics_window_user_closed();
        }
        Ok(())
    }

    fn prepare_graphics_window_use_by_current_run(&mut self) -> BasicResult<()> {
        let first_graphics_use_by_run =
            self.current_line.is_some() && !self.graphics_window_used_this_run;
        if first_graphics_use_by_run {
            self.pump_graphics_window_now()?;
        }
        self.mark_graphics_window_used_by_current_run();
        if self.graphics_drawing_may_focus() {
            self.resume_graphics_presentation()?;
            let refocus_after_debug = self.take_graphics_refocus_after_debug();
            if first_graphics_use_by_run || refocus_after_debug {
                if let Some(window) = self.graphics_window.as_mut() {
                    window.focus();
                }
            }
        }
        Ok(())
    }

    fn graphics_drawing_may_focus(&self) -> bool {
        !self
            .debugger_state
            .as_ref()
            .is_some_and(|state| state.graphics_focus_on_input_only)
    }

    fn take_graphics_refocus_after_debug(&mut self) -> bool {
        self.debugger_state
            .as_mut()
            .is_some_and(|state| std::mem::take(&mut state.refocus_graphics_on_use))
    }

    fn refocus_graphics_after_debug_if_needed(&mut self) {
        if self.graphics_window.is_some() && self.take_graphics_refocus_after_debug() {
            if let Some(window) = self.graphics_window.as_mut() {
                window.focus();
            }
        }
    }

    fn prepare_mouse_read(&mut self) -> BasicResult<()> {
        if self.graphics_window_enabled
            && !self.graphics_window_suppressed
            && self.graphics_window.is_some()
        {
            self.prepare_graphics_window_use_by_current_run()?;
            // Reading graphics input may activate the window even while the
            // debugger keeps ordinary drawing passive.
            self.resume_graphics_presentation()?;
            self.refocus_graphics_after_debug_if_needed();
        }
        Ok(())
    }

    fn mouse_read_position(&mut self) -> BasicResult<(f64, f64)> {
        let (x, y) = if let Some(wheel) = self.mouse_wheel_event {
            (wheel.x, wheel.y)
        } else {
            self.prepare_mouse_read()?;
            (self.mouse_state.x, self.mouse_state.y)
        };
        Ok(self.graphics.logical_screen_to_user(x, y))
    }

    fn mark_graphics_window_used_by_current_run(&mut self) {
        if self.current_line.is_some() {
            self.graphics_window_used_this_run = true;
        } else {
            self.graphics_window_used_by_immediate = true;
        }
    }

    fn current_run_uses_graphics_window(&self) -> bool {
        self.current_line.is_some() && self.graphics_window_used_this_run
    }

    fn graphics_window_blocked(&self) -> bool {
        !self.graphics_window_enabled
            || self.graphics_window_suppressed
            || (self.current_line.is_some() && self.graphics_window_closed_by_current_run)
    }

    fn graphics_window_ready_for_program_drawing(&self) -> bool {
        self.current_line.is_some()
            && self.graphics_window_used_this_run
            && self
                .graphics_window
                .as_ref()
                .is_some_and(|window| window.matches_size(&self.graphics))
    }

    fn mark_graphics_window_user_closed(&mut self) {
        let interrupt_current_run = self.current_run_uses_graphics_window();
        self.graphics_window = None;
        self.graphics_fullscreen_requested = false;
        self.graphics_sync_enabled = false;
        self.graphics_mouse_cursor_visible = true;
        self.graphics_window_position = None;
        self.graphics_window_suppressed = interrupt_current_run;
        if !interrupt_current_run {
            self.graphics.reset_state();
        }
        self.graphics_window_dirty = false;
        self.graphics_window_pump_check_skip = 0;
        self.last_frame_command_present = None;
        if interrupt_current_run {
            self.graphics_window_closed_by_current_run = true;
            self.test_interrupt_requested = true;
        }
    }

    fn close_graphics_window(&mut self) {
        // Return focus while the native window still exists.
        if let Some(window) = self.graphics_window.as_mut() {
            window.focus_console_before_close();
        }
        self.graphics_window = None;
        self.graphics_fullscreen_requested = false;
        self.graphics_sync_enabled = false;
        self.graphics_mouse_cursor_visible = true;
        self.graphics_window_position = None;
        self.graphics_window_suppressed = false;
        self.graphics_window_dirty = false;
        self.graphics_window_pump_check_skip = 0;
        self.last_frame_command_present = None;
        self.graphics_window_used_this_run = false;
    }

    fn eval_color(&mut self, expr: &str) -> BasicResult<i32> {
        color_number_from_value(self.eval_value(expr)?)
    }

    fn eval_color_arguments(&mut self, args: &str) -> BasicResult<EvaluatedColorArguments> {
        let parts = split_arguments(args);
        match parts.len() {
            1 => self
                .eval_color(&parts[0])
                .map(EvaluatedColorArguments::Single),
            3 => {
                let r = self.eval_number(&parts[0])? as i32;
                let g = self.eval_number(&parts[1])? as i32;
                let b = self.eval_number(&parts[2])? as i32;
                Ok(EvaluatedColorArguments::Rgb(r, g, b))
            }
            _ => Err(self.err(ErrorCode::ArgumentMismatch)),
        }
    }

    fn eval_optional_color(&mut self, parts: &[String], index: usize) -> BasicResult<Option<i32>> {
        parts
            .get(index)
            .map(|expr| self.eval_color(expr))
            .transpose()
    }

    fn eval_optional_paper_color(
        &mut self,
        parts: &[String],
        index: usize,
    ) -> BasicResult<Option<i32>> {
        let Some(expr) = parts.get(index) else {
            return Ok(None);
        };
        let value = self.eval_value(expr)?;
        if matches!(value, Value::Number(n) if n < 0.0) {
            return Ok(Some(-1));
        }
        color_number_from_value(value).map(Some)
    }

    fn execute_mode(&mut self, arg: &str) -> BasicResult<()> {
        let parts = split_arguments(arg);
        if !(1..=2).contains(&parts.len()) {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let mut dimensions = Vec::with_capacity(parts.len());
        for part in &parts {
            let value = self.eval_number(part)?;
            if !value.is_finite() || value <= 0.0 || value.fract() != 0.0 {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            dimensions.push(value as usize);
        }
        let (width, height) = match dimensions.as_slice() {
            [width] => Graphics::mode_dimensions(*width)
                .ok_or_else(|| self.err(ErrorCode::InvalidArgument))?,
            [width, height] => (*width, *height),
            _ => unreachable!(),
        };
        self.graphics.validate_mode_dimensions(width, height)?;
        if (self.graphics.width, self.graphics.height) != (width, height) {
            // minifb can retain a pointer to the last presented framebuffer.
            // Destroy its native window while that old allocation is alive.
            self.discard_graphics_window_preserving_presentation();
        }
        self.graphics.set_mode_dimensions(width, height)?;
        self.graphics_window_suppressed = false;
        self.present_graphics_window()
    }

    fn parse_screen_toggle(&self, arg: &str, detail: StaticErrorDetail) -> BasicResult<bool> {
        let mut words = arg.split_whitespace();
        let (Some(word), None) = (words.next(), words.next()) else {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        };
        if word.eq_ignore_ascii_case("ON") {
            Ok(true)
        } else if word.eq_ignore_ascii_case("OFF") {
            Ok(false)
        } else {
            Err(self
                .err(ErrorCode::ArgumentMismatch)
                .with_static_detail(detail))
        }
    }

    fn execute_screen_full(&mut self, arg: &str) -> BasicResult<()> {
        let enabled = self.parse_screen_toggle(arg, StaticErrorDetail::ScreenFullToggle)?;
        if enabled {
            self.ensure_graphics_window()?;
        }
        let may_focus = self.graphics_drawing_may_focus();
        if let Some(window) = self.graphics_window.as_mut() {
            if enabled && !may_focus {
                // Stepping can select fullscreen without covering the debugger.
                window.set_fullscreen_request(true);
            } else {
                window.set_fullscreen(enabled)?;
                window.present(&self.graphics)?;
                if enabled {
                    window.focus();
                }
            }
            self.mark_graphics_window_used_by_current_run();
        }
        self.graphics_fullscreen_requested = enabled;
        Ok(())
    }

    fn execute_screen_sync(&mut self, arg: &str) -> BasicResult<()> {
        let enabled = self.parse_screen_toggle(arg, StaticErrorDetail::ScreenSyncToggle)?;
        if enabled {
            self.ensure_graphics_window()?;
            if let Some(window) = self.graphics_window.as_mut() {
                if let Err(error) = window.prepare_sync() {
                    self.graphics_sync_enabled = false;
                    window.disable_sync();
                    return Err(error);
                }
            }
        } else if let Some(window) = self.graphics_window.as_mut() {
            window.disable_sync();
        }
        self.graphics_sync_enabled = enabled;
        self.last_frame_command_present = None;
        Ok(())
    }

    fn execute_screen(&mut self, arg: &str) -> BasicResult<()> {
        let arg = arg.trim();
        let (option, value) = arg.split_once(char::is_whitespace).unwrap_or((arg, ""));
        if option.eq_ignore_ascii_case("SYNC") {
            return self.execute_screen_sync(value);
        }
        if option.eq_ignore_ascii_case("FULL") {
            return self.execute_screen_full(value);
        }
        if option.eq_ignore_ascii_case("ANTIALIAS") {
            self.graphics.antialias =
                self.parse_screen_toggle(value, StaticErrorDetail::ScreenAntialiasToggle)?;
            return Ok(());
        }
        if option.eq_ignore_ascii_case("BILINEAR") {
            self.graphics.filters.bilinear =
                self.parse_screen_toggle(value, StaticErrorDetail::ScreenBilinearToggle)?;
            return Ok(());
        }
        if option.eq_ignore_ascii_case("MIPMAP") {
            self.graphics.filters.mipmap =
                self.parse_screen_toggle(value, StaticErrorDetail::ScreenMipmapToggle)?;
            return Ok(());
        }
        if arg.is_empty() {
            self.ensure_graphics_window()?;
            self.graphics.reset_window_state_preserving_buffer();
            self.graphics_window_suppressed = false;
            return self.refresh_graphics_window();
        }
        if arg.eq_ignore_ascii_case("CLOSE") {
            self.graphics.reset_state();
            self.close_graphics_window();
            return Ok(());
        }
        let value = self.eval_value(arg)?;
        self.ensure_graphics_window()?;
        self.graphics.restore_screen(&value.into_string()?)?;
        self.graphics_window_suppressed = false;
        self.refresh_graphics_window()
    }

    fn execute_plot(&mut self, args: &str, relative: bool) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        let parts = split_arguments(args);
        if !(2..=3).contains(&parts.len()) {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let x = self.eval_number(&parts[0])?;
        let y = self.eval_number(&parts[1])?;
        let color = self.eval_optional_color(&parts, 2)?;
        if relative {
            self.graphics
                .plot(self.graphics.xpos() + x, self.graphics.ypos() + y, color);
        } else {
            self.graphics.plot(x, y, color);
        }
        self.refresh_graphics_window()
    }

    fn execute_move(&mut self, args: &str, relative: bool) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        let nums = self.eval_numbers(args)?;
        if nums.len() != 2 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        if relative {
            self.graphics.move_to(
                self.graphics.xpos() + nums[0],
                self.graphics.ypos() + nums[1],
            );
        } else {
            self.graphics.move_to(nums[0], nums[1]);
        }
        Ok(())
    }

    fn execute_mouse(&mut self, args: &str) -> BasicResult<()> {
        let parts = split_arguments(args);
        if parts.len() != 1 || parts[0].trim().is_empty() {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let token = parts[0].trim();
        let visible = if token.eq_ignore_ascii_case("ON") {
            true
        } else if token.eq_ignore_ascii_case("OFF") {
            false
        } else {
            let value = self.eval_number(token)?;
            if value.fract() != 0.0 || !matches!(value as i32, 0 | 1) {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            value as i32 == 1
        };
        self.ensure_graphics_window()?;
        if let Some(window) = self.graphics_window.as_mut() {
            window.set_mouse_cursor_visible(visible)?;
        }
        self.graphics_mouse_cursor_visible = visible;
        Ok(())
    }

    fn execute_draw(&mut self, args: &str, relative: bool) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        let parts = split_arguments(args);
        if relative {
            if !(2..=3).contains(&parts.len()) {
                return Err(self.err(ErrorCode::ArgumentMismatch));
            }
            let x = self.eval_number(&parts[0])?;
            let y = self.eval_number(&parts[1])?;
            let color = self.eval_optional_color(&parts, 2)?;
            self.graphics
                .draw_to(self.graphics.xpos() + x, self.graphics.ypos() + y, color);
        } else {
            match parts.len() {
                2 | 3 => {
                    let x = self.eval_number(&parts[0])?;
                    let y = self.eval_number(&parts[1])?;
                    let color = self.eval_optional_color(&parts, 2)?;
                    self.graphics.draw_to(x, y, color);
                }
                4 | 5 => {
                    let x1 = self.eval_number(&parts[0])?;
                    let y1 = self.eval_number(&parts[1])?;
                    let x2 = self.eval_number(&parts[2])?;
                    let y2 = self.eval_number(&parts[3])?;
                    let color = self.eval_optional_color(&parts, 4)?;
                    self.graphics.line_between(x1, y1, x2, y2, color);
                }
                _ => return Err(self.err(ErrorCode::ArgumentMismatch)),
            }
        }
        self.refresh_graphics_window()
    }

    fn execute_rect(&mut self, args: &str, filled: bool) -> BasicResult<()> {
        let (args, alpha) = compile_alpha_clause(args)?;
        if alpha.is_some() {
            if !filled {
                return Err(self.err(ErrorCode::ArgumentMismatch));
            }
            let mut compiled = compile_rect_statement(args, filled)?;
            compiled.alpha = alpha;
            return self.execute_compiled_rect(&compiled);
        }
        self.ensure_graphics_window()?;
        let parts = split_arguments(args);
        if !(4..=5).contains(&parts.len()) {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let x1 = self.eval_number(&parts[0])?;
        let y1 = self.eval_number(&parts[1])?;
        let x2 = self.eval_number(&parts[2])?;
        let y2 = self.eval_number(&parts[3])?;
        let color = self.eval_optional_color(&parts, 4)?;
        self.graphics.rectangle(x1, y1, x2, y2, color, filled);
        self.refresh_graphics_window()
    }

    fn execute_triangle(&mut self, args: &str, filled: bool) -> BasicResult<()> {
        let (args, alpha) = compile_alpha_clause(args)?;
        let parts = split_arguments(args);
        if filled && matches!(parts.len(), 10 | 11) {
            let compiled = CompiledFlatTriangle::compile(&parts, alpha.is_some())
                .map_err(|error| self.with_current_line(error))?;
            return self.execute_compiled_flat_triangle(&compiled);
        }
        if alpha.is_some() {
            if !filled {
                return Err(self.err(ErrorCode::ArgumentMismatch));
            }
            let compiled = compile_triangle_statement(&parts, filled, alpha)?;
            return self.execute_compiled_triangle(&compiled);
        }
        self.ensure_graphics_window()?;
        if !(6..=7).contains(&parts.len()) {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let x0 = self.eval_number(&parts[0])?;
        let y0 = self.eval_number(&parts[1])?;
        let x1 = self.eval_number(&parts[2])?;
        let y1 = self.eval_number(&parts[3])?;
        let x2 = self.eval_number(&parts[4])?;
        let y2 = self.eval_number(&parts[5])?;
        let color = self.eval_optional_color(&parts, 6)?;
        self.graphics
            .triangle(x0, y0, x1, y1, x2, y2, color, filled);
        self.refresh_graphics_window()
    }

    fn execute_textured_rect(&mut self, args: &str) -> BasicResult<()> {
        let compiled = compile_textured_rect_statement(args)?;
        self.execute_compiled_textured_rect(&compiled)
    }

    fn execute_textured_triangle(&mut self, args: &str) -> BasicResult<()> {
        let compiled = compile_textured_triangle_statement(args)?;
        self.execute_compiled_textured_triangle(&compiled)
    }

    fn execute_textured_quad(&mut self, args: &str) -> BasicResult<()> {
        let compiled = compile_textured_quad_statement(args)?;
        self.execute_compiled_textured_quad(&compiled)
    }

    fn execute_circle(&mut self, args: &str, filled: bool) -> BasicResult<()> {
        let (args, alpha) = compile_alpha_clause(args)?;
        if alpha.is_some() {
            if !filled {
                return Err(self.err(ErrorCode::ArgumentMismatch));
            }
            let mut compiled = compile_circle_statement(args, false, filled)?;
            compiled.alpha = alpha;
            return self.execute_compiled_circle(&compiled);
        }
        self.ensure_graphics_window()?;
        let parts = split_arguments(args);
        if !(3..=7).contains(&parts.len()) {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let x = self.eval_number(&parts[0])?;
        let y = self.eval_number(&parts[1])?;
        let r = self.eval_number(&parts[2])?;
        let color = self.eval_optional_color(&parts, 3)?;
        let (start, end, aspect) = self.eval_circle_tail(&parts)?;
        self.graphics
            .circle_arc(x, y, r, color, filled, start, end, aspect)?;
        self.refresh_graphics_window()
    }

    fn execute_circle_relative(&mut self, args: &str, filled: bool) -> BasicResult<()> {
        let (args, alpha) = compile_alpha_clause(args)?;
        if alpha.is_some() {
            if !filled {
                return Err(self.err(ErrorCode::ArgumentMismatch));
            }
            let mut compiled = compile_circle_statement(args, true, filled)?;
            compiled.alpha = alpha;
            return self.execute_compiled_circle(&compiled);
        }
        self.ensure_graphics_window()?;
        let parts = split_arguments(args);
        if !(3..=7).contains(&parts.len()) {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let x = self.graphics.xpos() + self.eval_number(&parts[0])?;
        let y = self.graphics.ypos() + self.eval_number(&parts[1])?;
        let r = self.eval_number(&parts[2])?;
        let color = self.eval_optional_color(&parts, 3)?;
        let (start, end, aspect) = self.eval_circle_tail(&parts)?;
        self.graphics
            .circle_arc(x, y, r, color, filled, start, end, aspect)?;
        self.refresh_graphics_window()
    }

    fn eval_circle_tail(
        &mut self,
        parts: &[String],
    ) -> BasicResult<(Option<f64>, Option<f64>, f64)> {
        if parts.len() == 5 {
            return Ok((None, None, self.eval_number(&parts[4])?));
        }
        let start = parts
            .get(4)
            .map(|part| self.eval_number(part))
            .transpose()?;
        let end = parts
            .get(5)
            .map(|part| self.eval_number(part))
            .transpose()?;
        let aspect = self.eval_optional_number_or_default(parts, 6, 1.0)?;
        let (start, end) = match (start, end) {
            (Some(start), Some(end)) => {
                if self.angle_degrees {
                    (Some(start.to_radians()), Some(end.to_radians()))
                } else {
                    (Some(start), Some(end))
                }
            }
            _ => (None, None),
        };
        Ok((start, end, aspect))
    }

    fn execute_fill(&mut self, args: &str) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        if args.trim().is_empty() {
            self.graphics
                .fill(self.graphics.xpos(), self.graphics.ypos(), None);
            return self.refresh_graphics_window();
        }
        let parts = split_arguments(args);
        match parts.len() {
            0 => self
                .graphics
                .fill(self.graphics.xpos(), self.graphics.ypos(), None),
            1 => {
                let color = self.eval_color(&parts[0])?;
                self.graphics
                    .fill(self.graphics.xpos(), self.graphics.ypos(), Some(color));
            }
            2 => {
                let x = self.eval_number(&parts[0])?;
                let y = self.eval_number(&parts[1])?;
                self.graphics.fill(x, y, None);
            }
            3 => {
                let x = self.eval_number(&parts[0])?;
                let y = self.eval_number(&parts[1])?;
                let color = self.eval_color(&parts[2])?;
                self.graphics.fill(x, y, Some(color));
            }
            _ => return Err(self.err(ErrorCode::ArgumentMismatch)),
        }
        self.refresh_graphics_window()
    }

    fn execute_scale(&mut self, args: &str) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        if args.trim().is_empty() {
            return self.graphics.set_scale(None);
        }
        let nums = self.eval_numbers(args)?;
        if nums.len() < 4 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let border = nums.get(4).copied().unwrap_or(0.0) as i32;
        self.graphics
            .set_scale(Some((nums[0], nums[1], nums[2], nums[3], border)))
    }

    fn execute_graph_range(&mut self, args: &str) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        if args.trim().is_empty() {
            return self.graphics.set_graph_range(None);
        }
        let nums = self.eval_numbers(args)?;
        if nums.len() != 4 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        self.graphics
            .set_graph_range(Some((nums[0], nums[1], nums[2], nums[3])))
    }

    fn execute_cross_at(&mut self, args: &str) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        let parts = split_arguments(args);
        if args.trim().is_empty() {
            return self.graphics.set_cross_at(None);
        }
        if parts.len() != 2 || parts.iter().any(|part| part.trim().is_empty()) {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let x = self.eval_number(&parts[0])?;
        let y = self.eval_number(&parts[1])?;
        self.graphics.set_cross_at(Some((x, y)))
    }

    fn execute_xaxis(&mut self, args: &str) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        let parts = split_arguments(args);
        if parts.len() > 6 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let explicit_tic = parts
            .first()
            .filter(|part| !part.trim().is_empty())
            .map(|part| self.eval_number(part))
            .transpose()?;
        let force_scientific_labels = parts
            .first()
            .is_some_and(|part| axis_tics_token_is_scientific(part));
        let (scale_xmin, scale_xmax, _, _) = self.graphics.scale_bounds();
        let (xmin, xmax, explicit_range) =
            self.axis_range_from_optional_pair(&parts, 1, 2, scale_xmin, scale_xmax)?;
        let side = self.eval_axis_side_code(&parts, 3)?;
        let orientation = self.eval_axis_orientation(&parts, 4)?;
        let subdivisions = self.eval_axis_subdivisions(&parts, 5)?;
        let tic = explicit_tic
            .unwrap_or_else(|| self.graphics.x_axis_auto_spacing(xmin, xmax, orientation));
        self.graphics.draw_x_axis(
            tic,
            xmin,
            xmax,
            explicit_range,
            side,
            orientation,
            force_scientific_labels,
            subdivisions,
        )?;
        self.refresh_graphics_window()
    }

    fn execute_yaxis(&mut self, args: &str) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        let parts = split_arguments(args);
        if parts.len() > 5 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let explicit_tic = parts
            .first()
            .filter(|part| !part.trim().is_empty())
            .map(|part| self.eval_number(part))
            .transpose()?;
        let force_scientific_labels = parts
            .first()
            .is_some_and(|part| axis_tics_token_is_scientific(part));
        let (_, _, scale_ymin, scale_ymax) = self.graphics.scale_bounds();
        let (ymin, ymax, explicit_range) =
            self.axis_range_from_optional_pair(&parts, 1, 2, scale_ymin, scale_ymax)?;
        let side = self.eval_axis_side_code(&parts, 3)?;
        let subdivisions = self.eval_axis_subdivisions(&parts, 4)?;
        let tic = explicit_tic.unwrap_or_else(|| self.graphics.y_axis_auto_spacing(ymin, ymax));
        self.graphics.draw_y_axis(
            tic,
            ymin,
            ymax,
            explicit_range,
            side,
            force_scientific_labels,
            subdivisions,
        )?;
        self.refresh_graphics_window()
    }

    fn eval_axis_side_code(&mut self, parts: &[String], index: usize) -> BasicResult<i32> {
        let side = self.eval_optional_number_or_default(parts, index, 0.0)?;
        if !side.is_finite() {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        if side < 0.0 {
            return Ok(-1);
        }
        if side == 0.0 || side == 1.0 {
            return Ok(side as i32);
        }
        Err(self.err(ErrorCode::InvalidArgument))
    }

    fn eval_axis_orientation(&mut self, parts: &[String], index: usize) -> BasicResult<i32> {
        let value = self.eval_optional_number_or_default(parts, index, 0.0)?;
        if value == 0.0 || value == 1.0 || value == 2.0 {
            Ok(value as i32)
        } else {
            Err(self.err(ErrorCode::InvalidArgument))
        }
    }

    fn eval_axis_subdivisions(&mut self, parts: &[String], index: usize) -> BasicResult<i32> {
        let value = self.eval_optional_number_or_default(parts, index, 1.0)?;
        if !value.is_finite() {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let rounded = value.round();
        if (value - rounded).abs() > 1e-9 || rounded < 1.0 {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        Ok(rounded as i32)
    }

    fn execute_graph(&mut self, args: &str) -> BasicResult<()> {
        let parts = split_arguments(args);
        if parts.is_empty() || parts.len() > 2 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        self.ensure_graphics_window()?;
        let expr_source = self.resolve_graph_expression(&parts[0])?;
        let compiled = compile_expression(&expr_source)?;
        if !expression_uses_numeric_variable(&compiled, "X") {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let (xmin, xmax, ymin, ymax) = self.graphics.graph_plot_bounds()?;
        let span_x = xmax - xmin;
        if !span_x.is_finite() || span_x <= 0.0 {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let step = if let Some(raw_step) = parts.get(1).filter(|part| !part.trim().is_empty()) {
            let step = self.eval_number(raw_step)?;
            if !step.is_finite() || step <= 0.0 {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            step.min(span_x)
        } else {
            span_x
                / self
                    .graphics
                    .graph_effective_pixel_width(xmin, xmax, ymin)
                    .max(1) as f64
        };

        let previous_x = self.numeric_variables.get("X").copied();
        let mut type_mismatch_found = false;
        let mut stroke = GraphStroke::default();
        let bounds = (xmin, xmax, ymin, ymax);
        let segments = (span_x / step).ceil().max(1.0) as usize;
        let mut x_prev = xmin;
        let mut y_prev = self.eval_graph_y(&compiled, x_prev, &mut type_mismatch_found);
        let mut valid_prev = y_prev.is_some();
        for i in 1..=segments {
            let x_curr = if i == segments {
                xmax
            } else {
                xmin + i as f64 * step
            };
            let y_curr = self.eval_graph_y(&compiled, x_curr, &mut type_mismatch_found);
            let valid_curr = y_curr.is_some();
            match (y_prev, y_curr) {
                (Some(prev_y), Some(curr_y)) if valid_prev && valid_curr => {
                    let x_mid = 0.5 * (x_prev + x_curr);
                    let y_mid = self.eval_graph_y(&compiled, x_mid, &mut type_mismatch_found);
                    if graph_is_discontinuity_bridge(prev_y, curr_y, y_mid, ymin, ymax) {
                        stroke.restart();
                    } else if y_mid.is_none() {
                        let (lx, ly) = self.refine_graph_valid_endpoint(
                            &compiled,
                            x_prev,
                            prev_y,
                            x_mid,
                            &mut type_mismatch_found,
                        );
                        let (rx, ry) = self.refine_graph_valid_endpoint(
                            &compiled,
                            x_curr,
                            curr_y,
                            x_mid,
                            &mut type_mismatch_found,
                        );
                        self.draw_graph_segment_clipped(
                            x_prev,
                            prev_y,
                            lx,
                            ly,
                            bounds,
                            &mut stroke,
                        );

                        stroke.restart();
                        self.draw_graph_segment_clipped(
                            rx,
                            ry,
                            x_curr,
                            curr_y,
                            bounds,
                            &mut stroke,
                        );
                    } else {
                        self.draw_graph_segment_clipped(
                            x_prev,
                            prev_y,
                            x_curr,
                            curr_y,
                            bounds,
                            &mut stroke,
                        );
                    }
                }
                (Some(prev_y), None) if valid_prev => {
                    let (bx, by) = self.refine_graph_valid_endpoint(
                        &compiled,
                        x_prev,
                        prev_y,
                        x_curr,
                        &mut type_mismatch_found,
                    );
                    self.draw_graph_segment_clipped(x_prev, prev_y, bx, by, bounds, &mut stroke);
                    stroke.restart();
                }
                (None, Some(curr_y)) if valid_curr => {
                    let (bx, by) = self.refine_graph_valid_endpoint(
                        &compiled,
                        x_curr,
                        curr_y,
                        x_prev,
                        &mut type_mismatch_found,
                    );
                    stroke.restart();
                    self.draw_graph_segment_clipped(bx, by, x_curr, curr_y, bounds, &mut stroke);
                }
                _ => {}
            }
            x_prev = x_curr;
            y_prev = y_curr;
            valid_prev = valid_curr;
        }
        if let Some(value) = previous_x {
            self.numeric_variables.insert("X".to_string(), value);
        } else {
            self.numeric_variables.remove("X");
        }
        if type_mismatch_found {
            return Err(self.err(ErrorCode::TypeMismatch));
        }
        self.refresh_graphics_window()
    }

    fn eval_optional_number_or_default(
        &mut self,
        parts: &[String],
        index: usize,
        default: f64,
    ) -> BasicResult<f64> {
        let Some(part) = parts.get(index) else {
            return Ok(default);
        };
        if part.trim().is_empty() {
            Ok(default)
        } else {
            self.eval_number(part)
        }
    }

    fn axis_range_from_optional_pair(
        &mut self,
        parts: &[String],
        first_index: usize,
        second_index: usize,
        default_min: f64,
        default_max: f64,
    ) -> BasicResult<(f64, f64, bool)> {
        let first = parts
            .get(first_index)
            .map(|part| part.trim())
            .unwrap_or_default();
        let second = parts
            .get(second_index)
            .map(|part| part.trim())
            .unwrap_or_default();
        match (first.is_empty(), second.is_empty()) {
            (true, true) => Ok((default_min, default_max, false)),
            (false, false) => Ok((self.eval_number(first)?, self.eval_number(second)?, true)),
            _ => Err(self.err(ErrorCode::ArgumentMismatch)),
        }
    }

    fn resolve_graph_expression(&mut self, expr: &str) -> BasicResult<String> {
        let raw = expr.trim();
        if raw.is_empty() {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        if raw.starts_with('"') || raw.contains('$') {
            let value = self.eval_value(raw)?;
            let text = value.into_string()?.trim().to_string();
            if text.is_empty() {
                return Err(self.err(ErrorCode::InvalidArgument));
            }
            Ok(text)
        } else {
            Ok(raw.to_string())
        }
    }

    fn eval_graph_y(&mut self, expr: &Expr, x: f64, type_mismatch_found: &mut bool) -> Option<f64> {
        self.numeric_variables.insert("X".to_string(), x);
        match eval_compiled(self, expr) {
            Ok(Value::Number(value)) => value.is_finite().then_some(value),
            Ok(Value::Str(_) | Value::ArrayRef(_)) => {
                *type_mismatch_found = true;
                None
            }
            Err(_) => None,
        }
    }

    fn refine_graph_valid_endpoint(
        &mut self,
        expr: &Expr,
        x_valid: f64,
        y_valid: f64,
        x_invalid: f64,
        type_mismatch_found: &mut bool,
    ) -> (f64, f64) {
        let mut lx = x_valid;
        let mut ly = y_valid;
        let mut rx = x_invalid;
        for _ in 0..24 {
            let mx = 0.5 * (lx + rx);
            if mx == lx || mx == rx {
                break;
            }
            if let Some(my) = self.eval_graph_y(expr, mx, type_mismatch_found) {
                lx = mx;
                ly = my;
            } else {
                rx = mx;
            }
        }
        (lx, ly)
    }

    fn draw_graph_segment_clipped(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        bounds: (f64, f64, f64, f64),
        stroke: &mut GraphStroke,
    ) {
        let (xmin, xmax, ymin, ymax) = bounds;
        let clipped = clip_graph_segment(x0, y0, x1, y1, xmin, xmax, ymin, ymax);
        stroke.segment(&mut self.graphics, clipped);
    }

    fn apply_font_background_mode(&mut self, arg: &str) -> BasicResult<()> {
        match arg.trim().to_ascii_uppercase().as_str() {
            "" => Ok(()),
            "TRANSPARENT" => {
                self.graphics.set_text_transparent(true);
                Ok(())
            }
            "OPAQUE" => {
                self.graphics.set_text_transparent(false);
                Ok(())
            }
            _ => Err(self.err(ErrorCode::ArgumentMismatch)),
        }
    }

    fn execute_gprint(&mut self, args: &str) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        self.execute_print_to(args, PrintDestination::Graphics)?;
        self.refresh_graphics_window()
    }

    fn execute_label(&mut self, args: &str) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        let parts = split_arguments(args);
        if !(1..=3).contains(&parts.len()) {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let text = self.eval_value(&parts[0])?.into_string()?;
        let ink = parts.get(1).map(|s| self.eval_color(s)).transpose()?;
        let paper = self.eval_optional_paper_color(&parts, 2)?;
        self.graphics.label(&text, ink, paper);
        self.refresh_graphics_window()
    }

    fn execute_sprite(&mut self, args: &str) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        let upper = args.to_ascii_uppercase();
        if starts_keyword(&upper, "DEL") {
            let (body, alpha) = compile_alpha_clause(args[3..].trim())?;
            if alpha.is_some() {
                return Err(self.err(ErrorCode::ArgumentMismatch));
            }
            let id = self.eval_number(body)? as i32;
            self.graphics.sprite_delete(id);
            return Ok(());
        }
        if starts_keyword(&upper, "MOVE") {
            let (body, alpha) = compile_alpha_clause(args[4..].trim())?;
            let nums = split_arguments(body);
            if !(3..=4).contains(&nums.len()) {
                return Err(self.err(ErrorCode::ArgumentMismatch));
            }
            let id = self.eval_number(&nums[0])? as i32;
            let x = self.eval_number(&nums[1])?;
            let y = self.eval_number(&nums[2])?;
            let transparent = nums.get(3).map(|s| self.eval_color(s)).transpose()?;
            let alpha = alpha
                .as_ref()
                .map(|expr| self.eval_alpha(expr))
                .transpose()?;
            self.graphics
                .sprite_move_with_alpha(id, x, y, transparent, alpha)?;
            return self.refresh_graphics_window();
        }
        let hittest = starts_keyword(&upper, "HITTEST");
        let body = if hittest { args[7..].trim() } else { args };
        let (body, alpha) = compile_alpha_clause(body)?;
        if hittest && alpha.is_some() {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let parts = split_arguments(body);
        if !(3..=5).contains(&parts.len()) {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        // Take the image snapshot before coordinates can change a variable.
        // Preserve the original error order: evaluating the source and its
        // indexes comes first, but malformed pixels are reported after ALPHA.
        let source = self.cached_expression(&parts[0])?;
        let sprite = if let Some(name) = crate::expr::direct_string_variable_name(&source) {
            self.string_variables.sprite(name)
        } else if let Some((name, args)) = crate::expr::string_array_access(&source) {
            crate::expr::with_array_indexes(self, args, |vm, indexes| {
                let (cells, flat) = vm.string_array_cell(name, indexes)?;
                Ok(cells.sprite(flat))
            })
            .map_err(|e| self.with_current_line(e))?
        } else {
            let value = eval_compiled(self, &source).map_err(|e| self.with_current_line(e))?;
            SpriteImage::decode(&value.into_string()?)
        };
        let x = self.eval_number(&parts[1])?;
        let y = self.eval_number(&parts[2])?;
        let transparent = parts
            .get(3)
            .filter(|key| parts.len() != 5 || !key.is_empty())
            .map(|s| self.eval_color(s))
            .transpose()?;
        let id = parts
            .get(4)
            .map(|s| self.eval_number(s).map(|n| n as i32))
            .transpose()?;
        let alpha = match &alpha {
            Some(expr) => self.eval_alpha(expr)?,
            None => 1.0,
        };
        self.graphics
            .draw_sprite_image(sprite?, x, y, transparent, id, hittest, alpha)?;
        if hittest {
            Ok(())
        } else {
            self.refresh_graphics_window()
        }
    }

    fn execute_bsave(&mut self, args: &str) -> BasicResult<()> {
        self.ensure_graphics_window()?;
        let parts = split_arguments(args);
        if parts.is_empty() {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let path = self.resolve_png_path_expr(&parts[0])?;
        let path = self.resolve_packed_file(path, FileMode::Output)?;
        if parts.len() == 1 {
            self.graphics.save_png(&path)
        } else {
            let screen = self.eval_value(&parts[1])?.into_string()?;
            Graphics::save_gscr_png(&screen, &path)
        }
    }

    fn execute_bload(&mut self, args: &str) -> BasicResult<()> {
        let (args, rgba) = match file_syntax_separator(args, "AS") {
            Some(pos) if args[pos + 2..].trim().eq_ignore_ascii_case("RGBA") => {
                (&args[..pos], true)
            }
            Some(_) => return Err(self.err(ErrorCode::Syntax)),
            None => (args, false),
        };
        let parts = split_arguments(args);
        if parts.is_empty() || (rgba && (parts.len() != 2 || parts[1].is_empty())) {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let path = self.resolve_png_path_expr(&parts[0])?;
        let path = self.resolve_packed_file(path, FileMode::Input)?;
        if !path.exists() {
            return Err(self.err(ErrorCode::FileNotFound));
        }
        let gscr = if rgba {
            Graphics::load_png_to_gscr_rgba(&path)?
        } else {
            Graphics::load_png_to_gscr(&path)?
        };
        if parts.len() == 1 {
            self.graphics.restore_screen(&gscr)?;
            self.graphics_window_suppressed = false;
            self.present_graphics_window()
        } else {
            self.assign(&parts[1], Value::string(gscr))
        }
    }

    fn execute_merge(&mut self, args: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let parts = split_arguments(args);
        if parts.is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }
        let path = self.resolve_bas_path_expr(&parts[0])?;
        let text = read_validated_program_text(&path)?;
        let text = self.normalize_merged_program_text(&text)?;
        let old_lines = self.line_numbers_cache.clone();
        if self.run_depth != 0 && self.active_line_plan.is_none() {
            self.active_line_plan = self.retain_current_line();
        }
        // Capture suspended callers before their source can be replaced. This
        // work belongs to MERGE; ordinary GOSUB calls keep their small frames.
        let saved_returns: Vec<_> = self
            .gosub_stack
            .iter()
            .enumerate()
            .filter(|(_, frame)| frame.return_plan.is_none())
            .filter_map(|(index, frame)| {
                let line = *old_lines.get(frame.return_cursor.line_idx)?;
                Some((index, self.retain_stored_line(line)?))
            })
            .collect();
        self.program.merge_text(&text)?;
        for (index, plan) in saved_returns {
            self.gosub_stack[index].return_plan = Some(plan);
        }
        if let Some(state) = self.debugger_state.as_mut() {
            for scope in &mut state.control_scopes {
                scope.preserve_return_plans(&self.gosub_stack);
            }
        }
        self.refresh_identifier_case_from_program();
        self.rebuild_data();
        self.data_pointer = 0;
        self.rebuild_command_cache();
        if self.run_depth != 0 {
            self.relocate_merge_control(&old_lines);
            // The current line's decoded tail survives even if MERGE removes
            // its stored source. Its successor is selected by BASIC line number.
            if let Some(line) = self.current_line {
                cursor.line_idx = self.merge_line_index(line);
            }
        }
        self.ensure_routine_catalog()?;
        self.expression_cache.clear();
        self.invalidate_continuation_after_program_change();
        Ok(())
    }

    fn merge_line_index(&self, line: i32) -> usize {
        self.line_numbers_cache
            .partition_point(|number| *number < line)
    }

    fn relocate_merge_control(&mut self, old_lines: &[i32]) {
        let new_lines = &self.line_numbers_cache;
        let relocate = |cursor: &mut Cursor| {
            if cursor.line_idx == usize::MAX {
                return;
            }
            let Some(line) = old_lines.get(cursor.line_idx) else {
                cursor.line_idx = new_lines.len();
                cursor.cmd_idx = 0;
                return;
            };
            cursor.line_idx = new_lines.partition_point(|number| number < line);
            if new_lines.get(cursor.line_idx) != Some(line) {
                cursor.cmd_idx = 0;
            }
        };
        for frame in &mut self.for_stack {
            relocate(&mut frame.resume);
        }
        for frame in &mut self.while_stack {
            relocate(&mut frame.header);
            relocate(&mut frame.resume);
        }
        for frame in &mut self.if_stack {
            relocate(frame);
        }
        for frame in &mut self.gosub_stack {
            if let Some(plan) = &frame.return_plan {
                frame.return_cursor.line_idx =
                    new_lines.partition_point(|number| *number < plan.line);
            } else {
                relocate(&mut frame.return_cursor);
            }
        }
        if let Some(cursor) = &mut self.pending_if_branch {
            relocate(cursor);
        }
        if let Some(error) = &mut self.last_error {
            if let Some(plan) = &error.plan {
                let index = new_lines.partition_point(|number| *number < plan.line);
                error.retry.line_idx = index;
                error.next.line_idx = index;
            } else {
                relocate(&mut error.retry);
                relocate(&mut error.next);
            }
        }
        if let Some(flow) = self
            .procedural_errors
            .as_mut()
            .and_then(|state| state.root_flow.as_mut())
        {
            for frame in &mut flow.for_stack {
                relocate(&mut frame.resume);
            }
            for frame in &mut flow.while_stack {
                relocate(&mut frame.header);
                relocate(&mut frame.resume);
            }
            for frame in &mut flow.if_stack {
                relocate(frame);
            }
            for frame in &mut flow.gosub_stack {
                if let Some(plan) = &frame.return_plan {
                    frame.return_cursor.line_idx =
                        new_lines.partition_point(|number| *number < plan.line);
                } else {
                    relocate(&mut frame.return_cursor);
                }
            }
            if let Some(cursor) = &mut flow.pending_if_branch {
                relocate(cursor);
            }
        }
        if let Some((cursor, _)) = &mut self.pause_deadline {
            relocate(cursor);
        }
        for (cursor, _) in &mut self.pending_sounds {
            // A suspended SOUND resumes its retained caller even if MERGE
            // deletes that stored line. Preserve its command within that plan.
            let command = cursor.cmd_idx;
            relocate(cursor);
            cursor.cmd_idx = command;
        }
        if let Some(state) = self.debugger_state.as_mut() {
            for (cursor, _) in &mut state.resume_guards {
                relocate(cursor);
            }
            if let Some((cursor, _)) = &mut state.resume_relocated {
                relocate(cursor);
            }
            for scope in &mut state.control_scopes {
                scope.relocate(&relocate, &|line| {
                    new_lines.partition_point(|number| *number < line)
                });
            }
        }
    }

    fn execute_chain(&mut self, args: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let parts = split_arguments(args);
        if parts.is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }
        let path = self.resolve_bas_path_expr(&parts[0])?;
        let entry = self.prepare_transfer_entry(parts.get(1))?;
        self.load_file_preserving_runtime(&path)?;
        let entry = self.resolve_transfer_entry(entry)?;
        let line_idx = if let Some(line) = entry {
            self.line_index(line)
                .ok_or_else(|| self.err(ErrorCode::TargetLineNotFound))?
        } else {
            0
        };
        *cursor = Cursor {
            line_idx,
            cmd_idx: 0,
        };
        if let Some(line) = entry {
            self.validate_function_jump(line, cursor, false)
                .map_err(|error| error.at_line(line))?;
        }
        self.reset_control_for_chain();
        self.restart_run_loop = true;
        Ok(())
    }

    fn execute_chain_merge(&mut self, args: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let parts = split_arguments(args);
        if parts.is_empty() {
            return Err(self.err(ErrorCode::Syntax));
        }
        let path = self.resolve_bas_path_expr(&parts[0])?;
        let entry = self.prepare_transfer_entry(parts.get(1))?;
        let text = read_validated_program_text(&path)?;
        let text = self.normalize_merged_program_text(&text)?;
        let mut deletions = Vec::new();
        for part in parts.iter().skip(2) {
            let trimmed = part.trim();
            if starts_keyword(&trimmed.to_ascii_uppercase(), "DELETE") {
                let range = trimmed[6..].trim();
                let pair = if range
                    .bytes()
                    .any(|ch| ch.is_ascii_alphabetic() || ch == b'_')
                {
                    if let Some((start, end)) = range.split_once('-') {
                        let start =
                            self.line_reference(start, true, ErrorCode::InvalidLineNumber)?;
                        let end = self.line_reference(end, true, ErrorCode::InvalidLineNumber)?;
                        (start.min(end), start.max(end))
                    } else {
                        let line =
                            self.line_reference(range, true, ErrorCode::InvalidLineNumber)?;
                        (line, line)
                    }
                } else {
                    parse_delete_range(range)?
                };
                deletions.push(pair);
            }
        }
        for (start, end) in deletions {
            self.program.delete_range(start, end);
            self.remove_program_breakpoints(start, end);
            self.invalidate_continuation_after_program_change();
        }
        self.program.merge_text(&text)?;
        self.refresh_identifier_case_from_program();
        self.rebuild_data();
        self.data_pointer = 0;
        self.rebuild_command_cache();
        self.ensure_routine_catalog()?;
        self.expression_cache.clear();
        let entry = self.resolve_transfer_entry(entry)?;
        let line_idx = if let Some(line) = entry {
            self.line_index(line)
                .ok_or_else(|| self.err(ErrorCode::TargetLineNotFound))?
        } else {
            0
        };
        *cursor = Cursor {
            line_idx,
            cmd_idx: 0,
        };
        if let Some(line) = entry {
            self.validate_function_jump(line, cursor, false)
                .map_err(|error| error.at_line(line))?;
        }
        self.reset_control_for_chain();
        self.restart_run_loop = true;
        Ok(())
    }

    fn prepare_transfer_entry(
        &mut self,
        source: Option<&String>,
    ) -> BasicResult<Option<TransferEntry>> {
        let Some(source) = source else {
            return Ok(None);
        };
        let label =
            crate::labels::label_identifier(source.trim()).then(|| source.trim().to_string());
        let numeric = self.eval_number(source).map(|value| value as i32);
        if label.is_none() {
            return numeric.map(|line| {
                Some(TransferEntry {
                    label: None,
                    numeric: Ok(line),
                })
            });
        }
        Ok(Some(TransferEntry { label, numeric }))
    }

    fn resolve_transfer_entry(&mut self, entry: Option<TransferEntry>) -> BasicResult<Option<i32>> {
        let Some(entry) = entry else { return Ok(None) };
        if let Some(name) = entry.label {
            if let Some(line) = self.known_label(&name, true)? {
                return Ok(Some(line));
            }
        }
        entry.numeric.map(Some)
    }

    fn load_file_preserving_runtime(&mut self, path: &Path) -> BasicResult<()> {
        let text = read_validated_program_text(path)?;
        self.program.load_text(&text)?;
        self.clear_command_caches();
        self.program_dir = path.parent().map(Path::to_path_buf);
        self.refresh_identifier_case_from_program();
        self.functions.clear();
        self.immediate_functions.clear();
        self.single_line_function_cache.clear();
        self.clear_sub_catalog();
        self.fn_line_owner.clear();
        self.sub_line_owner.clear();
        self.rebuild_data();
        self.data_pointer = 0;
        self.rebuild_command_cache();
        self.ensure_routine_catalog()?;
        self.expression_cache.clear();
        self.invalidate_continuation_after_program_change();
        Ok(())
    }

    fn reset_control_for_chain(&mut self) {
        self.reset_audio();
        self.program_transfer_generation = self.program_transfer_generation.wrapping_add(1);
        self.for_stack.clear();
        self.while_stack.clear();
        self.if_stack.clear();
        self.gosub_stack.clear();
        self.active_line_plan = None;
        self.return_line_plan = None;
        self.if_gosub_base = 0;
        self.pending_if_branch = None;
        self.timers.clear();
        self.symbolic_callbacks.clear();
        self.timer_isr_stack.clear();
        self.timer_isr_markers.clear();
        self.current_interrupt_priority = -1;
        self.mouse_handlers.clear();
        self.mouse_event_queue.clear();
        self.mouse_wheel_event = None;
        self.mouse_event_consumed = false;
        self.handling_mouse_event = false;
        self.interrupts_enabled = true;
        self.error_handler_line = None;
        self.root_label_handler = None;
        self.error_resume_next = false;
        self.handling_error = false;
        self.routine_error_depth = 0;
        self.procedural_errors = None;
        self.last_error = None;
        self.stopped_cursor = None;
        self.pause_deadline = None;
        self.end_requested = false;
        self.function_return_requested = false;
        self.sub_return_requested = false;
        self.repeat_current_command = false;
        self.restart_run_loop = false;
        if let Some(state) = self.debugger_state.as_mut() {
            state.resume_guards.clear();
            state.resume_relocated = None;
            state.mouse_isr_markers.clear();
            state.active_routines.clear();
            state.control_scopes.clear();
        }
    }

    fn jump_to(&mut self, target_expr: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let line = self.line_reference(target_expr, false, ErrorCode::InvalidLineNumber)?;
        self.jump_to_line_checked(line, cursor, false)
    }

    fn jump_to_gosub(&mut self, target_expr: &str, cursor: &mut Cursor) -> BasicResult<()> {
        let line = self.line_reference(target_expr, false, ErrorCode::InvalidLineNumber)?;
        self.jump_to_line_checked(line, cursor, true)
    }

    fn jump_to_line(&mut self, line: i32, cursor: &mut Cursor) -> BasicResult<()> {
        self.jump_to_line_checked(line, cursor, false)
    }

    fn jump_to_line_checked(
        &mut self,
        line: i32,
        cursor: &mut Cursor,
        allow_function_subroutine: bool,
    ) -> BasicResult<()> {
        self.jump_to_cached_line_checked(line, None, cursor, allow_function_subroutine)
    }

    fn jump_to_cached_line_checked(
        &mut self,
        line: i32,
        cached_target: Option<&Cursor>,
        cursor: &mut Cursor,
        allow_function_subroutine: bool,
    ) -> BasicResult<()> {
        let target = if let Some(target) = cached_target
            .filter(|target| self.line_numbers_cache.get(target.line_idx) == Some(&line))
        {
            target.clone()
        } else {
            let Some(index) = self.line_index(line) else {
                return Err(self.err(ErrorCode::TargetLineNotFound));
            };
            Cursor {
                line_idx: index,
                cmd_idx: 0,
            }
        };
        if self.can_fast_jump_to_line(line) {
            if target == *cursor {
                self.repeat_current_command = true;
            }
            *cursor = target;
            return Ok(());
        }
        self.validate_function_jump(line, &target, allow_function_subroutine)?;
        // GOSUB suspends the caller's blocks. Non-returning jumps reconcile
        // only the current call's blocks, never those of suspended callers.
        if !allow_function_subroutine && !self.if_stack.is_empty() {
            self.reconcile_if_stack_for_jump(&target)?;
        }
        if target == *cursor {
            self.repeat_current_command = true;
        }
        *cursor = target;
        Ok(())
    }

    fn can_fast_jump_to_line(&self, line: i32) -> bool {
        self.if_stack.is_empty()
            && self.active_functions.is_empty()
            && self.active_subs.is_empty()
            && self.fn_line_owner.get(&line).is_none()
            && self.sub_line_owner.get(&line).is_none()
    }

    fn jump_to_line_unchecked(&mut self, line: i32, cursor: &mut Cursor) -> BasicResult<()> {
        let Some(index) = self.line_index(line) else {
            return Err(self.err(ErrorCode::TargetLineNotFound));
        };
        *cursor = Cursor {
            line_idx: index,
            cmd_idx: 0,
        };
        Ok(())
    }

    fn jump_to_line_for_resume(&mut self, line: i32, cursor: &mut Cursor) -> BasicResult<()> {
        let Some(index) = self.line_index(line) else {
            return Err(self.err(ErrorCode::TargetLineNotFound));
        };
        let target = Cursor {
            line_idx: index,
            cmd_idx: 0,
        };
        if let Some(owner) = self.function_for_line(line) {
            if self.active_function_name() != Some(owner) {
                return Err(self.err(ErrorCode::InvalidTargetLine));
            }
        }
        if let Some(owner) = self.sub_for_line(line) {
            if self.active_sub_name() != Some(owner) {
                return Err(self.err(ErrorCode::InvalidTargetLine));
            }
        }
        self.reconcile_if_stack_for_jump(&target)?;
        *cursor = target;
        Ok(())
    }

    fn handle_runtime_error(
        &mut self,
        err: BasicError,
        cursor: &mut Cursor,
        retry: Cursor,
        next: Cursor,
    ) -> BasicResult<()> {
        if let Some(index) = self
            .routine_error_scopes()
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, scope)| {
                (!scope.active && (scope.handler_line.is_some() || scope.resume_next))
                    .then_some(index)
            })
        {
            if index + 1 != self.routine_error_depth {
                // Let normal call cleanup restore locals, aliases and control
                // stacks. The owning caller catches its CALL/expression below.
                return Err(err);
            }
            let plan = self.retain_current_line();
            let state = RuntimeErrorState {
                number: basic_error_number(&err),
                line: err.line.or(self.current_line).unwrap_or(0),
                retry,
                next: if plan.is_some() {
                    next
                } else {
                    self.cursor_after_cached_command(next)
                },
                plan,
            };
            self.last_error = Some(state.clone());
            let scope = &mut self.procedural_errors.as_mut().unwrap().scopes[index];
            if scope.resume_next {
                *cursor = state.next;
                self.return_line_plan = state.plan;
                // Automatic continuation retains ERR/ERL but does not activate
                // an error handler or create a continuation for RESUME.
                return Ok(());
            }
            scope.error = Some(state.clone());
            let handler = scope.handler_line.unwrap();
            scope.active = true;
            let flow = self.capture_routine_error_flow();
            self.procedural_errors.as_mut().unwrap().scopes[index].flow = Some(flow);
            self.jump_to_line_unchecked(handler, cursor)?;
            return Ok(());
        }
        if !self.active_subs.is_empty() || !self.active_functions.is_empty() {
            // Root policies recover at their own CALL/expression, just like a
            // local ancestor. Let every abandoned invocation restore its
            // parameters, aliases and control stacks before dispatching there.
            return Err(err);
        }
        if err
            .detail
            .as_deref()
            .is_some_and(|detail| detail.starts_with("Error in error handler:"))
        {
            return Err(err);
        }
        let line = err.line.or(self.current_line).unwrap_or(0);
        let number = basic_error_number(&err);
        let plan = self.retain_current_line();
        self.last_error = Some(RuntimeErrorState {
            number,
            line,
            retry,
            next: if plan.is_some() {
                next
            } else {
                self.cursor_after_cached_command(next)
            },
            plan,
        });
        if self.handling_error {
            let detail = format!("Error in error handler: {}", err.message_for_basic());
            let mut error = err.with_detail(detail);
            if error.source_path.is_none() {
                error.line = None;
            }
            return Err(error);
        }
        if self.error_resume_next {
            if let Some(state) = &self.last_error {
                *cursor = state.next.clone();
                self.return_line_plan = state.plan.clone();
            }
            self.handling_error = false;
            return Ok(());
        }
        if let Some(handler) = self.error_handler_line {
            let handler = if let Some(name) = &self.root_label_handler {
                *self
                    .line_labels
                    .get(&("root".to_string(), name.to_ascii_uppercase()))
                    .ok_or_else(|| {
                        BasicError::new(ErrorCode::TargetLineNotFound)
                            .with_detail(format!("Undefined label '{name}' in scope root"))
                            .at_line(line)
                    })?
            } else {
                handler
            };
            self.handling_error = true;
            let flow = self.capture_routine_error_flow();
            self.procedural_errors
                .get_or_insert_with(Box::default)
                .root_flow = Some(flow);
            self.jump_to_line_unchecked(handler, cursor)?;
            return Ok(());
        }
        Err(err)
    }

    fn validate_function_jump(
        &self,
        line: i32,
        _target: &Cursor,
        allow_function_subroutine: bool,
    ) -> BasicResult<()> {
        let target_owner = self.function_for_line(line);
        let target_sub_owner = self.sub_for_line(line);
        if let Some(active) = self.active_function_name() {
            if let Some(owner) = target_owner {
                if owner != active {
                    return Err(self.err(ErrorCode::InvalidTargetLine));
                }
                return Ok(());
            }
            if target_sub_owner.is_some() {
                return Err(self.err(ErrorCode::InvalidTargetLine));
            }
            if allow_function_subroutine {
                return Ok(());
            }
            return Err(self.err(ErrorCode::InvalidTargetLine));
        }
        if let Some(active) = self.active_sub_name() {
            if let Some(owner) = target_sub_owner {
                if owner != active {
                    return Err(self.err(ErrorCode::InvalidTargetLine));
                }
                return Ok(());
            }
            if target_owner.is_some() {
                return Err(self.err(ErrorCode::InvalidTargetLine));
            }
            if allow_function_subroutine {
                return Ok(());
            }
            return Err(self.err(ErrorCode::InvalidTargetLine));
        }
        if target_owner.is_some() || target_sub_owner.is_some() {
            return Err(self.err(ErrorCode::InvalidTargetLine));
        }
        Ok(())
    }

    fn reconcile_if_stack_for_jump(&mut self, target: &Cursor) -> BasicResult<()> {
        let protected = self.protected_if_depth();
        if protected == self.if_stack.len() {
            return Ok(());
        }
        let mut keep = Vec::with_capacity(self.if_stack.len());
        keep.extend_from_slice(&self.if_stack[..protected]);
        for frame in self.if_stack[protected..].iter() {
            let after = self.find_after_matching_end_if(frame)?;
            if cursor_after(target, frame) && cursor_before(target, &after) {
                keep.push(frame.clone());
            }
        }
        self.if_stack = keep;
        Ok(())
    }

    fn rebuild_data(&mut self) {
        self.data.clear();
        self.data_line_starts.clear();
        for line in self.program.line_numbers() {
            if let Some(code) = self.program.get(line) {
                for command in split_commands(code) {
                    if starts_keyword(&command.trim_start().to_ascii_uppercase(), "DATA") {
                        self.data_line_starts.entry(line).or_insert(self.data.len());
                        self.data
                            .extend(parse_data_items(command.trim_start()[4..].trim()));
                    }
                }
            }
        }
    }

    fn clear_command_caches(&mut self) {
        self.line_labels.clear();
        self.label_generation = self.label_generation.wrapping_add(1);
        self.routines_prepared = false;
        self.routine_definition_skips.clear();
        self.command_cache.clear();
        self.prepared_block_lines.clear();
        self.execution_source_cache.clear();
        self.compiled_line_cache =
            Rc::from(Vec::<Rc<[Rc<CachedCommand>]>>::new().into_boxed_slice());
        self.line_index_cache.clear();
        self.line_numbers_cache = Rc::from(Vec::<i32>::new().into_boxed_slice());
        self.next_after_for_cache.clear();
        self.wend_after_while_cache.clear();
        self.next_if_branch_cache.clear();
        self.after_end_if_cache.clear();
    }

    fn rebuild_command_cache(&mut self) {
        self.clear_command_caches();
        let lines = self.program.line_numbers();
        self.line_numbers_cache = Rc::from(lines.clone().into_boxed_slice());
        let mut compiled_lines = Vec::with_capacity(lines.len());
        for (idx, line) in lines.into_iter().enumerate() {
            self.compiling_line = Some(line);
            let code = self.program.get(line).unwrap_or("");
            let command_ranges = if crate::labels::label_definition(code).is_some() {
                let leading = code.len() - code.trim_start().len();
                vec![leading..code.trim_end().len()]
            } else {
                split_command_ranges(code)
            };
            let commands: Vec<Rc<str>> = command_ranges
                .iter()
                .map(|range| Rc::<str>::from(&code[range.clone()]))
                .collect();
            let mut compiled = Vec::new();
            let mut execution_sources = Vec::new();
            let mut next_visible_statement = 0usize;
            for (command, source_range) in commands.iter().zip(command_ranges) {
                self.append_cached_commands_for_execution(
                    command.as_ref(),
                    source_range.start,
                    true,
                    &mut compiled,
                    &mut execution_sources,
                    &mut next_visible_statement,
                );
            }
            self.command_cache.insert(line, commands);
            self.execution_source_cache.insert(line, execution_sources);
            compiled_lines.push(Rc::from(compiled.into_boxed_slice()));
            self.line_index_cache.insert(line, idx);
        }
        self.compiling_line = None;
        self.prepared_block_lines = numeric_block::prepare(&mut compiled_lines, &self.line_numbers_cache);
        self.compiled_line_cache = Rc::from(compiled_lines.into_boxed_slice());
        self.rebuild_block_target_caches();
    }

    fn append_cached_commands_for_execution(
        &mut self,
        command: &str,
        command_source_start: usize,
        debugger_boundary: bool,
        compiled: &mut Vec<Rc<CachedCommand>>,
        sources: &mut Vec<ExecutionMetadata>,
        next_visible_statement: &mut usize,
    ) {
        let leading = command.len() - command.trim_start().len();
        let trimmed = command.trim();
        let trimmed_source_start = command_source_start + leading;
        let upper = trimmed.to_ascii_uppercase();
        if !first_word_is(trimmed, "IF") {
            self.append_cached_execution_leaf(
                trimmed,
                trimmed_source_start,
                debugger_boundary,
                compiled,
                sources,
                next_visible_statement,
            );
            return;
        }

        let Some((condition_source, rest)) = split_if_condition_and_rest(trimmed, &upper) else {
            self.append_cached_execution_leaf(
                trimmed,
                trimmed_source_start,
                debugger_boundary,
                compiled,
                sources,
                next_visible_statement,
            );
            return;
        };
        if rest.is_empty() {
            self.append_cached_execution_leaf(
                trimmed,
                trimmed_source_start,
                debugger_boundary,
                compiled,
                sources,
                next_visible_statement,
            );
            return;
        }
        let Ok(condition) = compile_number_expression(condition_source) else {
            self.append_cached_execution_leaf(
                trimmed,
                trimmed_source_start,
                debugger_boundary,
                compiled,
                sources,
                next_visible_statement,
            );
            return;
        };

        let (then_part, else_part) = split_else(rest);
        let rest_source_start = trimmed_source_start + trimmed.len() - rest.len();
        let guard_idx = compiled.len();
        compiled.push(Rc::new(CachedCommand::Noop));
        Self::push_visible_execution_metadata(
            sources,
            trimmed_source_start..trimmed_source_start + trimmed.len(),
            debugger_boundary,
            next_visible_statement,
        );

        self.append_cached_if_branch_for_execution(
            then_part,
            rest_source_start,
            true,
            compiled,
            sources,
            next_visible_statement,
        );
        let then_end_cmd_idx = compiled.len();

        let else_cmd_idx = if let Some(else_part) = else_part {
            let jump_idx = compiled.len();
            compiled.push(Rc::new(CachedCommand::Noop));
            sources.push(ExecutionMetadata::hidden());
            let else_start = compiled.len();
            let else_source_start = rest_source_start + rest.len() - else_part.len();
            self.append_cached_if_branch_for_execution(
                else_part,
                else_source_start,
                false,
                compiled,
                sources,
                next_visible_statement,
            );
            let end = compiled.len();
            compiled[jump_idx] = Rc::new(CachedCommand::InlineJump {
                target_cmd_idx: end,
            });
            Some(else_start)
        } else {
            None
        };
        let end_cmd_idx = compiled.len();
        let false_cmd_idx = else_cmd_idx.unwrap_or(end_cmd_idx);
        let then_fast = compiled[guard_idx + 1..then_end_cmd_idx]
            .iter()
            .all(|command| command.is_fast_inline_leaf());
        let else_fast = else_cmd_idx.is_none_or(|start| {
            compiled[start..end_cmd_idx]
                .iter()
                .all(|command| command.is_fast_inline_leaf())
        });
        compiled[guard_idx] = Rc::new(CachedCommand::InlineIfGuard {
            condition: Rc::new(condition),
            false_cmd_idx,
            then_end_cmd_idx,
            else_cmd_idx,
            end_cmd_idx,
            then_fast,
            else_fast,
        });
        debug_assert_eq!(compiled.len(), sources.len());
    }

    fn append_cached_if_branch_for_execution(
        &mut self,
        branch: &str,
        branch_source_start: usize,
        is_then_branch: bool,
        compiled: &mut Vec<Rc<CachedCommand>>,
        sources: &mut Vec<ExecutionMetadata>,
        next_visible_statement: &mut usize,
    ) {
        let subcommand_ranges = split_command_ranges(branch);
        let mut start = 0usize;
        if let Some(first_range) = subcommand_ranges.first() {
            let first = &branch[first_range.clone()];
            if first.parse::<i32>().is_ok() || crate::labels::label_identifier(first) {
                let goto = format!("GOTO {first}");
                compiled.push(Rc::new(self.compile_cached_command(&goto)));
                Self::push_visible_execution_metadata(
                    sources,
                    branch_source_start + first_range.start..branch_source_start + first_range.end,
                    true,
                    next_visible_statement,
                );
                if is_then_branch {
                    return;
                }
                start = 1;
            }
        }
        for (idx, source_range) in subcommand_ranges.iter().enumerate().skip(start) {
            let command = &branch[source_range.clone()];
            let command_source_start = branch_source_start + source_range.start;
            // Python executes a non-final inline GOSUB as a nested call so the
            // selected clause resumes locally. This distinction is observable
            // when the call follows a MERGE.
            let inline_sub_call = idx + 1 < subcommand_ranges.len()
                && (first_word_is(command, "GOSUB")
                    || (first_word_is(command, "ON")
                        && command.to_ascii_uppercase().contains(" GOSUB ")));
            if inline_sub_call {
                compiled.push(Rc::new(
                    self.symbolic_command(command, true)
                        .unwrap_or_else(|| CachedCommand::InlineSubCall(Rc::<str>::from(command))),
                ));
                Self::push_visible_execution_metadata(
                    sources,
                    command_source_start..command_source_start + command.len(),
                    true,
                    next_visible_statement,
                );
            } else {
                self.append_cached_commands_for_execution(
                    command,
                    command_source_start,
                    true,
                    compiled,
                    sources,
                    next_visible_statement,
                );
            }
        }
    }

    fn append_cached_execution_leaf(
        &mut self,
        command: &str,
        command_source_start: usize,
        debugger_boundary: bool,
        compiled: &mut Vec<Rc<CachedCommand>>,
        sources: &mut Vec<ExecutionMetadata>,
        next_visible_statement: &mut usize,
    ) {
        compiled.push(Rc::new(self.compile_cached_command(command)));
        Self::push_visible_execution_metadata(
            sources,
            command_source_start..command_source_start + command.len(),
            debugger_boundary,
            next_visible_statement,
        );
    }

    fn push_visible_execution_metadata(
        sources: &mut Vec<ExecutionMetadata>,
        source_span: Range<usize>,
        debugger_boundary: bool,
        next_visible_statement: &mut usize,
    ) {
        let visible_statement = *next_visible_statement;
        *next_visible_statement += 1;
        sources.push(ExecutionMetadata::visible(
            source_span,
            visible_statement,
            debugger_boundary,
        ));
    }

    fn rebuild_block_target_caches(&mut self) {
        struct IfCacheFrame {
            branches: Vec<Cursor>,
            last_branch: Cursor,
        }

        let compiled_lines = self.compiled_line_cache.clone();
        let mut for_stack = Vec::new();
        let mut while_stack = Vec::new();
        let mut if_stack: Vec<IfCacheFrame> = Vec::new();
        for (line_idx, commands) in compiled_lines.iter().enumerate() {
            for (cmd_idx, command) in commands.iter().enumerate() {
                let cursor = Cursor { line_idx, cmd_idx };
                match classify_cached_structure(command.as_ref()) {
                    Some(CachedStructureKind::IfStart) => {
                        if_stack.push(IfCacheFrame {
                            branches: vec![cursor],
                            last_branch: cursor,
                        });
                    }
                    Some(CachedStructureKind::ElseIf | CachedStructureKind::Else) => {
                        if let Some(frame) = if_stack.last_mut() {
                            let kind = if matches!(
                                classify_cached_structure(command.as_ref()),
                                Some(CachedStructureKind::ElseIf)
                            ) {
                                IfBranchKind::ElseIf
                            } else {
                                IfBranchKind::Else
                            };
                            self.next_if_branch_cache
                                .insert(frame.last_branch, IfBranch { cursor, kind });
                            frame.branches.push(cursor);
                            frame.last_branch = cursor;
                        }
                    }
                    Some(CachedStructureKind::EndIf) => {
                        if let Some(frame) = if_stack.last() {
                            let after = Cursor {
                                line_idx,
                                cmd_idx: cmd_idx + 1,
                            };
                            self.next_if_branch_cache.insert(
                                frame.last_branch,
                                IfBranch {
                                    cursor,
                                    kind: IfBranchKind::EndIf,
                                },
                            );
                            let branches = frame.branches.clone();
                            if_stack.pop();
                            for branch in branches {
                                self.after_end_if_cache.insert(branch, after);
                            }
                        }
                    }
                    Some(CachedStructureKind::For) => for_stack.push(cursor),
                    Some(CachedStructureKind::Next) => {
                        if let Some(start) = for_stack.pop() {
                            self.next_after_for_cache.insert(
                                start,
                                Cursor {
                                    line_idx,
                                    cmd_idx: cmd_idx + 1,
                                },
                            );
                        }
                    }
                    Some(CachedStructureKind::While) => while_stack.push(cursor),
                    Some(CachedStructureKind::Wend) => {
                        if let Some(start) = while_stack.pop() {
                            self.wend_after_while_cache.insert(
                                start,
                                Cursor {
                                    line_idx,
                                    cmd_idx: cmd_idx + 1,
                                },
                            );
                        }
                    }
                    None => {}
                }
            }
        }
    }

    fn compile_cached_command(&mut self, command: &str) -> CachedCommand {
        let trimmed = command.trim();
        if import_argument(trimmed).is_some() {
            return CachedCommand::Raw(Rc::from(trimmed));
        }
        if crate::labels::label_definition(trimmed).is_some() {
            return CachedCommand::Noop;
        }
        if let Some(command) = self.symbolic_command(trimmed, false) {
            return command;
        }
        if trimmed.is_empty() {
            return CachedCommand::Noop;
        }
        let upper = trimmed.to_ascii_uppercase();
        if upper.starts_with("MID$(") {
            return compile_mid_assignment_statement(trimmed)
                .map(|compiled| CachedCommand::MidAssignment(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed)));
        }
        let first = upper.split_whitespace().next().unwrap_or("");
        match first {
            "REM" | "DATA" => CachedCommand::Noop,
            "READ" => compile_read_targets(trimmed[4..].trim())
                .map(|targets| CachedCommand::Read(Rc::from(targets)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::from(trimmed))),
            "MAT" if starts_keyword(upper[3..].trim_start(), "PLOT") => {
                CompiledMatPlot::compile(trimmed[3..].trim_start()[4..].trim())
                    .map(|plot| CachedCommand::MatPlot(Rc::new(plot)))
                    .unwrap_or_else(|_| CachedCommand::Raw(Rc::from(trimmed)))
            }
            "MAT" => CompiledMatAssignment::compile(trimmed[3..].trim())
                .map(|compiled| CachedCommand::MatAssignment(Rc::new(compiled)))
                .unwrap_or_else(|| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "RETURN" if upper == "RETURN" => CachedCommand::Return,
            "FNEND" if upper == "FNEND" => CachedCommand::FnEnd,
            "FNEXIT" if upper == "FNEXIT" => CachedCommand::FnExit,
            "SUBEND" if upper == "SUBEND" => CachedCommand::SubEnd,
            "SUBEXIT" if upper == "SUBEXIT" => CachedCommand::SubExit,
            "EXIT" if upper == "EXIT FN" => CachedCommand::FnExit,
            "EXIT" if upper == "EXIT SUB" => CachedCommand::SubExit,
            "ENDIF" if upper == "ENDIF" => CachedCommand::EndIf,
            "END" if upper == "END IF" => CachedCommand::EndIf,
            "LOCAL" => CachedCommand::Local,
            "IF" => self
                .compile_cached_if(trimmed)
                .unwrap_or_else(|| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "ELSEIF" => compile_block_elseif(trimmed)
                .map(|condition| CachedCommand::BlockElseIf(Rc::new(condition)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "ELSE" if upper == "ELSE" => CachedCommand::Else,
            "CONTINUE" if upper == "CONTINUE" => CachedCommand::Continue,
            "FOR" => compile_for_statement(trimmed[3..].trim())
                .map(|compiled| CachedCommand::For(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "ON" if !starts_keyword(&upper, "ON ERROR") && !starts_keyword(&upper, "ON SQ") => self
                .compile_cached_on(trimmed)
                .unwrap_or_else(|| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "GOTO" => parse_line_number_literal(trimmed[4..].trim())
                .map(|line| CachedCommand::GotoConst {
                    line,
                    target: self.cursor_for_line(line),
                })
                .unwrap_or_else(|| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "GOSUB" => parse_line_number_literal(trimmed[5..].trim())
                .map(|line| CachedCommand::GosubConst {
                    line,
                    target: self.cursor_for_line(line),
                })
                .unwrap_or_else(|| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "CALL" => compile_call_statement(trimmed[4..].trim())
                .map(|compiled| CachedCommand::Call(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "NEXT" => {
                let arg = trimmed[4..].trim();
                if arg.is_empty() {
                    CachedCommand::Next(None)
                } else if is_basic_identifier(arg) {
                    CachedCommand::Next(Some(arg.to_ascii_uppercase()))
                } else {
                    CachedCommand::Raw(Rc::<str>::from(trimmed))
                }
            }
            "WHILE" => compile_number_expression(trimmed[5..].trim())
                .map(|expr| CachedCommand::While(Rc::new(expr)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "WEND" if upper == "WEND" => CachedCommand::Wend,
            "INK" => compile_color_arguments(trimmed[3..].trim())
                .map(|compiled| CachedCommand::Ink(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "PLOT" => compile_plot_statement(trimmed[4..].trim(), false)
                .map(|compiled| CachedCommand::Plot(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "PLOTR" => compile_plot_statement(trimmed[5..].trim(), true)
                .map(|compiled| CachedCommand::Plot(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "MOVE" => compile_move_statement(trimmed[4..].trim(), false)
                .map(|compiled| CachedCommand::Move(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "MOVER" => compile_move_statement(trimmed[5..].trim(), true)
                .map(|compiled| CachedCommand::Move(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "DRAW" => compile_draw_statement(trimmed[4..].trim(), false)
                .map(|compiled| CachedCommand::Draw(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "DRAWR" => compile_draw_statement(trimmed[5..].trim(), true)
                .map(|compiled| CachedCommand::Draw(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "RECTANGLE" => compile_rect_statement(trimmed[9..].trim(), false)
                .map(|compiled| CachedCommand::Rect(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "FRECTANGLE" => compile_rect_statement(trimmed[10..].trim(), true)
                .map(|compiled| CachedCommand::Rect(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "TRECTANGLE" => compile_textured_rect_statement(trimmed[10..].trim())
                .map(|compiled| CachedCommand::TexturedRect(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            keyword @ ("TRIANGLE" | "FTRIANGLE") => {
                compile_triangle_command(trimmed[keyword.len()..].trim(), keyword == "FTRIANGLE")
                    .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed)))
            }
            "GTRIANGLE" => CompiledGouraud::compile(trimmed[9..].trim())
                .map(|compiled| CachedCommand::Gouraud(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "GLINE" => CompiledGouraudLine::compile(trimmed[5..].trim())
                .map(|compiled| CachedCommand::GouraudLine(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "FMESH" => CompiledFlatMesh::compile(trimmed[5..].trim())
                .map(|compiled| CachedCommand::FlatMesh(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "GMESH" => CompiledGouraudMesh::compile(trimmed[5..].trim())
                .map(|compiled| CachedCommand::GouraudMesh(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            keyword @ ("MESHBOUNDS" | "MESHPROJECT") => {
                CompiledMeshQuery::compile(keyword, trimmed[keyword.len()..].trim())
                    .map(|compiled| CachedCommand::MeshQuery(Rc::new(compiled)))
                    .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed)))
            }
            keyword @ ("MESHID" | "MESHFOG") => {
                CompiledMeshEffect::compile(keyword, trimmed[keyword.len()..].trim())
                    .map(|compiled| CachedCommand::MeshEffect(Rc::new(compiled)))
                    .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed)))
            }
            "MESHSHADOW" => CompiledMeshShadow::compile(trimmed[10..].trim())
                .map(|compiled| CachedCommand::MeshShadow(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            keyword @ ("MESHPOSE" | "MESHCAMERA" | "MESHLIGHT") => CompiledMeshSettings::compile(
                MeshSettingsKind::from_keyword(keyword),
                trimmed[keyword.len()..].trim(),
            )
            .map(|compiled| CachedCommand::MeshSettings(Rc::new(compiled)))
            .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "CIRCLE" => compile_circle_statement(trimmed[6..].trim(), false, false)
                .map(|compiled| CachedCommand::Circle(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "CIRCLER" => compile_circle_statement(trimmed[7..].trim(), true, false)
                .map(|compiled| CachedCommand::Circle(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "FCIRCLE" => compile_circle_statement(trimmed[7..].trim(), false, true)
                .map(|compiled| CachedCommand::Circle(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "FCIRCLER" => compile_circle_statement(trimmed[8..].trim(), true, true)
                .map(|compiled| CachedCommand::Circle(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "FILL" => compile_fill_statement(trimmed[4..].trim())
                .map(|compiled| CachedCommand::Fill(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "TTRIANGLE" => compile_textured_triangle_statement(trimmed[9..].trim())
                .map(|compiled| CachedCommand::TexturedTriangle(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "TQUAD" => compile_textured_quad_statement(trimmed[5..].trim())
                .map(|compiled| CachedCommand::TexturedQuad(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "TMESH" => CompiledTexturedMesh::compile(trimmed[5..].trim())
                .map(|compiled| CachedCommand::TexturedMesh(Rc::new(compiled)))
                .unwrap_or_else(|_| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            "LET" => self
                .compile_cached_assignment(trimmed[3..].trim())
                .unwrap_or_else(|| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            _ if is_assignment(trimmed) => self
                .compile_cached_assignment(trimmed)
                .unwrap_or_else(|| CachedCommand::Raw(Rc::<str>::from(trimmed))),
            _ => CachedCommand::Raw(Rc::<str>::from(trimmed)),
        }
    }

    fn compile_cached_if(&mut self, command: &str) -> Option<CachedCommand> {
        let upper = command.to_ascii_uppercase();
        let (cond, rest) = split_if_condition_and_rest(command, &upper)?;
        if !rest.is_empty() {
            return None;
        }
        compile_number_expression(cond)
            .ok()
            .map(|condition| CachedCommand::BlockIf(Rc::new(condition)))
    }

    fn compile_cached_on(&mut self, command: &str) -> Option<CachedCommand> {
        let body = command[2..].trim();
        let upper = body.to_ascii_uppercase();
        let (gosub, pos, keyword_len) = if let Some(pos) = upper.find(" GOSUB ") {
            (true, pos, 7)
        } else if let Some(pos) = upper.find(" GOTO ") {
            (false, pos, 6)
        } else {
            return None;
        };
        let selector = Rc::new(compile_number_expression(body[..pos].trim()).ok()?);
        let targets = split_arguments(body[pos + keyword_len..].trim())
            .iter()
            .map(|target| parse_line_number_literal(target))
            .collect::<Option<Vec<_>>>()?;
        if gosub {
            Some(CachedCommand::OnGosub { selector, targets })
        } else {
            Some(CachedCommand::OnGoto { selector, targets })
        }
    }

    fn compile_cached_assignment(&mut self, source: &str) -> Option<CachedCommand> {
        let key = source.trim();
        if key.is_empty()
            || contains_double_equal_top_level(key)
            || key.trim_start().to_ascii_uppercase().starts_with("MID$(")
        {
            return None;
        }
        if let Some(compiled) = self.assignment_cache.get(key) {
            if let Some((target, source, index)) =
                compiled_string_char_assignment(compiled.as_ref())
            {
                return Some(CachedCommand::StringCharAssignment {
                    target,
                    source,
                    index: Rc::new(index),
                });
            }
            if let Some(assignment) = compile_cached_numeric_assignment(compiled.clone()) {
                return Some(CachedCommand::NumericAssignment(Rc::new(assignment)));
            }
            return Some(CachedCommand::Assignment(compiled.clone()));
        }
        let compiled = Rc::new(compile_assignment_statement(key).ok()?);
        if let Some((target, source, index)) = compiled_string_char_assignment(compiled.as_ref()) {
            return Some(CachedCommand::StringCharAssignment {
                target,
                source,
                index: Rc::new(index),
            });
        }
        let numeric_assignment = compile_cached_numeric_assignment(compiled.clone())
            .map(|assignment| CachedCommand::NumericAssignment(Rc::new(assignment)));
        self.assignment_cache
            .insert(key.to_string(), compiled.clone());
        Some(numeric_assignment.unwrap_or_else(|| CachedCommand::Assignment(compiled)))
    }

    fn line_index(&self, line: i32) -> Option<usize> {
        self.line_index_cache
            .get(&line)
            .copied()
            .or_else(|| self.program.index_of(line))
    }

    fn cursor_for_line(&self, line: i32) -> Option<Cursor> {
        self.line_index(line).map(|line_idx| Cursor {
            line_idx,
            cmd_idx: 0,
        })
    }

    #[inline]
    fn cached_expression(&mut self, expr: &str) -> BasicResult<Rc<Expr>> {
        let key = expr.trim();
        if let Some(compiled) = self.expression_cache.get(key) {
            return Ok(compiled.clone());
        }
        let compiled = Rc::new(compile_expression(key).map_err(|e| self.with_current_line(e))?);
        self.expression_cache
            .insert(key.to_string(), compiled.clone());
        Ok(compiled)
    }

    fn eval_value(&mut self, expr: &str) -> BasicResult<Value> {
        let compiled = self.cached_expression(expr)?;
        eval_compiled(self, compiled.as_ref()).map_err(|mut e| {
            if let Some(line) = self.current_line {
                if e.line.is_none() {
                    e.line = Some(line);
                }
            }
            e
        })
    }

    fn eval_number(&mut self, expr: &str) -> BasicResult<f64> {
        let compiled = self.cached_expression(expr)?;
        eval_compiled_number(self, compiled.as_ref()).map_err(|mut e| {
            if let Some(line) = self.current_line {
                if e.line.is_none() {
                    e.line = Some(line);
                }
            }
            e
        })
    }

    fn eval_numbers(&mut self, args: &str) -> BasicResult<Vec<f64>> {
        split_arguments(args)
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .map(|s| self.eval_number(&s))
            .collect()
    }

    fn resolve_bas_literal_arg(&self, arg: &str) -> BasicResult<PathBuf> {
        let path = extract_quoted_path_text(arg)?;
        self.resolve_bas_path_text(&path, &self.effective_base_dir())
    }

    fn resolve_load_literal_arg(&self, arg: &str) -> BasicResult<PathBuf> {
        let path = extract_quoted_path_text(arg)?;
        let base = self.effective_base_dir();
        let filename = path.rsplit(['/', '\\']).next().unwrap_or_default();
        if Path::new(filename)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("bak"))
        {
            let resolved = self.resolve_virtual_path_text(&path, &base)?;
            return Ok(Self::match_existing_case(resolved));
        }
        self.resolve_bas_path_text(&path, &base)
    }

    fn resolve_bas_path_expr(&mut self, expr: &str) -> BasicResult<PathBuf> {
        let trimmed = expr.trim();
        if trimmed.starts_with('"') {
            let path = extract_quoted_path_text(trimmed)?;
            return self.resolve_bas_path_text(&path, &self.effective_base_dir());
        }
        let value = self.eval_value(trimmed)?;
        let Value::Str(path) = value else {
            return Err(self.err(ErrorCode::TypeMismatch));
        };
        if path.contains('"') {
            return Err(self.err(ErrorCode::Syntax));
        }
        self.resolve_bas_path_text(&path, &self.effective_base_dir())
    }

    fn resolve_bas_path_text(&self, path: &str, base_dir: &Path) -> BasicResult<PathBuf> {
        let mut resolved = self.resolve_virtual_path_text(path, base_dir)?;
        if resolved.extension().is_none() {
            resolved.set_extension("bas");
        } else if !resolved
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("bas"))
        {
            return Err(self.err(ErrorCode::OnlyBasFiles));
        }

        Ok(Self::match_existing_case(resolved))
    }

    fn match_existing_case(path: PathBuf) -> PathBuf {
        if path.exists() {
            return path;
        }

        let Some(parent) = path.parent() else {
            return path;
        };
        let Some(target) = path.file_name().and_then(|name| name.to_str()) else {
            return path;
        };
        let Ok(entries) = fs::read_dir(parent) else {
            return path;
        };

        for entry in entries.flatten() {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(target))
            {
                return entry.path();
            }
        }
        path
    }

    fn resolve_png_path_expr(&mut self, expr: &str) -> BasicResult<PathBuf> {
        let value = self.eval_value(expr)?;
        let Value::Str(path) = value else {
            return Err(self.err(ErrorCode::InvalidArgument));
        };
        let path = path.trim();
        let path = if path.starts_with('"') && path.ends_with('"') && path.len() >= 2 {
            &path[1..path.len() - 1]
        } else {
            path
        };
        if path.is_empty() || path.contains('\0') {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        let resolved = self.resolve_virtual_path_text(path, &self.effective_base_dir())?;
        if !resolved
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            return Err(self.err(ErrorCode::OnlyPngFiles));
        }
        Ok(Self::match_existing_case(resolved))
    }

    fn effective_base_dir(&self) -> PathBuf {
        if self.current_line.is_some() {
            self.program_dir
                .clone()
                .unwrap_or_else(|| self.current_dir.clone())
        } else {
            self.current_dir.clone()
        }
    }

    fn render_program_list_range(&mut self, args: &str) -> BasicResult<String> {
        let lines = self.program.line_numbers();
        if args.trim().is_empty() {
            return Ok(self.render_program_lines(lines));
        }
        let range = self.line_range(args, ErrorCode::Syntax, ErrorCode::TypeMismatch)?;
        if let LineRangeSpec::Single(line) = range {
            if !lines.contains(&line) {
                return Err(self.err(ErrorCode::TargetLineNotFound));
            }
            return Ok(self.render_program_lines(vec![line]));
        }
        let (start, end) = range.bounds_for(&lines);
        Ok(self.render_program_lines(
            lines
                .into_iter()
                .filter(|line| *line >= start && *line <= end)
                .collect(),
        ))
    }

    fn render_program_lines(&self, lines: Vec<i32>) -> String {
        let mut out = String::new();
        for line in lines {
            let code = self.program.get(line).unwrap_or("");
            let code = apply_identifier_case(code, &self.identifier_case);
            let line_text = format!("{line}{code}");
            if self.ansi_output {
                out.push_str(&console::syntax_highlight_with_cases(
                    &line_text,
                    true,
                    Some(&self.identifier_case),
                ));
                out.push('\n');
            } else {
                out.push_str(&line_text);
                out.push('\n');
            }
        }
        out
    }

    fn prepare_console_io(&mut self) -> BasicResult<()> {
        if let Some(window) = self.graphics_window.as_mut() {
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            // Terminal reads block the event pump.
            window.present_pending_frame(true)?;
            window.suspend_pointer_confinement_for_console();
        }
        // Terminal input must remain reachable when the graphics window has
        // covered the desktop. Keep graphical INPUT and ordinary PRINT on
        // their existing paths; explicit terminal reads reveal the console,
        // retaining fullscreen when it cannot cover the terminal's monitor.
        if self
            .graphics_window
            .as_ref()
            .is_some_and(|window| window.is_fullscreen())
        {
            focus_console_window(self.graphics_window.as_mut());
        }
        self.prepare_debug_console_io();
        Ok(())
    }

    fn prepare_debug_console_io(&mut self) {
        let terminal = self
            .debugger_state
            .as_ref()
            .and_then(|state| state.terminal.clone());
        let revealed = terminal
            .as_ref()
            .is_some_and(|terminal| matches!(terminal.reveal_runtime_console(), Ok(true)));
        if revealed {
            focus_console_window_for_debugger(self.graphics_window.as_mut());
            // A console reveal can happen after graphical input inside a single
            // F7/F8 step. Preserve the next graphical input's chance to refocus.
            if let Some(state) = self.debugger_state.as_mut() {
                state.refocus_graphics_on_use = true;
            }
        }
    }

    fn write(&mut self, text: &str) {
        self.write_console::<false>(text, None);
    }

    fn write_console<const TRACK_ESCAPES: bool>(
        &mut self,
        text: &str,
        style: Option<PrintStyle<'_>>,
    ) {
        if text.is_empty() {
            return;
        }
        if self.stream_output {
            self.prepare_debug_console_io();
            if let Some(style) = style {
                // Restore the default before a later item can evaluate a BASIC function.
                write_colored_print(&mut io::stdout().lock(), text, style)
                    .expect("failed printing to stdout");
            } else {
                print!("{text}");
            }
        } else {
            #[cfg(test)]
            if let Some(style) = style {
                let mut output = Vec::new();
                write_colored_print(&mut output, text, style).unwrap();
                self.output.push_str(std::str::from_utf8(&output).unwrap());
                self.track_output_position::<TRACK_ESCAPES>(text);
                return;
            }
            self.output.push_str(text);
        }
        self.track_output_position::<TRACK_ESCAPES>(text);
    }

    fn write_line(&mut self, text: &str) {
        if self.stream_output {
            self.prepare_debug_console_io();
            println!("{text}");
            let _ = io::stdout().flush();
        } else {
            self.output.push_str(text);
            self.output.push('\n');
        }
        self.line_open = false;
        self.output_col = 0;
    }

    fn print_color_depth(&self) -> Option<console::PrintColorDepth> {
        #[cfg(test)]
        if let Some(depth) = self.print_color_depth_for_test {
            return Some(depth);
        }
        if self.stream_output {
            console::print_color_depth(self.ansi_output)
        } else {
            None
        }
    }

    fn print_column(&self, destination: PrintDestination<'_>) -> i64 {
        match destination {
            PrintDestination::Console(_) => self.output_col as i64,
            PrintDestination::Graphics => self.graphics.hpos() as i64,
            PrintDestination::File(number) => self.data_files.column(number) as i64,
        }
    }

    fn print_write(&mut self, destination: PrintDestination<'_>, text: &str) -> BasicResult<()> {
        match destination {
            // BASIC may build a terminal sequence across several print items.
            // Preserve the raw sequence and the rest of this statement verbatim.
            PrintDestination::Console(Some(style))
                if style.escape_generation == self.print_escape_generation
                    && !text.chars().any(starts_terminal_escape) =>
            {
                self.write_console::<false>(text, Some(style));
            }
            PrintDestination::Console(_) => self.write_console::<true>(text, None),
            PrintDestination::Graphics => self.graphics.gprint(text, None, None),
            PrintDestination::File(number) => self.data_files.write(number, text)?,
        }
        Ok(())
    }

    fn print_newline(&mut self, destination: PrintDestination<'_>) -> BasicResult<()> {
        match destination {
            PrintDestination::Console(_) => self.write_line(""),
            PrintDestination::File(number) => self.data_files.write(number, "\n")?,
            PrintDestination::Graphics => {
                let next_row = self.graphics.vpos().saturating_add(1);
                self.graphics.locate(0, next_row);
            }
        }
        Ok(())
    }

    fn write_print_zone_spacing_to(
        &mut self,
        destination: PrintDestination<'_>,
    ) -> BasicResult<()> {
        let zone = self.print_zone as i64;
        let column = self.print_column(destination);
        let spaces = zone - column.rem_euclid(zone);
        self.print_write(destination, &" ".repeat(spaces as usize))
    }

    fn flush_stream_output(&self) {
        if self.stream_output {
            let _ = io::stdout().flush();
        }
    }

    fn finish_output_line(&mut self) {
        if self.line_open {
            self.write_line("");
        }
    }

    fn track_output_position<const TRACK_ESCAPES: bool>(&mut self, text: &str) {
        for ch in text.chars() {
            match ch {
                '\n' => {
                    self.output_col = 0;
                    self.line_open = false;
                }
                '\t' => {
                    self.output_col += 8 - (self.output_col % 8);
                    self.line_open = true;
                }
                _ => {
                    if TRACK_ESCAPES && starts_terminal_escape(ch) {
                        self.print_escape_generation = self.print_escape_generation.wrapping_add(1);
                    }
                    self.output_col += 1;
                    self.line_open = true;
                }
            }
        }
    }

    fn read_inkey(&mut self) -> String {
        self.prepare_debug_console_io();
        let use_graphics_keyboard = self.current_run_uses_graphics_window();
        if use_graphics_keyboard {
            let _ = self.resume_graphics_presentation();
            self.refocus_graphics_after_debug_if_needed();
            if let Some(window) = self.graphics_window.as_mut() {
                if let Some(character) = window.take_key_char() {
                    return character.to_string();
                }
            }
            let _ = self.pump_graphics_window_now();
            if let Some(window) = self.graphics_window.as_mut() {
                if let Some(character) = window.take_key_char() {
                    return character.to_string();
                }
            }
            return String::new();
        }
        self.scan_console_key_once();
        let Some(code) = self.key_queue.pop_front() else {
            return String::new();
        };
        char::from_u32(code as u32)
            .map(|ch| ch.to_string())
            .unwrap_or_default()
    }

    fn key_down(&mut self, code: u8) -> bool {
        self.prepare_debug_console_io();
        let use_graphics_keyboard = self.current_run_uses_graphics_window();
        if use_graphics_keyboard {
            let _ = self.resume_graphics_presentation();
            self.refocus_graphics_after_debug_if_needed();
            let _ = self.pump_graphics_window_now();
            return self
                .graphics_window
                .as_ref()
                .is_some_and(|window| window.key_down_code(code));
        }
        self.scan_console_key_once();
        self.key_queue.iter().any(|queued| *queued == code)
    }

    fn scan_console_key_once(&mut self) {
        if self.key_queue.is_empty() {
            if let Some(code) = console_read_key_code() {
                if code == 3 {
                    console::request_interrupt();
                } else {
                    self.key_queue.push_back(code);
                }
            }
        }
    }

    fn err(&self, code: ErrorCode) -> BasicError {
        let mut err = BasicError::new(code);
        if let Some(line) = self.current_line {
            err.line = Some(line);
        }
        err
    }

    fn with_current_line(&self, mut err: BasicError) -> BasicError {
        if err.line.is_none() {
            err.line = self.current_line;
        }
        err
    }

    #[cold]
    fn with_numbered_statement(&self, error: BasicError, line: i32, command: usize) -> BasicError {
        if let Some(plan) = self
            .active_line_plan
            .as_ref()
            .filter(|plan| plan.line == line)
        {
            return with_statement_context(
                error,
                Some(line),
                &plan.source,
                &plan.metadata,
                command,
                self.active_module.is_some(),
            );
        }
        let code = self.program.get(line).unwrap_or("");
        let metadata = self
            .execution_source_cache
            .get(&line)
            .map_or(&[][..], Vec::as_slice);
        with_statement_context(
            error,
            Some(line),
            code,
            metadata,
            command,
            self.active_module.is_some(),
        )
    }
}

#[cold]
fn with_statement_context(
    mut error: BasicError,
    line: Option<i32>,
    code: &str,
    metadata: &[ExecutionMetadata],
    command: usize,
    in_library: bool,
) -> BasicError {
    if error.statement.is_some()
        || error.source_path.is_some()
        || (error.line.is_some() && error.line != line)
    {
        return error;
    }
    if error.line.is_none()
        && !error
            .detail
            .as_deref()
            .is_some_and(|detail| detail.starts_with("Error in error handler:"))
    {
        error.line = line;
    }
    if error.code == ErrorCode::KeyboardInterrupt {
        return error;
    }
    let Some(mut span) = metadata
        .get(command)
        .and_then(ExecutionMetadata::source_span)
    else {
        return error;
    };
    let mut inline_guard = false;
    if let Some(statement) = code
        .get(span.clone())
        .filter(|text| first_word_is(text, "IF"))
    {
        let upper = statement.to_ascii_uppercase();
        if let Some((_, body)) = split_if_condition_and_rest(statement, &upper) {
            if !body.is_empty() {
                // A guard error belongs to IF ... THEN. Branch instructions
                // have their own ranges even though the debugger shows the whole IF.
                span.end = span.start + statement[..statement.len() - body.len()].trim_end().len();
                inline_guard = true;
            }
        }
    }
    if !in_library
        && !inline_guard
        && !metadata
            .iter()
            .any(|item| item.visible_statement() == Some(1))
    {
        return error;
    }
    if let Some(line) = line {
        let number = line.to_string();
        error.with_statement(
            format!("{number}{code}"),
            number.len() + span.start..number.len() + span.end,
        )
    } else {
        error.with_statement(code, span)
    }
}

impl EvalContext for Interpreter {
    fn get_variable(&mut self, name: &str) -> BasicResult<Value> {
        if let Some(value) = self.active_function_return_value(name) {
            return Ok(value);
        }
        if name.ends_with('$') {
            Ok(Value::string(
                self.string_variables.get(name).cloned().unwrap_or_default(),
            ))
        } else {
            if name == "INF" {
                return Ok(Value::number(f64::INFINITY));
            }
            if !self.function_call_stack.is_empty()
                && !self.numeric_variables.contains_key(name)
                && self.array_exists(name)
            {
                return Ok(Value::ArrayRef(self.array_lookup_key(name).into_owned()));
            }
            Ok(Value::number(
                self.numeric_variables.get(name).copied().unwrap_or(0.0),
            ))
        }
    }

    fn get_number_variable(&mut self, name: &str) -> BasicResult<f64> {
        if name.ends_with('$') {
            return Err(BasicError::new(ErrorCode::TypeMismatch));
        }
        if name == "INF" {
            return Ok(f64::INFINITY);
        }
        if let Some(value) = self.active_function_return_value(name) {
            return value.as_number();
        }
        if !self.function_call_stack.is_empty()
            && !self.numeric_variables.contains_key(name)
            && self.array_exists(name)
        {
            return Err(BasicError::new(ErrorCode::TypeMismatch));
        }
        Ok(self.numeric_variables.get(name).copied().unwrap_or(0.0))
    }

    fn get_array_value(&mut self, name: &str, indexes: &[i32]) -> BasicResult<Value> {
        if self.array_aliases.is_empty() {
            if let Some(array) = self.arrays.get(name) {
                if array.dims.len() == indexes.len() {
                    if indexes.len() == 1 {
                        return array.get_direct_1d(indexes[0]);
                    }
                    return array.get(indexes);
                }
            }
            let indexes = self.normalize_array_indexes_for_key(name, indexes.to_vec())?;
            if !self.arrays.contains_key(name) {
                let array = ArrayValue::try_new(name, vec![10; indexes.len()])
                    .map_err(|error| self.with_current_line(error))?;
                self.arrays.insert(name.to_string(), array);
            }
            let array = self.arrays.get(name).unwrap();
            return array.get(&indexes);
        }

        let key = self.array_lookup_key(name);
        if let Some(array) = self.arrays.get(key.as_ref()) {
            if array.dims.len() == indexes.len() {
                if indexes.len() == 1 {
                    return array.get_direct_1d(indexes[0]);
                }
                return array.get(indexes);
            }
        }
        let indexes = self.normalize_array_indexes_for_key(key.as_ref(), indexes.to_vec())?;
        if !self.arrays.contains_key(key.as_ref()) {
            let array = ArrayValue::try_new(key.as_ref(), vec![10; indexes.len()])
                .map_err(|error| self.with_current_line(error))?;
            self.arrays.insert(key.to_string(), array);
        }
        let array = self.arrays.get(key.as_ref()).unwrap();
        array.get(&indexes)
    }

    fn get_array_number(&mut self, name: &str, indexes: &[i32]) -> BasicResult<f64> {
        if self.array_aliases.is_empty() {
            if let Some(array) = self.arrays.get(name) {
                if array.dims.len() == indexes.len() {
                    if indexes.len() == 1 {
                        return array.get_number_direct_1d(indexes[0]);
                    }
                    return array.get_number(indexes);
                }
            }
            let indexes = self.normalize_array_indexes_for_key(name, indexes.to_vec())?;
            if !self.arrays.contains_key(name) {
                let array = ArrayValue::try_new(name, vec![10; indexes.len()])
                    .map_err(|error| self.with_current_line(error))?;
                self.arrays.insert(name.to_string(), array);
            }
            let array = self.arrays.get(name).unwrap();
            return array.get_number(&indexes);
        }

        let key = self.array_lookup_key(name);
        if let Some(array) = self.arrays.get(key.as_ref()) {
            if array.dims.len() == indexes.len() {
                if indexes.len() == 1 {
                    return array.get_number_direct_1d(indexes[0]);
                }
                return array.get_number(indexes);
            }
        }
        let indexes = self.normalize_array_indexes_for_key(key.as_ref(), indexes.to_vec())?;
        if !self.arrays.contains_key(key.as_ref()) {
            let array = ArrayValue::try_new(key.as_ref(), vec![10; indexes.len()])
                .map_err(|error| self.with_current_line(error))?;
            self.arrays.insert(key.to_string(), array);
        }
        let array = self.arrays.get(key.as_ref()).unwrap();
        array.get_number(&indexes)
    }

    fn array_reference(&mut self, name: &str) -> Option<Value> {
        if self.numeric_variables.contains_key(name)
            || self.string_variables.contains_key(name)
            || matches!(
                self.active_function_return_value(name),
                Some(Value::Number(_) | Value::Str(_))
            )
        {
            return None;
        }
        self.array_exists(name)
            .then(|| Value::ArrayRef(self.array_lookup_key(name).into_owned()))
    }

    fn call_runtime_function(&mut self, name: &str, args: Vec<Value>) -> BasicResult<Value> {
        let upper_name;
        let name = if name.bytes().any(|byte| byte.is_ascii_lowercase()) {
            upper_name = name.to_ascii_uppercase();
            upper_name.as_str()
        } else {
            name
        };
        if let Some((alias, function)) = name.split_once('.') {
            return self.call_imported_function(alias, function, args);
        }
        match name {
            "EOF" => {
                if args.len() != 1 {
                    return Err(self.err(ErrorCode::ArgumentMismatch));
                }
                let Value::Number(value) = args[0] else {
                    return Err(self.err(ErrorCode::InvalidArgument));
                };
                let number = data_files::channel_number(value)?;
                return Ok(Value::number(if self.data_files.eof(number)? {
                    -1.0
                } else {
                    0.0
                }));
            }
            "ABS" if args.len() == 1 => {
                return Ok(Value::number(args[0].as_number()?.abs()));
            }
            "SIN" if args.len() == 1 => {
                let mut x = args[0].as_number()?;
                if self.angle_degrees {
                    x = x.to_radians();
                }
                return Ok(Value::number(x.sin()));
            }
            "COS" if args.len() == 1 => {
                let mut x = args[0].as_number()?;
                if self.angle_degrees {
                    x = x.to_radians();
                }
                return Ok(Value::number(x.cos()));
            }
            "TAN" if args.len() == 1 => {
                let mut x = args[0].as_number()?;
                if self.angle_degrees {
                    x = x.to_radians();
                }
                return Ok(Value::number(x.tan()));
            }
            "ASN" if args.len() == 1 => {
                let raw = args[0].as_number()?;
                if !(-1.0..=1.0).contains(&raw) {
                    return Err(self.err(ErrorCode::InvalidArgument));
                }
                let x = raw.asin();
                return Ok(Value::number(if self.angle_degrees {
                    x.to_degrees()
                } else {
                    x
                }));
            }
            "ACS" if args.len() == 1 => {
                let raw = args[0].as_number()?;
                if !(-1.0..=1.0).contains(&raw) {
                    return Err(self.err(ErrorCode::InvalidArgument));
                }
                let x = raw.acos();
                return Ok(Value::number(if self.angle_degrees {
                    x.to_degrees()
                } else {
                    x
                }));
            }
            "ATN" if args.len() == 1 => {
                let x = args[0].as_number()?.atan();
                return Ok(Value::number(if self.angle_degrees {
                    x.to_degrees()
                } else {
                    x
                }));
            }
            "COT" if args.len() == 1 => {
                let mut x = args[0].as_number()?;
                if self.angle_degrees {
                    x = x.to_radians();
                }
                let t = x.tan();
                if t == 0.0 {
                    return Err(self.err(ErrorCode::InvalidArgument));
                }
                return Ok(Value::number(1.0 / t));
            }
            "LBOUND" | "UBOUND" => {
                return self.call_array_bound_function(name, args);
            }
            "MESHVISIBLE" => {
                let [Value::Str(bounds)] = args.as_slice() else {
                    return Err(self.err(ErrorCode::ArgumentMismatch));
                };
                return self
                    .mesh_visible(bounds)
                    .map(Value::basic_bool)
                    .map_err(|error| self.with_current_line(error));
            }
            "DET" => {
                return self.call_det_function(args);
            }
            "ABSUM" | "AMAX" | "AMIN" | "CNORM" | "DOT" | "FNORM" | "MAXAB" | "RNORM" | "SUM" => {
                return self.call_mat_stat_function(name, args);
            }
            "TRN" | "INV" => {
                return Err(self.err(ErrorCode::ForbiddenExpression));
            }
            "COLOR" | "SPC" | "TAB" => {
                return Err(self.err(ErrorCode::ForbiddenExpression));
            }
            _ => {}
        }
        if let Some(value) = call_pure_function(name, args.clone())? {
            return Ok(value);
        }
        match name {
            "RND" if args.is_empty() => Ok(Value::number(self.rng.next_f64())),
            "TIME" if args.is_empty() => Ok(Value::number(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs_f64(),
            )),
            "REMAIN" if args.len() == 1 => Ok(Value::number(
                self.remain_value(args[0].as_number()? as i32)?,
            )),
            "SQ" | "AUDIOAVAILABLE" | "AUDIOERROR$" | "AUDIOSTATE" | "AUDIOPOS" => {
                self.audio_function(name, &args)
            }
            "ERR" if args.is_empty() => Ok(Value::number(
                self.last_error
                    .as_ref()
                    .map_or(0.0, |state| state.number as f64),
            )),
            "VERSION$" if args.is_empty() => Ok(Value::string(AVL_BASIC_LANGUAGE_VERSION)),
            "ERL" if args.is_empty() => Ok(Value::number(
                self.last_error
                    .as_ref()
                    .map_or(0.0, |state| state.line as f64),
            )),
            "INKEY$" if args.is_empty() => Ok(Value::string(self.read_inkey())),
            "KEYDOWN" if args.len() == 1 => {
                let code = args[0].as_number()?;
                if code.fract() != 0.0 || !(0.0..=255.0).contains(&code) {
                    return Err(self.err(ErrorCode::InvalidArgument));
                }
                Ok(Value::basic_bool(self.key_down(code as u8)))
            }
            "AMAXCOL" | "AMAXROW" | "AMINCOL" | "AMINROW" | "CNORMCOL" | "MAXABCOL"
            | "MAXABROW" | "RNORMROW"
                if args.is_empty() =>
            {
                Ok(Value::number(
                    self.numeric_variables.get(name).copied().unwrap_or(0.0),
                ))
            }
            "WIDTH" if args.is_empty() => Ok(Value::number(self.graphics.width as f64)),
            "HEIGHT" if args.is_empty() => Ok(Value::number(self.graphics.height as f64)),
            "XMIN" if args.is_empty() => Ok(Value::number(self.graphics.scale_bounds().0)),
            "XMAX" if args.is_empty() => Ok(Value::number(self.graphics.scale_bounds().1)),
            "YMIN" if args.is_empty() => Ok(Value::number(self.graphics.scale_bounds().2)),
            "YMAX" if args.is_empty() => Ok(Value::number(self.graphics.scale_bounds().3)),
            "BORDER" if args.is_empty() => Ok(Value::number(self.graphics.scale_border() as f64)),
            "XPOS" if args.is_empty() => Ok(Value::number(self.graphics.xpos())),
            "YPOS" if args.is_empty() => Ok(Value::number(self.graphics.ypos())),
            "HPOS" if args.is_empty() => Ok(Value::number(self.graphics.hpos() as f64)),
            "VPOS" if args.is_empty() => Ok(Value::number(self.graphics.vpos() as f64)),
            "MOUSEX" if args.is_empty() => Ok(Value::number(self.mouse_read_position()?.0)),
            "MOUSEY" if args.is_empty() => Ok(Value::number(self.mouse_read_position()?.1)),
            "MOUSELEFT" if args.is_empty() => {
                self.prepare_mouse_read()?;
                Ok(Value::number(if self.mouse_state.left {
                    -1.0
                } else {
                    0.0
                }))
            }
            "MOUSERIGHT" if args.is_empty() => {
                self.prepare_mouse_read()?;
                Ok(Value::number(if self.mouse_state.right {
                    -1.0
                } else {
                    0.0
                }))
            }
            "MOUSEWHEEL" if args.is_empty() => Ok(Value::number(
                self.mouse_wheel_event.map_or(0.0, |wheel| wheel.delta),
            )),
            "MOUSEEVENT$" if args.is_empty() => {
                if self.mouse_wheel_event.is_some() {
                    return Ok(Value::string("WHEEL".to_string()));
                }
                self.prepare_mouse_read()?;
                Ok(Value::string(self.mouse_state.event.clone()))
            }
            "SCREEN$" if args.is_empty() => Ok(Value::string(self.graphics.capture_screen())),
            "SPRITE$" if args.len() == 4 => Ok(Value::string(self.graphics.capture_sprite(
                args[0].as_number()?,
                args[1].as_number()?,
                args[2].as_number()?,
                args[3].as_number()?,
            ))),
            "TESTCHR$" if args.is_empty() => Ok(Value::string(
                self.graphics
                    .testchr(self.graphics.hpos(), self.graphics.vpos())
                    .map(|ch| ch.to_string())
                    .unwrap_or_default(),
            )),
            "TESTCHR$" if args.len() == 2 => Ok(Value::string(
                self.graphics
                    .testchr(args[0].as_number()? as i32, args[1].as_number()? as i32)
                    .map(|ch| ch.to_string())
                    .unwrap_or_default(),
            )),
            "MESHPICK" if args.len() == 2 => Ok(Value::number(
                self.graphics
                    .mesh_pick(args[0].as_number()?, args[1].as_number()?) as f64,
            )),
            "TEST" if args.len() == 2 => Ok(Value::number(
                self.graphics
                    .test(args[0].as_number()?, args[1].as_number()?) as f64,
            )),
            "HIT" if args.is_empty() => Ok(Value::number(self.graphics.hit() as f64)),
            "HITCOLOR" if args.is_empty() => Ok(Value::number(self.graphics.hitcolor() as f64)),
            "HITSPRITE" if args.is_empty() => Ok(Value::number(self.graphics.hitsprite() as f64)),
            "HITID" if args.is_empty() => Ok(Value::number(self.graphics.hitid() as f64)),
            "RGB" => match args.as_slice() {
                [r, g, b] => Ok(Value::number(rgb_number(
                    rgb_component_from_value(r)?,
                    rgb_component_from_value(g)?,
                    rgb_component_from_value(b)?,
                )? as f64)),
                [Value::Str(s)] => {
                    let (r, g, b) = parse_rgb_string(s)?;
                    Ok(Value::number(rgb_number(r, g, b)? as f64))
                }
                [Value::Number(n)] => {
                    let color = color_number_from_number(*n)?;
                    if color == 31 {
                        Ok(Value::number(16_777_200.0))
                    } else {
                        Ok(Value::number(color as f64))
                    }
                }
                _ => Err(self.err(ErrorCode::ArgumentMismatch)),
            },
            "RGB$" => match args.as_slice() {
                [r, g, b] => Ok(Value::string(format!(
                    "{},{},{}",
                    rgb_component_from_value(r)?,
                    rgb_component_from_value(g)?,
                    rgb_component_from_value(b)?
                ))),
                [Value::Str(s)] => {
                    let (r, g, b) = parse_rgb_string(s)?;
                    Ok(Value::string(format!("{r},{g},{b}")))
                }
                [Value::Number(n)] => {
                    let n = color_number_from_number(*n)?;
                    Ok(Value::string(format!(
                        "{},{},{}",
                        (n >> 16) & 255,
                        (n >> 8) & 255,
                        n & 255
                    )))
                }
                _ => Err(self.err(ErrorCode::ArgumentMismatch)),
            },
            name if name.starts_with("FN") => self.call_user_function(name, args),
            name if language::is_builtin_function(name) => {
                Err(self.err(ErrorCode::ArgumentMismatch))
            }
            _ => Err(self.err(ErrorCode::Undefined)),
        }
    }

    fn with_string_variable<R, F: FnOnce(&str) -> R>(&mut self, name: &str, f: F) -> Option<R> {
        if let Some(text) = self.string_variables.get(name) {
            return Some(f(text));
        }
        let name = simple_string_variable_name(name)?;
        let text = self
            .string_variables
            .get(&name)
            .map(String::as_str)
            .unwrap_or("");
        Some(f(text))
    }

    fn named_image_dimensions(
        &mut self,
        name: &str,
        indexes: Option<&[i32]>,
    ) -> BasicResult<(usize, usize)> {
        if let Some(indexes) = indexes {
            let (cells, flat) = self.string_array_cell(name, indexes)?;
            cells.image_dimensions(flat)
        } else {
            self.string_variables.image_dimensions(name)
        }
    }

    fn string_variable_slice(
        &mut self,
        name: &str,
        start: usize,
        count: Option<usize>,
    ) -> Option<BasicResult<String>> {
        if self.string_variables.contains_key(name) {
            return Some(Ok(self.string_variables.slice(name, start, count)));
        }
        let name = simple_string_variable_name(name)?;
        Some(Ok(self.string_variables.slice(&name, start, count)))
    }
}

impl Interpreter {
    fn call_array_bound_function(&mut self, name: &str, args: Vec<Value>) -> BasicResult<Value> {
        if args.is_empty() || args.len() > 2 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let array_name = args[0].clone().into_string()?.to_ascii_uppercase();
        let Some(array) = self.array_ref(&array_name) else {
            return Err(self.err(ErrorCode::Undefined));
        };
        let dimension = if args.len() == 2 {
            args[1].as_number()?
        } else {
            1.0
        };
        if !dimension.is_finite() || dimension.fract() != 0.0 {
            return Err(self.err(ErrorCode::InvalidArgument));
        }
        if dimension < 1.0 || dimension > array.dims.len() as f64 {
            return Err(self.err(ErrorCode::IndexOutOfRange));
        }
        let dimension = dimension as usize;
        let value = if name.eq_ignore_ascii_case("LBOUND") {
            self.mat_base as f64
        } else {
            array.dims[dimension - 1] as f64
        };
        Ok(Value::number(value))
    }

    fn call_det_function(&mut self, args: Vec<Value>) -> BasicResult<Value> {
        if args.len() != 1 {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        let array_name = args[0].clone().into_string()?.to_ascii_uppercase();
        let Some(array) = self.array_ref(&array_name) else {
            return Err(self.err(ErrorCode::Undefined));
        };
        let matrix = self.array_to_numeric_matrix(array)?;
        Ok(Value::number(self.determinant_numeric_matrix(matrix)?))
    }

    fn call_user_function(&mut self, name: &str, args: Vec<Value>) -> BasicResult<Value> {
        let Some(fun) = self.functions.get(name) else {
            return Err(self.err(ErrorCode::Undefined));
        };
        let call_name = match fun {
            UserFunction::Single { name, .. } | UserFunction::Multi { name, .. } => name.clone(),
        };
        if args.is_empty() {
            if let Some(value) = self.active_function_variable(call_name.as_ref()) {
                return Ok(value);
            }
        }
        if self
            .function_call_stack
            .iter()
            .any(|active| active.as_ref() == call_name.as_ref())
        {
            return Err(self.err(ErrorCode::FunctionForbidden).with_detail(format!(
                "Recursive call to function '{call_name}' is not allowed."
            )));
        }
        match fun {
            UserFunction::Single { params, expr, .. } => {
                let params = params.clone();
                let body = if let Some(compiled) =
                    self.single_line_function_cache.get(call_name.as_ref())
                {
                    SingleLineFunctionBody::Compiled(compiled.clone())
                } else {
                    SingleLineFunctionBody::Source(expr.clone())
                };
                self.call_single_line_function(call_name, &params, body, args)
            }
            UserFunction::Multi {
                params,
                local_specs,
                start,
                uses_error_handling,
                ..
            } => {
                let params = params.clone();
                let local_specs = local_specs.clone();
                let start = start.clone();
                let uses_error_handling = *uses_error_handling;
                if params.len() != args.len() {
                    return Err(self.err(ErrorCode::ArgumentMismatch));
                }
                self.call_multiline_function(
                    call_name,
                    &params,
                    &local_specs,
                    args,
                    start,
                    uses_error_handling,
                )
            }
        }
    }

    #[inline(never)]
    fn call_single_line_function(
        &mut self,
        call_name: Rc<str>,
        params: &[String],
        body: SingleLineFunctionBody,
        args: Vec<Value>,
    ) -> BasicResult<Value> {
        if params.len() != args.len() {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }
        if args.iter().any(|arg| matches!(arg, Value::ArrayRef(_))) {
            return Err(self.err(ErrorCode::TypeMismatch));
        }

        // A fully prepared numeric body cannot call user code or replace
        // the table. Preserve exact values and absence, including duplicate
        // parameter names, by restoring saved slots in reverse order.
        const INLINE_PARAMS: usize = 4;
        if params.len() <= INLINE_PARAMS
            && params.iter().all(|p| !p.ends_with('$'))
            && args.iter().all(|v| matches!(v, Value::Number(_)))
        {
            if let SingleLineFunctionBody::Compiled(compiled) = &body {
                if let Some(fast) = &compiled.fast_numeric {
                    let mut saved = [(0usize, 0.0, false); INLINE_PARAMS];
                    for (n, (param, value)) in params.iter().zip(&args).enumerate() {
                        let Value::Number(value) = value else {
                            unreachable!()
                        };
                        let index = self.numeric_variables.slot_for_name(param);
                        let old = &mut self.numeric_variables.slots[index];
                        saved[n] = (index, old.value, old.present);
                        old.value = *value;
                        old.present = true;
                    }
                    self.function_call_stack.push(call_name);
                    let result = fast
                        .eval(self)
                        .map(Value::number)
                        .map_err(|error| self.with_current_line(error));
                    self.function_call_stack.pop();
                    for &(index, value, present) in saved[..params.len()].iter().rev() {
                        self.numeric_variables.slots[index] = NumericSlot { value, present };
                    }
                    return result;
                }
            }
        }

        let mut saved_numeric: Vec<(&str, Option<f64>)> = Vec::with_capacity(params.len());
        let mut saved_string: Vec<(&str, Option<String>)> = Vec::with_capacity(params.len());
        for param in params {
            if param.ends_with('$') {
                save_string_binding_ref(&self.string_variables, &mut saved_string, param);
            } else {
                save_numeric_binding_ref(&self.numeric_variables, &mut saved_numeric, param);
            }
        }

        self.function_call_stack.push(call_name.clone());
        let result = match self.bind_function_args(params, args) {
            Ok(()) => self.eval_single_line_function_body(call_name, body),
            Err(err) => Err(err),
        };
        self.function_call_stack.pop();
        restore_numeric_bindings_ref(&mut self.numeric_variables, saved_numeric);
        restore_string_bindings_ref(&mut self.string_variables, saved_string);

        if matches!(result, Ok(Value::ArrayRef(_))) {
            return Err(self.err(ErrorCode::TypeMismatch));
        }
        result
    }

    fn eval_single_line_function_body(
        &mut self,
        call_name: Rc<str>,
        body: SingleLineFunctionBody,
    ) -> BasicResult<Value> {
        let compiled = match body {
            SingleLineFunctionBody::Compiled(compiled) => compiled,
            SingleLineFunctionBody::Source(source) => {
                let expr =
                    compile_expression(source.trim()).map_err(|err| self.with_current_line(err))?;
                let fast_numeric = compile_fast_number_expr(&expr, true);
                let compiled = Rc::new(CompiledSingleLineFunctionBody { expr, fast_numeric });
                self.single_line_function_cache
                    .insert(call_name, compiled.clone());
                compiled
            }
        };
        let result = if let Some(fast) = &compiled.fast_numeric {
            fast.eval(self).map(Value::number)
        } else {
            eval_compiled(self, &compiled.expr)
        };
        result.map_err(|err| self.with_current_line(err))
    }

    fn bind_function_args(&mut self, params: &[String], args: Vec<Value>) -> BasicResult<()> {
        for (param, value) in params.iter().zip(args.into_iter()) {
            match value {
                Value::Number(n) => {
                    if param.ends_with('$') {
                        return Err(self.err(ErrorCode::TypeMismatch));
                    }
                    set_numeric_binding_ref(&mut self.numeric_variables, param, n);
                }
                Value::Str(s) => {
                    if !param.ends_with('$') {
                        return Err(self.err(ErrorCode::TypeMismatch));
                    }
                    set_string_binding_ref(&mut self.string_variables, param, s);
                }
                Value::ArrayRef(source) => {
                    let Some(mut array) = self.array_ref(&source).cloned() else {
                        return Err(self.err(ErrorCode::Undefined));
                    };
                    if param.ends_with('$') != array.is_string() {
                        return Err(self.err(ErrorCode::TypeMismatch));
                    }
                    array.clear_debug_write();
                    set_array_binding_ref(&mut self.arrays, param, array);
                }
            }
        }
        Ok(())
    }

    fn bind_function_args_vec(&mut self, params: &[String], args: Vec<Value>) -> BasicResult<()> {
        for (param, value) in params.iter().zip(args.into_iter()) {
            match value {
                Value::Number(n) => {
                    if param.ends_with('$') {
                        return Err(self.err(ErrorCode::TypeMismatch));
                    }
                    set_numeric_binding_ref(&mut self.numeric_variables, param, n);
                }
                Value::Str(s) => {
                    if !param.ends_with('$') {
                        return Err(self.err(ErrorCode::TypeMismatch));
                    }
                    set_string_binding_ref(&mut self.string_variables, param, s);
                }
                Value::ArrayRef(source) => {
                    let Some(array) = self.arrays.get(&source) else {
                        return Err(self.err(ErrorCode::Undefined));
                    };
                    if param.ends_with('$') != array.is_string() {
                        return Err(self.err(ErrorCode::TypeMismatch));
                    }
                    // Argument evaluation already resolved the caller's alias.
                    // Re-resolving here would confuse crossed formal names.
                    self.set_array_alias_binding(param, source);
                }
            }
        }
        Ok(())
    }

    fn bind_local_specs_vec<'a>(
        &mut self,
        local_specs: &'a [LocalSpec],
        saved_numeric: &mut Vec<(&'a str, Option<f64>)>,
        saved_string: &mut Vec<(&'a str, Option<String>)>,
        saved_arrays: &mut Vec<(&'a str, SavedArrayBinding)>,
        saved_aliases: &mut Vec<(&'a str, Option<String>)>,
    ) -> BasicResult<()> {
        for spec in local_specs {
            match spec {
                LocalSpec::Scalar(name) => {
                    if name.ends_with('$') {
                        save_string_binding_ref(&self.string_variables, saved_string, name);
                        set_string_binding_ref(&mut self.string_variables, name, String::new());
                    } else {
                        save_numeric_binding_ref(&self.numeric_variables, saved_numeric, name);
                        set_numeric_binding_ref(&mut self.numeric_variables, name, 0.0);
                    }
                }
                LocalSpec::Array { name, dims } => {
                    let mut evaluated = Vec::with_capacity(dims.len());
                    for dim in dims {
                        let value = self.eval_number(dim)?;
                        evaluated.push(
                            array_dimension_bound(value)
                                .map_err(|error| self.with_current_line(error))?,
                        );
                    }
                    let array = ArrayValue::try_new(name, evaluated)
                        .map_err(|error| self.with_current_line(error))?;
                    save_array_alias_binding_ref(&self.array_aliases, saved_aliases, name);
                    self.remove_array_alias_binding(name);
                    self.save_local_array_binding(saved_arrays, name);
                    set_array_binding_ref(&mut self.arrays, name, array);
                }
            }
        }
        Ok(())
    }

    fn execute_call(&mut self, args: &str) -> BasicResult<()> {
        if self.inside_multiline_function() {
            return Err(self.err(ErrorCode::FunctionForbidden));
        }
        let (name, arg_exprs) = parse_call_statement(args)?;
        let mut values = Vec::with_capacity(arg_exprs.len());
        for expr in arg_exprs {
            values.push(self.eval_sub_call_argument(&expr)?);
        }
        self.call_multiline_sub(&name, &mut values.into_iter())
    }

    fn execute_compiled_call(&mut self, compiled: &CompiledCall) -> BasicResult<()> {
        if self.inside_multiline_function() {
            return Err(self.err(ErrorCode::FunctionForbidden));
        }
        match compiled.args.as_ref() {
            [] => self.call_compiled_sub(compiled, &mut std::iter::empty()),
            [arg0] => {
                let value0 = self.eval_compiled_sub_call_argument(arg0)?;
                self.call_compiled_sub(compiled, &mut [value0].into_iter())
            }
            [arg0, arg1] => {
                let value0 = self.eval_compiled_sub_call_argument(arg0)?;
                let value1 = self.eval_compiled_sub_call_argument(arg1)?;
                self.call_compiled_sub(compiled, &mut [value0, value1].into_iter())
            }
            [arg0, arg1, arg2] => {
                let value0 = self.eval_compiled_sub_call_argument(arg0)?;
                let value1 = self.eval_compiled_sub_call_argument(arg1)?;
                let value2 = self.eval_compiled_sub_call_argument(arg2)?;
                self.call_compiled_sub(compiled, &mut [value0, value1, value2].into_iter())
            }
            [arg0, arg1, arg2, arg3] => {
                let value0 = self.eval_compiled_sub_call_argument(arg0)?;
                let value1 = self.eval_compiled_sub_call_argument(arg1)?;
                let value2 = self.eval_compiled_sub_call_argument(arg2)?;
                let value3 = self.eval_compiled_sub_call_argument(arg3)?;
                self.call_compiled_sub(compiled, &mut [value0, value1, value2, value3].into_iter())
            }
            args => {
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval_compiled_sub_call_argument(arg)?);
                }
                self.call_compiled_sub(compiled, &mut values.into_iter())
            }
        }
    }

    fn eval_sub_call_argument(&mut self, expr: &str) -> BasicResult<Value> {
        let trimmed = expr.trim();
        let compiled = if let Some(compiled) = self.expression_cache.get(trimmed) {
            compiled.clone()
        } else {
            let compiled = Rc::new(
                compile_expression(trimmed).map_err(|error| self.with_current_line(error))?,
            );
            self.expression_cache
                .insert(trimmed.to_string(), compiled.clone());
            compiled
        };
        // Grouping parentheses disappear in the expression tree. They do not
        // turn a whole-array SUB argument into a scalar or a private copy.
        if let Expr::Var(name) = compiled.as_ref() {
            if let Some(value) = self.array_reference(name) {
                return Ok(value);
            }
        }
        eval_compiled(self, compiled.as_ref()).map_err(|error| self.with_current_line(error))
    }

    fn eval_compiled_sub_call_argument(
        &mut self,
        compiled: &CompiledSubCallArgument,
    ) -> BasicResult<Value> {
        if let Some(name) = &compiled.array_candidate {
            if self.array_exists(name)
                && !self.numeric_variables.contains_key(name.as_ref())
                && !self.string_variables.contains_key(name.as_ref())
            {
                return Ok(Value::ArrayRef(
                    self.array_lookup_key(name.as_ref()).into_owned(),
                ));
            }
        }
        let result = if let Some(fast) = &compiled.fast_numeric {
            fast.eval(self).map(Value::number)
        } else {
            eval_compiled(self, &compiled.expr)
        };
        result.map_err(|e| self.with_current_line(e))
    }

    fn call_multiline_sub(
        &mut self,
        name: &str,
        args: &mut dyn ExactSizeIterator<Item = Value>,
    ) -> BasicResult<()> {
        if let Some((alias, name)) = name.split_once('.') {
            return self.call_imported_sub(alias, name, args.collect());
        }
        let Some(sub) = self.subs.get(name).cloned() else {
            return Err(self.err(ErrorCode::Undefined));
        };
        self.call_resolved_sub(sub, args)
    }

    fn call_compiled_sub(
        &mut self,
        compiled: &CompiledCall,
        args: &mut dyn ExactSizeIterator<Item = Value>,
    ) -> BasicResult<()> {
        if let Some((alias, name)) = compiled.name.split_once('.') {
            return self.call_imported_sub(alias, name, args.collect());
        }
        let cached = compiled.target.borrow();
        let sub = cached
            .as_ref()
            .filter(|(catalog, _)| *catalog == self.sub_runtime.sub_catalog_id)
            .map(|(_, sub)| sub.clone());
        drop(cached);
        let sub = if let Some(sub) = sub {
            sub
        } else {
            let Some(sub) = self.subs.get(compiled.name.as_ref()).cloned() else {
                return Err(self.err(ErrorCode::Undefined));
            };
            *compiled.target.borrow_mut() = Some((self.sub_runtime.sub_catalog_id, sub.clone()));
            sub
        };
        self.call_resolved_sub(sub, args)
    }

    fn call_resolved_sub(
        &mut self,
        sub: Rc<UserSub>,
        args: &mut dyn ExactSizeIterator<Item = Value>,
    ) -> BasicResult<()> {
        if self
            .sub_call_stack
            .iter()
            .any(|active| active.as_ref() == sub.name.as_ref())
        {
            return Err(self.err(ErrorCode::SubEndWithoutDef).with_detail(format!(
                "Recursive CALL to subroutine '{}' is not allowed.",
                sub.name
            )));
        }
        if sub.params.len() != args.len() {
            return Err(self.err(ErrorCode::ArgumentMismatch));
        }

        let mut saved = SubCallBindings::new(self, sub.as_ref());
        if let Err(err) = saved
            .bind_arguments(self, args)
            .and_then(|_| saved.bind_locals(self))
        {
            saved.restore(self);
            return Err(err);
        }

        let saved_current_line = self.current_line;
        let saved_for_len = self.for_stack.len();
        let saved_while_len = self.while_stack.len();
        let saved_gosub_len = self.gosub_stack.len();
        let saved_if_stack = std::mem::take(&mut self.if_stack);
        let saved_if_gosub_base = std::mem::replace(&mut self.if_gosub_base, saved_gosub_len);
        let saved_pending_if = self.pending_if_branch.take();
        let previous_sub_return = self.sub_return_requested;
        self.sub_return_requested = false;
        self.sub_call_stack.push(sub.name.clone());
        self.active_subs.push(ActiveSubFrame {
            name: self.debug_call_identity(&sub.name),
        });
        let run_result = if sub.uses_error_handling || self.routine_error_depth != 0 {
            self.run_routine_with_error_scope(sub.name.clone(), false, sub.start)
        } else {
            self.run_from(sub.start)
        };
        self.active_subs.pop();
        self.sub_call_stack.pop();

        self.for_stack.truncate(saved_for_len);
        self.while_stack.truncate(saved_while_len);
        if self.gosub_stack.len() > saved_gosub_len {
            self.unwind_interrupts_to_gosub_depth(saved_gosub_len);
        }
        self.gosub_stack.truncate(saved_gosub_len);
        self.if_stack = saved_if_stack;
        self.if_gosub_base = saved_if_gosub_base.min(self.gosub_stack.len());
        self.pending_if_branch = saved_pending_if;
        self.current_line = saved_current_line;
        self.sub_return_requested = previous_sub_return;
        saved.restore(self);

        run_result?;
        Ok(())
    }

    fn call_multiline_function(
        &mut self,
        name: Rc<str>,
        params: &[String],
        local_specs: &[LocalSpec],
        args: Vec<Value>,
        start: Cursor,
        uses_error_handling: bool,
    ) -> BasicResult<Value> {
        let references_previous_return = args
            .iter()
            .any(|arg| matches!(arg, Value::ArrayRef(source) if source == name.as_ref()));
        let mut saved_numeric: Vec<(&str, Option<f64>)> = Vec::with_capacity(params.len() + 1);
        let mut saved_string: Vec<(&str, Option<String>)> = Vec::with_capacity(params.len() + 1);
        let mut saved_arrays: Vec<(&str, SavedArrayBinding)> = Vec::with_capacity(params.len() + 1);
        let mut saved_aliases: Vec<(&str, Option<String>)> = Vec::with_capacity(params.len() + 1);
        for (param, arg) in params.iter().zip(&args) {
            if param.ends_with('$') {
                save_string_binding_ref(&self.string_variables, &mut saved_string, param);
            } else {
                save_numeric_binding_ref(&self.numeric_variables, &mut saved_numeric, param);
            }
            if matches!(arg, Value::ArrayRef(_)) {
                save_array_alias_binding_ref(&self.array_aliases, &mut saved_aliases, param);
            }
        }
        if name.ends_with('$') {
            save_string_binding_ref(&self.string_variables, &mut saved_string, name.as_ref());
        } else {
            save_numeric_binding_ref(&self.numeric_variables, &mut saved_numeric, name.as_ref());
        }
        if !references_previous_return {
            save_array_binding_ref(&self.arrays, &mut saved_arrays, name.as_ref());
        }

        self.function_call_stack.push(name.clone());
        if let Err(err) = self.bind_function_args_vec(&params, args) {
            self.function_call_stack.pop();
            restore_numeric_bindings_ref(&mut self.numeric_variables, saved_numeric);
            restore_string_bindings_ref(&mut self.string_variables, saved_string);
            self.restore_array_alias_bindings(saved_aliases);
            self.restore_array_bindings(saved_arrays);
            return Err(err);
        }
        if references_previous_return {
            // A function can receive its previous array result as an argument.
            // Its new return value must not share storage with that argument.
            save_array_alias_binding_ref(&self.array_aliases, &mut saved_aliases, name.as_ref());
            self.remove_array_alias_binding(name.as_ref());
            self.save_local_array_binding(&mut saved_arrays, name.as_ref());
        }
        if let Err(err) = self.bind_local_specs_vec(
            &local_specs,
            &mut saved_numeric,
            &mut saved_string,
            &mut saved_arrays,
            &mut saved_aliases,
        ) {
            self.function_call_stack.pop();
            restore_numeric_bindings_ref(&mut self.numeric_variables, saved_numeric);
            restore_string_bindings_ref(&mut self.string_variables, saved_string);
            self.restore_array_alias_bindings(saved_aliases);
            self.restore_array_bindings(saved_arrays);
            return Err(err);
        }

        let saved_current_line = self.current_line;
        let saved_for_len = self.for_stack.len();
        let saved_while_len = self.while_stack.len();
        let saved_gosub_len = self.gosub_stack.len();
        let saved_if_stack = std::mem::take(&mut self.if_stack);
        let saved_if_gosub_base = std::mem::replace(&mut self.if_gosub_base, saved_gosub_len);
        let saved_pending_if = self.pending_if_branch.take();
        let previous_function_return = self.function_return_requested;
        self.function_return_requested = false;
        self.active_functions.push(ActiveFunctionFrame {
            name: self.debug_call_identity(&name),
            return_value: None,
        });
        let run_result = if uses_error_handling || self.routine_error_depth != 0 {
            self.run_routine_with_error_scope(name.clone(), true, start)
        } else {
            self.run_from(start)
        };
        let active = self.active_functions.pop();
        let mut return_value = active.and_then(|frame| frame.return_value);
        let return_array = if let Some(Value::ArrayRef(source)) = &return_value {
            self.array_ref(source).cloned().map(|mut array| {
                array.clear_debug_write();
                array
            })
        } else {
            None
        };
        self.function_call_stack.pop();
        self.for_stack.truncate(saved_for_len);
        self.while_stack.truncate(saved_while_len);
        if self.gosub_stack.len() > saved_gosub_len {
            self.unwind_interrupts_to_gosub_depth(saved_gosub_len);
        }
        self.gosub_stack.truncate(saved_gosub_len);
        self.if_stack = saved_if_stack;
        self.if_gosub_base = saved_if_gosub_base.min(self.gosub_stack.len());
        self.pending_if_branch = saved_pending_if;
        self.current_line = saved_current_line;
        self.function_return_requested = previous_function_return;

        restore_numeric_bindings_ref(&mut self.numeric_variables, saved_numeric);
        restore_string_bindings_ref(&mut self.string_variables, saved_string);
        self.restore_array_alias_bindings(saved_aliases);
        self.restore_array_bindings(saved_arrays);
        run_result?;
        if let Some(array) = return_array {
            let array_name = name.to_string();
            self.arrays.insert(array_name.clone(), array);
            return_value = Some(Value::ArrayRef(array_name));
        }

        Ok(return_value.unwrap_or_else(|| Value::default_for_name(name.as_ref())))
    }
}

#[cfg(test)]
mod interpreter_tests {
    use super::*;

    #[test]
    fn mat_print_color_preserves_width_format_and_statement_scope() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .process_immediate(
                r#"DIM A(0),B(0),C(0):A(0)=1:B(0)=8:C(0)=9:MAT PRINT A;COLOR(2,4);USING "0#";B,;COLOR(1);C;COLOR();A"#,
            )
            .unwrap();
        assert_eq!(interpreter.output_col, 0);
        assert!(!interpreter.line_open);
        interpreter
            .process_immediate(r#"PRINT TAB(3);"z""#)
            .unwrap();
        assert_eq!(
            interpreter.take_output(),
            format!(
                concat!(
                    " 1\n\n",
                    "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255m{:>22}\x1b[39;49m\n\n",
                    "\x1b[38;2;255;255;255m\x1b[48;2;0;0;255m09\x1b[39;49m\n\n",
                    "\x1b[39;49m01\x1b[39;49m\n",
                    "  z\n",
                ),
                "08"
            )
        );
    }

    #[test]
    fn joined_mat_print_colors_each_block_and_leaves_the_separator_plain() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .process_immediate(
                r#"DIM A$(1),B$(1):A$(0)="x":A$(1)="long":B$(0)="1":B$(1)="2":MAT PRINT COLOR(2,4);A$ | " | " | COLOR(1);B$"#,
            )
            .unwrap();
        interpreter
            .process_immediate(r#"PRINT TAB(3);"z""#)
            .unwrap();
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255mx\x1b[39;49m | ",
                "\x1b[38;2;255;255;255m\x1b[48;2;0;0;255m1\x1b[39;49m\n",
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255mlong\x1b[39;49m | ",
                "\x1b[38;2;255;255;255m\x1b[48;2;0;0;255m2\x1b[39;49m\n",
                "  z\n",
            )
        );
    }

    #[test]
    fn mat_print_manual_escapes_suppress_generated_colors_for_the_statement() {
        for (statement, expected) in [
            (
                r#"DIM A$(0),B$(0):A$(0)=CHR$(27)+"[32m":B$(0)="green":MAT PRINT A$;COLOR(2,4);B$"#,
                "\x1b[32m\n\ngreen\n",
            ),
            (
                r#"DIM A$(2),B$(0):A$(0)="red":A$(1)=CHR$(27)+"[32m":A$(2)="green":B$(0)="tail":MAT PRINT COLOR(2);A$;COLOR(2);B$"#,
                "\x1b[38;2;255;0;0mred\x1b[39m\n\x1b[32m\ngreen\n\ntail\n",
            ),
            (
                r#"DIM A$(0),B$(0):A$(0)=CHR$(155)+"32m":B$(0)="green":MAT PRINT COLOR(2);A$;COLOR(2);B$"#,
                "\u{009b}32m\n\ngreen\n",
            ),
            (
                r#"DIM A$(0):A$(0)="\x1b[32m":MAT PRINT COLOR(2);A$"#,
                "\x1b[38;2;255;0;0m\\x1b[32m\x1b[39m\n",
            ),
        ] {
            let mut interpreter = Interpreter::new();
            interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
            interpreter.process_immediate(statement).unwrap();
            assert_eq!(interpreter.take_output(), expected, "{statement}");
        }
    }

    #[test]
    fn mat_print_color_restores_background_before_embedded_line_controls() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .process_immediate(
                r#"DIM A$(0):A$(0)="a"+CHR$(10)+"b"+CHR$(13)+"c":MAT PRINT COLOR(2,4);A$"#,
            )
            .unwrap();
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255ma\x1b[39;49m\n",
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255mb\x1b[39;49m\r",
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255mc\x1b[39;49m\n",
            )
        );
    }

    #[test]
    fn mat_print_color_observes_escapes_from_format_functions_and_nested_mat_print() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .program
            .load_text(
                r###"10 DIM A$(0):A$(0)="[32mgreen"
20 MAT PRINT USING FNFMT$();COLOR(2);A$
30 PRINT COLOR(2);FNRAW$();"[32mtail"
40 MAT PRINT COLOR(2);A$
50 END
100 DEF FNFMT$()
110 PRINT CHR$(27);
120 FNFMT$="##"
130 FNEND
200 DEF FNRAW$()
210 A$(0)=CHR$(27):MAT PRINT A$
220 A$(0)="red":FNRAW$=""
230 FNEND"###,
            )
            .unwrap();
        interpreter.run_loaded().unwrap();
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "\x1b[32mgreen\n",
                "\x1b\n[32mtail\n",
                "\x1b[38;2;255;0;0mred\x1b[39m\n",
            )
        );
    }

    #[test]
    fn mat_print_colors_are_restored_before_nested_calls_errors_and_resume() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .program
            .load_text(
                r#"10 ON ERROR GOTO 100
20 DIM A$(0):A$(0)="before"
30 MAT PRINT COLOR(2,4);A$;COLOR(FNBAD());A$
40 PRINT "outside"
50 END
100 PRINT "handler"
110 RESUME NEXT
200 DEF FNBAD()
210 PRINT "nested";
220 FNBAD=-1
230 FNEND"#,
            )
            .unwrap();
        interpreter.run_loaded().unwrap();
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255mbefore\x1b[39;49m\n",
                "nestedhandler\n",
                "outside\n",
            )
        );
    }

    #[test]
    fn mat_print_stops_after_a_modifier_function_ends_the_program() {
        for (modifier, function, value) in [
            ("USING FNSTOP$();", "FNSTOP$", "\"0#\""),
            ("COLOR(FNSTOP());", "FNSTOP", "2"),
        ] {
            let mut interpreter = Interpreter::new();
            interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
            interpreter
                .program
                .load_text(&format!(
                    "10 DIM A(0):MAT A=8\n\
                     20 MAT PRINT A;{modifier}A\n\
                     30 PRINT \"unreachable\"\n\
                     100 DEF {function}()\n\
                     110 {function}={value}\n\
                     120 END\n\
                     130 FNEND"
                ))
                .unwrap();
            interpreter.run_loaded().unwrap();
            assert_eq!(interpreter.take_output(), " 8\n", "{modifier}");
        }
    }

    #[test]
    fn print_color_preserves_columns_and_using() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .process_immediate(
                r##"ZONE 4:PRINT "a";COLOR("red");SPC(2);TAB(6);"b",USING "0#";8;COLOR("#0f0");9;"##,
            )
            .unwrap();
        assert_eq!(interpreter.output_col, 12);
        interpreter.process_immediate(r#"? "z""#).unwrap();
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "a",
                "\x1b[38;2;255;0;0m  \x1b[39m",
                "\x1b[38;2;255;0;0m  \x1b[39m",
                "\x1b[38;2;255;0;0mb\x1b[39m",
                "\x1b[38;2;255;0;0m  \x1b[39m",
                "\x1b[38;2;255;0;0m08\x1b[39m",
                "\x1b[38;2;0;255;0m09\x1b[39m",
                "z\n",
            )
        );
    }

    #[test]
    fn empty_using_restores_tab_and_numeric_format_without_resetting_color() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .process_immediate(r#"PRINT COLOR(2);USING "0.00";1.234;USING "";TAB(7);1.234"#)
            .unwrap();
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "\x1b[38;2;255;0;0m1.23\x1b[39m",
                "\x1b[38;2;255;0;0m  \x1b[39m",
                "\x1b[38;2;255;0;0m 1.234\x1b[39m\n",
            )
        );
    }

    #[test]
    fn print_color_retains_background_and_resets_both_defaults() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .process_immediate(r#"PRINT COLOR(2,4);"a";COLOR(1);"b";COLOR();"c";COLOR(3);"d";"#)
            .unwrap();
        assert_eq!(interpreter.output_col, 4);
        interpreter.process_immediate(r#"PRINT "z""#).unwrap();
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255ma\x1b[39;49m",
                "\x1b[38;2;255;255;255m\x1b[48;2;0;0;255mb\x1b[39;49m",
                "\x1b[39;49mc\x1b[39;49m",
                "\x1b[38;2;0;128;0m\x1b[49md\x1b[39;49m",
                "z\n",
            )
        );
    }

    #[test]
    fn print_color_resets_background_before_embedded_line_controls() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .process_immediate(
                r#"PRINT COLOR(2,4);"a"+CHR$(10)+"b"+CHR$(13)+"c"+CHR$(13)+CHR$(10)"#,
            )
            .unwrap();
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255ma\x1b[39;49m\n",
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255mb\x1b[39;49m\r",
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255mc\x1b[39;49m\r\n\n",
            )
        );
    }

    #[test]
    fn print_color_is_a_print_item_with_ordered_arguments() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .program
            .load_text(
                r#"10 ZONE 4
20 PRINT USING "0#";COLOR(FNPICK(2),FNPICK(4)),8;COLOR();9
30 END
100 DEF FNPICK(N)
110 ORDER$=ORDER$+CHR$(48+N)
120 FNPICK=N
130 FNEND"#,
            )
            .unwrap();
        interpreter.run_loaded().unwrap();
        assert_eq!(
            interpreter
                .eval_value("ORDER$")
                .unwrap()
                .into_string()
                .unwrap(),
            "24"
        );
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255m    \x1b[39;49m",
                "\x1b[38;2;255;0;0m\x1b[48;2;0;0;255m08\x1b[39;49m",
                "\x1b[39;49m09\x1b[39;49m\n",
            )
        );
        for source in [
            "A=COLOR(2)",
            "PRINT 1+COLOR(2)",
            "PRINT ABS(COLOR())",
            "PRINT COLOR(COLOR(2))",
        ] {
            assert_eq!(
                interpreter.process_immediate(source).unwrap_err().code,
                ErrorCode::ForbiddenExpression,
                "{source}"
            );
        }
        assert_eq!(
            interpreter
                .execute_print_to("COLOR(2)", PrintDestination::Graphics)
                .unwrap_err()
                .code,
            ErrorCode::ForbiddenExpression
        );
        assert_eq!(
            interpreter
                .process_immediate("PRINT COLOR(1,2,3)")
                .unwrap_err()
                .code,
            ErrorCode::ArgumentMismatch
        );
    }

    #[test]
    fn print_color_preserves_raw_escape_sequences_split_across_items() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        for statement in [
            r#"PRINT COLOR(2);"red";CHR$(27);"[32m";"green";COLOR(2);CHR$(27);"[39m""#,
            r#"PRINT CHR$(27);COLOR(2);"[32m";"green";CHR$(27);"[39m""#,
            r#"PRINT COLOR(2);CHR$(155);"32m";"green";CHR$(27);"[39m""#,
            r#"PRINT COLOR(2);"\x1b[32m""#,
        ] {
            interpreter.process_immediate(statement).unwrap();
        }
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "\x1b[38;2;255;0;0mred\x1b[39m\x1b[32mgreen\x1b[39m\n",
                "\x1b[32mgreen\x1b[39m\n",
                "\u{009b}32mgreen\x1b[39m\n",
                "\x1b[38;2;255;0;0m\\x1b[32m\x1b[39m\n",
            )
        );
    }

    #[test]
    fn print_color_respects_raw_escapes_written_by_nested_print() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .program
            .load_text(
                r#"10 PRINT COLOR(2);"red";COLOR(FNESC());"[32m";"green";CHR$(27);"[39m"
20 PRINT COLOR(2);"red"
30 END
100 DEF FNESC()
110 PRINT CHR$(27);
120 FNESC=2
130 FNEND"#,
            )
            .unwrap();
        interpreter.run_loaded().unwrap();
        assert_eq!(
            interpreter.take_output(),
            "\x1b[38;2;255;0;0mred\x1b[39m\x1b[32mgreen\x1b[39m\n\x1b[38;2;255;0;0mred\x1b[39m\n"
        );
    }

    #[test]
    fn print_color_is_scoped_across_nested_prints_and_resume() {
        let mut interpreter = Interpreter::new();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .program
            .load_text(
                r#"10 ON ERROR GOTO 100
20 PRINT COLOR(2);"first";COLOR(FNPICK(0));"second"
30 PRINT COLOR(2);"before";COLOR(FNPICK(1));"skipped"
40 PRINT "outside"
50 END
100 PRINT "handler"
110 RESUME NEXT
200 DEF FNPICK(FAIL)
210 PRINT "nested";
220 IF FAIL THEN ERROR 5
230 FNPICK=RGB(1,2,3)
240 FNEND"#,
            )
            .unwrap();
        interpreter.run_loaded().unwrap();
        assert_eq!(
            interpreter.take_output(),
            concat!(
                "\x1b[38;2;255;0;0mfirst\x1b[39mnested\x1b[38;2;1;2;3msecond\x1b[39m\n",
                "\x1b[38;2;255;0;0mbefore\x1b[39mnestedhandler\n",
                "outside\n",
            )
        );
    }

    #[test]
    fn print_color_checks_syntax_and_keeps_file_output_plain() {
        let directory = tempfile::tempdir().unwrap();
        let mut interpreter = Interpreter::new();
        interpreter.root_dir = directory.path().to_path_buf();
        interpreter.current_dir = directory.path().to_path_buf();
        interpreter.print_color_depth_for_test = Some(console::PrintColorDepth::TrueColor);
        interpreter
            .process_immediate(
                r#"OPEN "colors.txt" FOR OUTPUT AS #1:PRINT #1,COLOR("255,0,0",0);"A";TAB(4);COLOR();"B":CLOSE #1"#,
            )
            .unwrap();
        assert_eq!(
            fs::read_to_string(directory.path().join("colors.txt")).unwrap(),
            "A  B\n"
        );
        assert!(interpreter.take_output().is_empty());

        for source in ["PRINT COLOR", "PRINT COLOR ;", "PRINT COLOR 2,3;\"x\""] {
            assert_eq!(
                interpreter.process_immediate(source).unwrap_err().code,
                ErrorCode::Undefined,
                "{source}"
            );
        }
        assert_eq!(
            interpreter
                .process_immediate("PRINT COLOR(-1);\"x\"")
                .unwrap_err()
                .code,
            ErrorCode::InvalidArgument
        );
    }

    #[test]
    fn calls_without_local_error_statements_do_not_allocate_error_scopes() {
        let mut interpreter = Interpreter::new();
        interpreter
            .program
            .load_text(
                "10 FOR I=1 TO 1000:CALL Work:NEXT:END\n\
             100 DEF SUB Work\n110 A=FNValue(2)\n120 SUBEND\n\
             200 DEF FNValue(X)\n210 FNValue=X+1\n220 FNEND",
            )
            .unwrap();
        interpreter.run_loaded().unwrap();
        assert!(interpreter.procedural_errors.is_none());
        assert_eq!(interpreter.routine_error_depth, 0);
        assert_eq!(interpreter.numeric_variables.get("A"), Some(&3.0));
    }

    #[test]
    fn repeated_local_shadowing_reuses_reference_storage() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                "10 DIM source(0):source(0)=5\n\
             20 FOR iteration=1 TO 200\n\
             30 result=FNTouch(source)\n\
             40 NEXT iteration\n\
             50 END\n\
             100 DEF FNTouch(items)\n\
             110 LOCAL source(0)\n\
             120 items(0)=items(0)+1:source(0)=999\n\
             130 FNTouch=items(0)\n\
             140 FNEND",
            )
            .unwrap();
        interp.run_loaded().unwrap();
        assert_eq!(
            interp
                .array_ref("SOURCE")
                .unwrap()
                .get_number_direct_1d(0)
                .unwrap(),
            205.0
        );
        assert!(interp.array_aliases.is_empty());
        assert_eq!(interp.arrays.slots.len(), 2);
        assert_eq!(interp.arrays.iter().count(), 1);
    }

    #[test]
    fn axis_omitted_and_empty_spacing_is_automatic_while_zero_and_negative_stay_explicit() {
        let draw = |args: &str, vertical: bool| {
            let mut interp = Interpreter::new();
            interp.graphics_window_enabled = false;
            interp.graphics = Graphics::new(640);
            interp
                .graphics
                .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 20)))
                .unwrap();
            if vertical {
                interp.execute_yaxis(args).unwrap();
            } else {
                interp.execute_xaxis(args).unwrap();
            }
            interp.graphics.buffer().to_vec()
        };
        for vertical in [false, true] {
            let automatic = draw("", vertical);
            assert_eq!(automatic, draw(",-1,1", vertical));
            assert_eq!(automatic, draw("0.2", vertical));
            assert_eq!(draw("-0.2", vertical), draw("0.2", vertical));
            assert_ne!(automatic, draw("0", vertical));
            assert_ne!(automatic, draw("1", vertical));
        }
    }

    fn assert_number_results_match(
        source: &str,
        fast: BasicResult<f64>,
        generic: BasicResult<f64>,
    ) {
        match (fast, generic) {
            (Ok(fast), Ok(generic)) => {
                assert_eq!(
                    fast.to_bits(),
                    generic.to_bits(),
                    "{source}: fast={fast:?}, generic={generic:?}"
                );
            }
            (Err(fast), Err(generic)) => {
                assert_eq!(fast.code, generic.code, "{source}");
                assert_eq!(fast.line, generic.line, "{source}");
                assert_eq!(fast.detail, generic.detail, "{source}");
            }
            (fast, generic) => {
                panic!("{source}: fast={fast:?}, generic={generic:?}");
            }
        }
    }

    fn assert_fast_number_matches_generic(source: &str, angle_degrees: bool) {
        let expr = compile_expression(source).unwrap();
        let fast =
            compile_fast_number_expr(&expr, true).unwrap_or_else(|| panic!("{source} not fast"));
        let mut fast_interpreter = Interpreter::new();
        fast_interpreter.angle_degrees = angle_degrees;
        let mut generic_interpreter = Interpreter::new();
        generic_interpreter.angle_degrees = angle_degrees;

        let fast_result = fast.eval(&mut fast_interpreter);
        let generic_result = eval_compiled_number(&mut generic_interpreter, &expr);
        assert_number_results_match(source, fast_result, generic_result);
        assert_eq!(
            fast_interpreter.rng.next_f64().to_bits(),
            generic_interpreter.rng.next_f64().to_bits(),
            "{source}: RND consumption differs"
        );
    }

    fn compile_numeric_assignment_pair(
        source: &str,
    ) -> (CompiledNumericAssignment, Rc<CompiledAssignment>) {
        let reference = Rc::new(compile_assignment_statement(source).unwrap());
        let optimized = compile_cached_numeric_assignment(reference.clone())
            .unwrap_or_else(|| panic!("{source} should compile as a numeric assignment"));
        (optimized, reference)
    }

    fn compile_numeric_update_pair(
        source: &str,
    ) -> (CompiledNumericAssignment, Rc<CompiledAssignment>) {
        let pair = compile_numeric_assignment_pair(source);
        assert!(
            matches!(
                &pair.0,
                CompiledNumericAssignment::Scalar {
                    rhs: FastNumericScalarRhs::SelfUpdate(_),
                    ..
                }
            ),
            "{source} should compile as a scalar numeric self-update"
        );
        pair
    }

    fn compile_numeric_array_assignment_pair(
        source: &str,
    ) -> (CompiledNumericAssignment, Rc<CompiledAssignment>) {
        let pair = compile_numeric_assignment_pair(source);
        assert!(
            matches!(&pair.0, CompiledNumericAssignment::Array { .. }),
            "{source} should compile as a numeric array assignment"
        );
        pair
    }

    fn execute_numeric_assignment_candidate(
        interp: &mut Interpreter,
        compiled: &CompiledNumericAssignment,
    ) -> BasicResult<()> {
        interp.execute_cached_command(
            &CachedCommand::NumericAssignment(Rc::new(compiled.clone())),
            &mut Cursor {
                line_idx: 0,
                cmd_idx: 0,
            },
            &[],
        )
    }

    fn assert_fast_array_read_is_compiled(interp: &mut Interpreter, command: &str) {
        let CachedCommand::NumericAssignment(compiled) = interp.compile_cached_command(command)
        else {
            panic!("{command} should compile as a numeric scalar assignment");
        };
        let CompiledNumericAssignment::Scalar {
            rhs: FastNumericScalarRhs::Expr(rhs),
            ..
        } = compiled.as_ref()
        else {
            panic!("{command} should compile as an ordinary numeric expression");
        };
        assert!(
            matches!(
                rhs,
                FastNumberExpr::Array1 { .. } | FastNumberExpr::Array2 { .. }
            ),
            "{command} should use a fast array read"
        );
    }

    fn assert_fast_numeric_array_write_is_compiled(interp: &mut Interpreter, command: &str) {
        let CachedCommand::NumericAssignment(compiled) = interp.compile_cached_command(command)
        else {
            panic!("{command} should compile as a numeric assignment");
        };
        assert!(
            matches!(compiled.as_ref(), CompiledNumericAssignment::Array { .. }),
            "{command} should use a compiled numeric array target"
        );
    }

    fn cached_single_line_body(
        interp: &Interpreter,
        name: &str,
    ) -> Option<Rc<CompiledSingleLineFunctionBody>> {
        interp.single_line_function_cache.get(name).cloned()
    }

    #[test]
    fn graph_requires_the_compiled_expression_to_depend_on_x() {
        for source in ["X", "SIN(X)", "FNX(X)", "Y+X*2", "A(X+1)"] {
            let expr = compile_expression(source).unwrap();
            assert!(
                expression_uses_numeric_variable(&expr, "X"),
                "{source} should depend on X"
            );
        }
        for source in ["3", "Y*2", "SIN(1)", "X(1)"] {
            let expr = compile_expression(source).unwrap();
            assert!(
                !expression_uses_numeric_variable(&expr, "X"),
                "{source} should not depend on scalar X"
            );
        }

        let mut interp = Interpreter::new();
        interp.graphics_window_enabled = false;
        interp
            .graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 0)))
            .unwrap();

        for source in ["3", "Y*2", "\"3\""] {
            let error = interp.execute_graph(source).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidArgument, "GRAPH {source}");
        }

        interp.numeric_variables.insert("X".to_string(), 17.0);
        interp.execute_graph("X*X,0.5").unwrap();
        assert_eq!(interp.numeric_variables.get("X"), Some(&17.0));
    }

    #[test]
    fn graph_reports_non_numeric_results_after_restoring_x() {
        let mut interp = Interpreter::new();
        interp.graphics_window_enabled = false;
        interp
            .graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 0)))
            .unwrap();
        interp
            .program
            .load_text(
                r#"10 X=123.5
20 ON ERROR GOTO 100
30 GRAPH "CHR$(65+0*X)",0.5
40 FAILED=1
50 END
100 SEENERR=ERR:SEENERL=ERL:SEENX=X
110 END"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        assert_eq!(interp.numeric_variables.get("FAILED"), None);
        assert_eq!(interp.numeric_variables.get("SEENERR"), Some(&5.0));
        assert_eq!(interp.numeric_variables.get("SEENERL"), Some(&30.0));
        assert_eq!(interp.numeric_variables.get("SEENX"), Some(&123.5));
        assert_eq!(interp.numeric_variables.get("X"), Some(&123.5));
    }

    #[test]
    fn graph_keeps_internal_evaluation_errors_as_gaps() {
        let mut interp = Interpreter::new();
        interp.graphics_window_enabled = false;
        interp
            .graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 0)))
            .unwrap();
        interp.numeric_variables.insert("X".to_string(), 17.0);

        for expression in ["1/X,0.5", "X+\"A\",0.5"] {
            interp.execute_graph(expression).unwrap();
        }

        assert_eq!(interp.numeric_variables.get("X"), Some(&17.0));
    }

    #[test]
    fn ldir_command_keeps_fractional_degrees_and_rejects_non_finite_values() {
        let mut interp = Interpreter::new();
        interp.graphics_window_enabled = false;
        interp.process_immediate("MOVE 100,100").unwrap();
        interp.process_immediate("LDIR 22.5").unwrap();
        interp.process_immediate("LABEL \"A\"").unwrap();

        assert_eq!(interp.graphics.xpos(), 107.0);
        assert_eq!(interp.graphics.ypos(), 103.0);

        let error = interp.process_immediate("LDIR INF").unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
    }

    #[test]
    fn single_line_function_body_cache_stays_lazy_through_earlier_errors() {
        let mut uncalled = Interpreter::new();
        uncalled
            .program
            .load_text("5 X=9\n10 DEF FNBAD(X)=X+\n20 MARK=1")
            .unwrap();
        uncalled.run_loaded().unwrap();
        assert_eq!(uncalled.numeric_variables.get("MARK"), Some(&1.0));
        assert!(cached_single_line_body(&uncalled, "FNBAD").is_none());

        let arity_error = uncalled
            .call_user_function("FNBAD", Vec::new())
            .expect_err("arity must be checked before compiling the body");
        assert_eq!(arity_error.code, ErrorCode::ArgumentMismatch);
        let array_error = uncalled
            .call_user_function("FNBAD", vec![Value::ArrayRef("A".to_string())])
            .expect_err("array arguments must be rejected before compiling the body");
        assert_eq!(array_error.code, ErrorCode::TypeMismatch);
        let bind_error = uncalled
            .call_user_function("FNBAD", vec![Value::string("NO")])
            .expect_err("argument binding must happen before compiling the body");
        assert_eq!(bind_error.code, ErrorCode::TypeMismatch);
        assert_eq!(uncalled.numeric_variables.get("X"), Some(&9.0));
        assert!(uncalled.function_call_stack.is_empty());
        assert!(cached_single_line_body(&uncalled, "FNBAD").is_none());

        let mut called = Interpreter::new();
        called
            .program
            .load_text("10 X=9\n20 DEF FNBAD(X)=X+\n30 RESULT=FNBAD(1)")
            .unwrap();
        let error = called
            .run_loaded()
            .expect_err("the invalid body must fail only when called");
        assert_eq!(error.code, ErrorCode::Syntax);
        assert_eq!(error.line, Some(30));
        assert_eq!(called.numeric_variables.get("X"), Some(&9.0));
        assert!(called.function_call_stack.is_empty());
        assert!(cached_single_line_body(&called, "FNBAD").is_none());
    }

    #[test]
    fn single_line_function_body_cache_preserves_dynamic_value_rules() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 G=2:DIM A(1),B(1):A=5
20 DEF FNN(X)=X*G
30 DEF FNJOIN$(S$)=S$+"!"
40 DEF FNSTRING(X)="VALUE"
50 DEF FNNUMBER$(X)=X+1
60 DEF FNPICK()=A
70 DEF FNARRAY()=B
80 N1=FNN(3):S1$=FNJOIN$("OK")
90 S2$=FNSTRING(0):N2=FNNUMBER$(4)
100 G=5:N3=FNN(3):PICK=FNPICK()
110 BAD=FNARRAY()"#,
            )
            .unwrap();

        let error = interp
            .run_loaded()
            .expect_err("a bare array result must remain forbidden");
        assert_eq!(error.code, ErrorCode::TypeMismatch);
        assert_eq!(error.line, Some(110));
        assert_eq!(interp.numeric_variables.get("N1"), Some(&6.0));
        assert_eq!(interp.numeric_variables.get("N2"), Some(&5.0));
        assert_eq!(interp.numeric_variables.get("N3"), Some(&15.0));
        assert_eq!(interp.numeric_variables.get("PICK"), Some(&5.0));
        assert_eq!(
            interp.string_variables.get("S1$").map(String::as_str),
            Some("OK!")
        );
        assert_eq!(
            interp.string_variables.get("S2$").map(String::as_str),
            Some("VALUE")
        );

        for name in [
            "FNN",
            "FNJOIN$",
            "FNSTRING",
            "FNNUMBER$",
            "FNPICK",
            "FNARRAY",
        ] {
            assert!(cached_single_line_body(&interp, name).is_some(), "{name}");
        }
        assert!(cached_single_line_body(&interp, "FNN")
            .unwrap()
            .fast_numeric
            .is_some());
        assert!(cached_single_line_body(&interp, "FNJOIN$")
            .unwrap()
            .fast_numeric
            .is_none());
        assert!(cached_single_line_body(&interp, "FNNUMBER$")
            .unwrap()
            .fast_numeric
            .is_some());
        assert!(interp.function_call_stack.is_empty());
    }

    #[test]
    fn cached_single_line_functions_restore_duplicate_nested_and_alias_bindings() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 DIM A(2),B(2)
20 A(1)=7:B(1)=11:X=99:G=100:RESULT=0
30 DEF FNDUP(X,X)=X
40 DEF FNDOUBLE(X)=X*2
50 DEF FNOUTER(X)=FNDOUBLE(X+1)+X
60 DEF FNREAD(I)=P(I)+G
70 DEF SUB USE(P)
80 LOCAL G
90 G=3
100 RESULT=RESULT+FNREAD(1)
110 SUBEND
120 DUP=FNDUP(1,2):NESTED=FNOUTER(2)
130 CALL USE(A):CALL USE(B)
140 SAVEDX=X:AFTERG=G"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        assert_eq!(interp.numeric_variables.get("DUP"), Some(&2.0));
        assert_eq!(interp.numeric_variables.get("NESTED"), Some(&8.0));
        assert_eq!(interp.numeric_variables.get("RESULT"), Some(&24.0));
        assert_eq!(interp.numeric_variables.get("SAVEDX"), Some(&99.0));
        assert_eq!(interp.numeric_variables.get("X"), Some(&99.0));
        assert_eq!(interp.numeric_variables.get("AFTERG"), Some(&100.0));
        assert_eq!(interp.numeric_variables.get("G"), Some(&100.0));
        assert_eq!(interp.numeric_variables.get("I"), None);
        assert_eq!(interp.numeric_variables.get("P"), None);
        assert!(interp.array_aliases.get("P").is_none());
        assert!(cached_single_line_body(&interp, "FNREAD")
            .unwrap()
            .fast_numeric
            .is_some());
        assert!(cached_single_line_body(&interp, "FNOUTER")
            .unwrap()
            .fast_numeric
            .is_none());
    }

    #[test]
    fn single_line_function_body_cache_preserves_error_state_rng_and_unwind() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 RANDOMIZE 123
20 X=99
30 DEF FNFAIL(X)=RND+1/0
35 DEF FNSTATE()=ERR*1000+ERL
40 ON ERROR GOTO 80
50 Y=FNFAIL(1)
60 END
80 SAVEDX=X:SEENERR=ERR:SEENERL=ERL:STATE=FNSTATE():NEXTRND=RND
90 END"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        let mut expected_rng = SimpleRng::new(123);
        let _consumed_before_error = expected_rng.next_f64();
        let expected_next = expected_rng.next_f64();
        assert_eq!(interp.numeric_variables.get("SAVEDX"), Some(&99.0));
        assert_eq!(
            interp.numeric_variables.get("SEENERR"),
            Some(&(basic_error_number(&BasicError::new(ErrorCode::DivisionByZero)) as f64))
        );
        assert_eq!(interp.numeric_variables.get("SEENERL"), Some(&50.0));
        assert_eq!(
            interp.numeric_variables.get("STATE"),
            Some(
                &((basic_error_number(&BasicError::new(ErrorCode::DivisionByZero)) * 1000 + 50)
                    as f64)
            )
        );
        assert_eq!(
            interp.numeric_variables.get("NEXTRND"),
            Some(&expected_next)
        );
        assert_eq!(interp.numeric_variables.get("X"), Some(&99.0));
        assert!(interp.function_call_stack.is_empty());
    }

    #[test]
    fn single_line_function_body_cache_preserves_recursion_checks() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 X=88
20 DEF FNA(X)=FNB(X)
30 DEF FNB(X)=FNA(X)
40 RESULT=FNA(1)"#,
            )
            .unwrap();

        let error = interp
            .run_loaded()
            .expect_err("indirect recursion must remain forbidden");
        assert_eq!(error.code, ErrorCode::FunctionForbidden);
        assert_eq!(error.line, Some(40));
        assert_eq!(interp.numeric_variables.get("X"), Some(&88.0));
        assert!(interp.function_call_stack.is_empty());
    }

    #[test]
    fn single_line_function_body_cache_survives_clear_and_invalidates_on_definition() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text("10 DEF FNV(X)=X+G\n20 RESULT=FNV(1)")
            .unwrap();
        interp.run_loaded().unwrap();
        let first = cached_single_line_body(&interp, "FNV").unwrap();

        interp.process_immediate("CLEAR").unwrap();
        interp.numeric_variables.insert("G".to_string(), 9.0);
        assert_eq!(
            interp
                .call_user_function("FNV", vec![Value::number(2.0)])
                .unwrap()
                .as_number()
                .unwrap(),
            11.0
        );
        let after_clear = cached_single_line_body(&interp, "FNV").unwrap();
        assert!(Rc::ptr_eq(&first, &after_clear));

        interp.process_immediate("10 DEF FNV(X)=X+10").unwrap();
        interp.run_loaded().unwrap();
        assert_eq!(interp.numeric_variables.get("RESULT"), Some(&11.0));
        let redefined = cached_single_line_body(&interp, "FNV").unwrap();
        assert!(!Rc::ptr_eq(&after_clear, &redefined));

        interp.process_immediate("NEW").unwrap();
        assert!(interp.single_line_function_cache.is_empty());
    }

    #[test]
    fn multiline_redefinition_is_rejected_before_executing_or_caching_bodies() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 DEF FNV(X)=X+1
20 FIRST=FNV(1)
30 DEF FNV(X)
40 FNV=X+10
50 FNEND
60 SECOND=FNV(1)"#,
            )
            .unwrap();

        let error = interp.run_loaded().unwrap_err();

        assert_eq!(error.code, ErrorCode::DuplicateRoutineDefinition);
        assert_eq!(error.line, Some(30));
        assert_eq!(interp.numeric_variables.get("FIRST"), None);
        assert_eq!(interp.numeric_variables.get("SECOND"), None);
        assert!(cached_single_line_body(&interp, "FNV").is_none());
    }

    #[test]
    fn stop_notice_uses_error_style_without_becoming_an_error() {
        let mut interp = Interpreter::new();
        interp.ansi_output = true;
        interp.process_immediate("10 STOP").unwrap();

        interp.process_immediate("RUN").unwrap();

        assert_eq!(
            interp.take_output(),
            format!(
                "{}\n",
                console::error_text(true, "Line 10. Program stopped.")
            )
        );
        assert!(interp.stopped_cursor.is_some());
        assert!(interp.last_error.is_none());
    }

    #[test]
    fn graphical_line_editor_supports_unicode_navigation_and_deletion() {
        let mut editor = GraphicsLineEditor::default();
        for event in [
            GraphicsInputEvent::Character('a'),
            GraphicsInputEvent::Character('ñ'),
            GraphicsInputEvent::Character('o'),
            GraphicsInputEvent::Special(LEFT),
            GraphicsInputEvent::Character('i'),
            GraphicsInputEvent::Special(HOME),
            GraphicsInputEvent::Special(DELETE),
            GraphicsInputEvent::Special(END),
            GraphicsInputEvent::Special(BACKSPACE),
        ] {
            assert!(!editor.apply(event));
        }

        assert_eq!(editor.into_string(), "ñi");
    }

    #[test]
    fn graphical_line_editor_scrolls_only_its_viewport() {
        let mut editor = GraphicsLineEditor::default();
        for ch in "abcdef".chars() {
            editor.apply(GraphicsInputEvent::Character(ch));
        }

        assert_eq!(editor.viewport(5, true), ("cdef".to_string(), 4));
        assert_eq!(editor.viewport(5, false), ("bcdef".to_string(), 5));
    }

    #[test]
    fn clear_input_buffer_clears_pending_keys_without_clearing_variables() {
        let mut interp = Interpreter::new();
        interp.numeric_variables.insert("A".to_string(), 123.0);
        interp.key_queue.push_back(b'X');

        interp.clear_input_buffer();

        assert!(interp.key_queue.is_empty());
        assert_eq!(interp.numeric_variables.get("A").copied(), Some(123.0));
    }

    #[test]
    fn pause_returns_immediately_for_pending_console_key() {
        let mut interp = Interpreter::new();
        interp.key_queue.push_back(b'X');
        let mut cursor = Cursor {
            line_idx: 0,
            cmd_idx: 0,
        };
        let started = Instant::now();

        interp.execute_pause("1000", &mut cursor).unwrap();

        assert!(started.elapsed() < Duration::from_millis(100));
        assert!(interp.key_queue.is_empty());
    }

    #[test]
    fn handled_mouse_event_is_consumed_for_pause_and_not_replayed_at_prompt() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"100 A=A+1
110 RETURN"#,
            )
            .unwrap();
        interp.rebuild_command_cache();
        interp.mouse_handlers.insert("LEFTDOWN".to_string(), 100);
        interp.mouse_state = MouseSnapshot {
            x: 10,
            y: 20,
            left: true,
            right: false,
            event: "LEFTDOWN".to_string(),
        };
        interp.current_line = Some(20);
        interp.run_depth = 1;
        interp.graphics_window_used_this_run = true;

        interp.process_mouse_event().unwrap();

        assert_eq!(interp.numeric_variables.get("A").copied(), Some(1.0));
        assert_eq!(interp.current_line, Some(20));
        assert!(interp.mouse_event_consumed);

        interp.process_mouse_event().unwrap();
        assert_eq!(interp.numeric_variables.get("A").copied(), Some(1.0));

        interp.run_depth = 0;
        interp.mouse_event_consumed = false;
        interp.process_mouse_event().unwrap();
        assert_eq!(interp.numeric_variables.get("A").copied(), Some(1.0));
    }

    #[test]
    fn queued_mouse_events_are_delivered_after_handler_frame_polling() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"100 A=A+1
110 RETURN"#,
            )
            .unwrap();
        interp.rebuild_command_cache();
        interp.mouse_handlers.insert("LEFTDRAG".to_string(), 100);
        interp.current_line = Some(20);
        interp.run_depth = 1;
        interp.graphics_window_used_this_run = true;

        interp.update_mouse_state(MouseSnapshot {
            x: 10,
            y: 20,
            left: true,
            right: false,
            event: "LEFTDRAG".to_string(),
        });
        interp.update_mouse_state(MouseSnapshot {
            x: 15,
            y: 25,
            left: true,
            right: false,
            event: "LEFTDRAG".to_string(),
        });

        interp.process_mouse_event().unwrap();
        interp.process_mouse_event().unwrap();

        assert_eq!(interp.numeric_variables.get("A").copied(), Some(2.0));
        assert_eq!(interp.mouse_state.x, 15);
        assert_eq!(interp.mouse_state.y, 25);
        assert!(interp.mouse_event_queue.is_empty());
    }

    #[test]
    fn closing_stale_graphics_window_does_not_interrupt_unattached_run() {
        let mut interp = Interpreter::new();
        interp.current_line = Some(20);
        interp.graphics_window_used_this_run = false;

        interp.mark_graphics_window_user_closed();

        assert!(!interp.test_interrupt_requested);
        assert!(!interp.graphics_window_suppressed);
    }

    #[test]
    fn editor_identifier_cases_ignore_immediate_only_variables() {
        let mut interp = Interpreter::new();
        interp.process_immediate("x=1").unwrap();
        assert_eq!(interp.identifier_case.get("X"), Some(&"x".to_string()));
        assert!(!interp.program_identifier_case().contains_key("X"));

        interp.process_immediate("10 Foo=1").unwrap();
        interp.process_immediate("foo=2").unwrap();
        assert_eq!(interp.identifier_case.get("FOO"), Some(&"Foo".to_string()));
        assert_eq!(
            interp.program_identifier_case().get("FOO"),
            Some(&"Foo".to_string())
        );
    }

    #[test]
    fn line_edit_propagates_the_changed_spelling_to_stored_references() {
        let mut interp = Interpreter::new();
        interp.process_immediate("10 A=5").unwrap();
        interp.process_immediate("20 PRINT a").unwrap();
        interp.store_program_line("20 PRINT a", true).unwrap();
        assert_eq!(interp.program.list(), "10 a=5\n20 PRINT a\n");
        interp.process_immediate("DELETE 20").unwrap();
        assert_eq!(interp.program.list(), "10 a=5\n");

        interp.store_program_line("10 A=a+1", true).unwrap();
        assert_eq!(interp.program.get(10), Some(" A=A+1"));
    }

    #[test]
    fn fullscreen_new_lines_preserve_the_existing_identifier_style() {
        for new_line in ["5 x=2", "30 x=2"] {
            let mut interp = Interpreter::new();
            interp.process_immediate("10 X=10").unwrap();
            interp.process_immediate("20 PRINT x").unwrap();
            interp
                .apply_fullscreen_editor_lines(&[
                    "10 X=10".to_string(),
                    "20 PRINT X".to_string(),
                    new_line.to_string(),
                ])
                .unwrap();
            assert_eq!(interp.program.get(10), Some(" X=10"), "{new_line}");
            assert_eq!(interp.program.get(20), Some(" PRINT X"), "{new_line}");
            let added_line = numbered_line_number(new_line).unwrap();
            assert_eq!(interp.program.get(added_line), Some(" X=2"), "{new_line}");
            interp.process_immediate("LIST").unwrap();
            assert_eq!(interp.take_output(), interp.program.list());
        }
    }

    #[test]
    fn fullscreen_new_references_in_an_existing_line_preserve_identifier_style() {
        let mut interp = Interpreter::new();
        interp.process_immediate("10 X=10").unwrap();
        interp.process_immediate("20 PRINT 1").unwrap();
        interp
            .apply_fullscreen_editor_lines(&["10 X=10".to_string(), "20 PRINT x".to_string()])
            .unwrap();
        assert_eq!(interp.program.list(), "10 X=10\n20 PRINT X\n");
    }

    #[test]
    fn fullscreen_edit_preserves_known_spelling_in_changed_references() {
        let mut interp = Interpreter::new();
        interp.process_immediate("10 A=5").unwrap();
        interp.process_immediate("20 PRINT a").unwrap();
        interp
            .apply_fullscreen_editor_lines(&[
                "10 A=5".to_string(),
                "20 PRINT a".to_string(),
                "30 A=2".to_string(),
            ])
            .unwrap();
        assert_eq!(interp.program.list(), "10 A=5\n20 PRINT A\n30 A=2\n");
        interp.process_immediate("DELETE 20").unwrap();
        assert_eq!(interp.program.list(), "10 A=5\n30 A=2\n");
    }

    #[test]
    fn fullscreen_edit_preserves_known_spelling_when_multiple_lines_change() {
        let mut interp = Interpreter::new();
        interp.process_immediate("10 A=5").unwrap();
        interp.process_immediate("20 PRINT a").unwrap();
        interp
            .apply_fullscreen_editor_lines(&[
                "10 a=A+1".to_string(),
                "20 PRINT A ' new comment".to_string(),
            ])
            .unwrap();
        assert_eq!(
            interp.program.list(),
            "10 A=A+1\n20 PRINT A ' new comment\n"
        );
    }

    #[test]
    fn fullscreen_new_variables_take_the_first_visible_reference_spelling() {
        let mut interp = Interpreter::new();
        interp.process_immediate("10 X=10").unwrap();
        interp
            .apply_fullscreen_editor_lines(&[
                "10 x=10".to_string(),
                "20 DATA mivar".to_string(),
                "40 MiVar=2".to_string(),
                "30 PRINT mivar".to_string(),
            ])
            .unwrap();
        assert_eq!(
            interp.program.list(),
            "10 X=10\n20 DATA mivar\n30 PRINT MiVar\n40 MiVar=2\n"
        );
    }

    #[test]
    fn invalid_editor_input_preserves_stored_source_and_identifier_style() {
        let mut interp = Interpreter::new();
        interp.process_immediate("10 A=5").unwrap();
        let original = interp.program.list();
        assert!(interp.store_program_line("0 a=1", true).is_err());
        assert!(interp
            .apply_fullscreen_editor_lines(&["10 a=1".to_string(), "invalid".to_string()])
            .is_err());
        assert_eq!(interp.program.list(), original);
        assert_eq!(interp.identifier_case.get("A"), Some(&"A".to_string()));
    }

    #[test]
    fn texture_cache_tracks_string_variable_lifetime() {
        let mut interp = Interpreter::new();
        interp
            .process_immediate(r#"T$="2x2:ff000000ff000000ffffffff""#)
            .unwrap();
        interp
            .process_immediate("TRECTANGLE T$,10,10,30,30")
            .unwrap();
        assert_eq!(interp.graphics.test(15.0, 15.0), 0x0000ff);

        interp
            .process_immediate(r#"T$="2x2:111111111111222222222222""#)
            .unwrap();
        interp
            .process_immediate("TRECTANGLE T$,10,10,30,30")
            .unwrap();
        assert_eq!(interp.graphics.test(15.0, 15.0), 0x222222);

        interp.process_immediate("CLEAR").unwrap();
        assert!(interp
            .process_immediate("TRECTANGLE T$,10,10,30,30")
            .is_err());
    }

    #[test]
    fn debugger_string_edits_refresh_scalar_and_array_textures() {
        for array in [false, true] {
            let mut interp = Interpreter::new();
            interp.graphics_window_enabled = false;
            let (setup, variable, target) = if array {
                (
                    "DIM T$(1):T$(0)=\"2x2:ff000000ff000000ffffffff\"",
                    "T$(0)",
                    DebugEditTarget::ArrayElement {
                        name: "T$".into(),
                        indexes: vec![0],
                    },
                )
            } else {
                (
                    "T$=\"2x2:ff000000ff000000ffffffff\"",
                    "T$",
                    DebugEditTarget::Scalar("T$".into()),
                )
            };
            interp.program.load_text(&format!(
                "10 {setup}\n20 TRECTANGLE {variable},10,10,30,30\n30 TRECTANGLE {variable},10,10,30,30\n40 END"
            )).unwrap();
            let mut debugger = Debugger::interactive_editable(move |snapshot, _, access| {
                assert!(access
                    .set_variable(&target, DebugValue::Number(1.0))
                    .is_err());
                let fresh = access
                    .set_variable(
                        &target,
                        DebugValue::String("2x2:111111111111222222222222".into()),
                    )
                    .unwrap();
                assert_eq!(snapshot.location, fresh.location);
                Ok(DebugAction::Continue)
            });
            debugger.set_breakpoint(30, true);
            interp.set_debugger(debugger);
            assert_eq!(interp.run_loaded().unwrap(), RunOutcome::End);
            assert_eq!(interp.graphics.test(15.0, 15.0), 0x222222, "array={array}");
        }
    }

    #[test]
    fn cached_ink_plot_and_plotr_preserve_graphics_behavior() {
        let mut interp = Interpreter::new();
        interp.graphics_window_enabled = false;
        interp
            .program
            .load_text(
                r##"10 R=1:G=2:B=3
20 INK R,G,B
30 X=4:Y=5:PLOT X,Y
40 INK "#00FF00":PLOTR 1,2
50 R=0:G=0:B=12:INK R,G,B:PLOT 10,10
60 B=13:INK R,G,B:PLOT 11,10
70 INK 13:PLOT 12,10"##,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        assert_eq!(interp.graphics.test(4.0, 5.0), 0x010203);
        assert_eq!(interp.graphics.test(5.0, 7.0), 0x00ff00);
        assert_eq!(interp.graphics.test(10.0, 10.0), 0x00000c);
        assert_eq!(interp.graphics.test(11.0, 10.0), 0x00000d);
        assert_eq!(interp.graphics.test(12.0, 10.0), 0xadd8e6);
        assert_eq!(interp.graphics.xpos(), 12.0);
        assert_eq!(interp.graphics.ypos(), 10.0);

        interp.process_immediate("PAPER 0,0,13").unwrap();
        interp.process_immediate("CLG").unwrap();
        assert_eq!(interp.graphics.test(0.0, 0.0), 0x00000d);

        interp.process_immediate("PAPER 13").unwrap();
        interp.process_immediate("CLG").unwrap();
        assert_eq!(interp.graphics.test(0.0, 0.0), 0xadd8e6);
    }

    #[test]
    fn move_and_draw_cache_covers_every_supported_form_and_falls_back_to_raw() {
        let mut interp = Interpreter::new();

        for command in ["MOVE X,Y", "MOVER X,Y"] {
            assert!(
                matches!(
                    interp.compile_cached_command(command),
                    CachedCommand::Move(_)
                ),
                "{command}"
            );
        }
        for command in [
            "DRAW X,Y",
            "DRAW X,Y,C",
            "DRAW X1,Y1,X2,Y2",
            "DRAW X1,Y1,X2,Y2,C",
            "DRAWR X,Y",
            "DRAWR X,Y,C",
        ] {
            assert!(
                matches!(
                    interp.compile_cached_command(command),
                    CachedCommand::Draw(_)
                ),
                "{command}"
            );
        }
        for command in [
            "MOVE X",
            "MOVER X,,Y",
            "DRAW X",
            "DRAW X,Y,,Z",
            "DRAW X1,Y1,X2,Y2,C,Z",
            "DRAWR X,Y,C,Z",
        ] {
            assert!(
                matches!(
                    interp.compile_cached_command(command),
                    CachedCommand::Raw(_)
                ),
                "{command}"
            );
        }
    }

    #[test]
    fn call_cache_precompiles_arguments_and_falls_back_to_raw() {
        let mut interp = Interpreter::new();

        let CachedCommand::Call(compiled) =
            interp.compile_cached_command(r#"CALL WORK(A+1,T$+"!",Z)"#)
        else {
            panic!("valid CALL should use the compiled cache");
        };
        assert_eq!(compiled.name.as_ref(), "WORK");
        assert_eq!(compiled.args.len(), 3);
        assert!(compiled.args[0].fast_numeric.is_some());
        assert!(compiled.args[1].fast_numeric.is_none());
        assert_eq!(compiled.args[2].array_candidate.as_deref(), Some("Z"));

        assert!(matches!(
            interp.compile_cached_command("CALL EMPTY"),
            CachedCommand::Call(_)
        ));
        for command in ["CALL", "CALL WORK((1)", "CALL WORK(1,)"] {
            assert!(
                matches!(
                    interp.compile_cached_command(command),
                    CachedCommand::Raw(_)
                ),
                "{command}"
            );
        }
    }

    #[test]
    fn cached_call_preserves_parameters_locals_aliases_and_exit_sub() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 DIM Z(1),Z$(1),Q(1),Q$(1)
20 Z(0)=1:Z(1)=2:Z$(0)="a":Z$(1)="b":Q(0)=41:Q$(0)="global"
30 N=44:T$="persist":G=11:G$="outer":OUTER=77
40 DEF SUB INNER(B,B$)
50 B(0)=B(0)+10:B$(1)=B$(1)+"!"
60 SUBEND
70 DEF SUB OUTER(N,T$,A,A$)
80 LOCAL G,G$,Q(1),Q$(1)
90 G=100:G$="local":Q(0)=3:Q$(0)="q":OUTER=999
100 A(1)=N:A$(0)=T$
110 CALL INNER(A,A$)
120 EXIT SUB
130 A(1)=999
140 SUBEND
150 DEF SUB FIVE(A,B,C,D,E)
160 TOTAL=A+B+C+D+E
170 SUBEND
180 CALL OUTER(5,"hi",Z,Z$)
190 CALL FIVE(1,2,3,4,5)"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        assert_eq!(interp.numeric_variables.get("N"), Some(&44.0));
        assert_eq!(
            interp.string_variables.get("T$").map(String::as_str),
            Some("persist")
        );
        assert_eq!(interp.numeric_variables.get("G"), Some(&11.0));
        assert_eq!(
            interp.string_variables.get("G$").map(String::as_str),
            Some("outer")
        );
        assert_eq!(interp.numeric_variables.get("OUTER"), Some(&77.0));
        assert_eq!(interp.numeric_variables.get("TOTAL"), Some(&15.0));
        assert_eq!(
            interp.array_ref("Z").unwrap().get_number(&[0]).unwrap(),
            11.0
        );
        assert_eq!(
            interp.array_ref("Z").unwrap().get_number(&[1]).unwrap(),
            5.0
        );
        assert!(matches!(
            interp.array_ref("Z$").unwrap().get(&[0]).unwrap(),
            Value::Str(value) if value == "hi"
        ));
        assert!(matches!(
            interp.array_ref("Z$").unwrap().get(&[1]).unwrap(),
            Value::Str(value) if value == "b!"
        ));
        assert_eq!(
            interp.array_ref("Q").unwrap().get_number(&[0]).unwrap(),
            41.0
        );
        assert!(matches!(
            interp.array_ref("Q$").unwrap().get(&[0]).unwrap(),
            Value::Str(value) if value == "global"
        ));
    }

    #[test]
    fn compiled_call_errors_match_the_raw_call_path() {
        fn interpreter_with_work_sub() -> Interpreter {
            let mut interp = Interpreter::new();
            interp
                .program
                .load_text("10 DEF SUB WORK(X)\n20 SUBEND")
                .unwrap();
            interp.run_loaded().unwrap();
            interp.current_line = Some(900);
            interp
        }

        for call in ["WORK(1/0)", r#"WORK("X")"#, "WORK(1,2)", "MISSING(1)"] {
            let mut raw = interpreter_with_work_sub();
            let raw_error = raw.execute_call(call).expect_err(call);

            let mut compiled = interpreter_with_work_sub();
            let compiled_call = compile_call_statement(call).unwrap();
            let compiled_error = compiled
                .execute_compiled_call(&compiled_call)
                .expect_err(call);

            assert_eq!(compiled_error.code, raw_error.code, "{call}");
            assert_eq!(compiled_error.detail, raw_error.detail, "{call}");
            assert_eq!(compiled_error.line, raw_error.line, "{call}");
        }
    }

    #[test]
    fn single_line_function_bindings_restore_duplicate_and_nested_parameters() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 X=99:S$="outer"
20 DEF FNMIX$(X,X,S$,S$)=STR$(X)+S$
30 DEF FNINNER(X)=X+1
40 DEF FNOUTER(X)=FNINNER(X*2)+X
50 R$=FNMIX$(1,2,"a","b")
60 R=FNOUTER(3)"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        assert_eq!(
            interp.string_variables.get("R$").map(String::as_str),
            Some("2b")
        );
        assert_eq!(interp.numeric_variables.get("R"), Some(&10.0));
        assert_eq!(interp.numeric_variables.get("X"), Some(&99.0));
        assert_eq!(
            interp.string_variables.get("S$").map(String::as_str),
            Some("outer")
        );
        assert!(interp.function_call_stack.is_empty());
    }

    #[test]
    fn single_line_function_bindings_restore_after_binding_and_body_errors() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 DEF FNBIND(X,Y$)=X
20 DEF FNBODY(X)=X+1/0"#,
            )
            .unwrap();
        interp.run_loaded().unwrap();
        interp.numeric_variables.insert("X".to_string(), 91.0);
        interp
            .string_variables
            .insert("Y$".to_string(), "outer".to_string());

        let bind_error = interp
            .call_user_function("FNBIND", vec![Value::Number(1.0), Value::Number(2.0)])
            .expect_err("the second parameter has the wrong type");
        assert_eq!(bind_error.code, ErrorCode::TypeMismatch);
        assert_eq!(interp.numeric_variables.get("X"), Some(&91.0));
        assert_eq!(
            interp.string_variables.get("Y$").map(String::as_str),
            Some("outer")
        );
        assert!(interp.function_call_stack.is_empty());

        let body_error = interp
            .call_user_function("FNBODY", vec![Value::Number(3.0)])
            .expect_err("the function body divides by zero");
        assert_eq!(body_error.code, ErrorCode::DivisionByZero);
        assert_eq!(interp.numeric_variables.get("X"), Some(&91.0));
        assert!(interp.function_call_stack.is_empty());
    }

    #[test]
    fn cached_call_preserves_on_error_trace_and_recursion_rules() {
        let mut handled = Interpreter::new();
        handled.ansi_output = false;
        handled
            .program
            .load_text(
                r#"10 DEF SUB FAIL(X)
20 LOCAL L
30 L=X
40 ERROR 5
50 SUBEND
60 ON ERROR GOTO 100
70 TRON
80 CALL FAIL(7)
90 END
100 TROFF
110 PRINT ERR;ERL
120 END"#,
            )
            .unwrap();
        handled.run_loaded().unwrap();
        assert_eq!(handled.take_output(), "[80][20][30][40][100] 5  40\n");

        let mut recursive = Interpreter::new();
        recursive
            .program
            .load_text(
                r#"10 DEF SUB AGAIN
20 CALL AGAIN
30 SUBEND
40 CALL AGAIN"#,
            )
            .unwrap();
        let error = recursive
            .run_loaded()
            .expect_err("recursive CALL must fail");
        assert_eq!(error.code, ErrorCode::SubEndWithoutDef);
        assert_eq!(error.line, Some(20));

        let mut in_function = Interpreter::new();
        in_function
            .program
            .load_text(
                r#"10 DEF SUB WORK
20 SUBEND
30 DEF FNTRY()
40 CALL WORK
50 FNTRY=1
60 FNEND
70 PRINT FNTRY()"#,
            )
            .unwrap();
        let error = in_function
            .run_loaded()
            .expect_err("CALL inside multiline DEF FN must stay forbidden");
        assert_eq!(error.code, ErrorCode::FunctionForbidden);
        assert_eq!(error.line, Some(40));
    }

    #[test]
    fn timers_continue_to_fire_while_a_cached_call_is_running() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 DEF SUB WAIT
20 PAUSE 50
30 SUBEND
40 AFTER 1,1 GOSUB 100
50 CALL WAIT
60 END
100 FIRED=FIRED+1
110 RETURN"#,
            )
            .unwrap();
        let CachedCommand::NumericAssignment(_) = interp.compile_cached_command("FIRED=FIRED+1")
        else {
            panic!("timer handler assignment should compile as a numeric scalar assignment");
        };

        interp.run_loaded().unwrap();

        assert_eq!(interp.numeric_variables.get("FIRED"), Some(&1.0));
    }

    #[test]
    fn cached_move_and_draw_forms_match_immediate_execution_exactly() {
        let commands = [
            "CLG",
            r##"INK "#010203""##,
            "X=12:Y=14:MOVE X,Y",
            "DRAW X+18,Y,66051",
            "MOVER 3,5",
            r##"DRAWR 7,9,"#040506""##,
            "DRAW 70,20",
            r##"DRAW 75,25,"#070809""##,
            "DRAW 90,10,110,30",
            r##"DRAW 115,10,135,30,"#0A0B0C""##,
            "PLOT 140,20,855567",
            r##"PLOTR 2,3,"#101112""##,
            "MOVER 1,,2",
        ];

        let mut cached = Interpreter::new();
        cached.graphics_window_enabled = false;
        let program = commands
            .iter()
            .enumerate()
            .map(|(index, command)| format!("{} {command}", (index + 1) * 10))
            .collect::<Vec<_>>()
            .join("\n");
        cached.program.load_text(&program).unwrap();
        cached.run_loaded().unwrap();

        let mut immediate = Interpreter::new();
        immediate.graphics_window_enabled = false;
        for command in commands {
            immediate.process_immediate(command).unwrap();
        }

        assert_eq!(
            cached.graphics.capture_screen(),
            immediate.graphics.capture_screen()
        );
        assert_eq!(cached.graphics.xpos(), immediate.graphics.xpos());
        assert_eq!(cached.graphics.ypos(), immediate.graphics.ypos());
    }

    #[test]
    fn cached_move_and_draw_errors_match_immediate_execution() {
        for command in [
            "MOVE 1",
            "DRAW 1,2,3,4,5,6",
            "DRAWR 1,2,3,4",
            "MOVE 1/0,2",
            r#"MOVER "X",2"#,
            "DRAW 1,2,1/0",
            r#"DRAWR 1,2,"not-a-color""#,
        ] {
            let mut immediate = Interpreter::new();
            immediate.graphics_window_enabled = false;
            let immediate_error = immediate.process_immediate(command).expect_err(command);

            let mut cached = Interpreter::new();
            cached.graphics_window_enabled = false;
            cached.program.load_text(&format!("10 {command}")).unwrap();
            let cached_error = cached.run_loaded().expect_err(command);

            assert_eq!(cached_error.code, immediate_error.code, "{command}");
            assert_eq!(cached_error.detail, immediate_error.detail, "{command}");
            assert_eq!(cached_error.line, Some(10), "{command}");
        }
    }

    #[test]
    fn cached_filled_shapes_match_immediate_execution() {
        let commands = [
            "CLG",
            "C=66051:X=20:Y=20",
            "FRECTANGLE X,Y,X+40,Y+30,C",
            r##"FTRIANGLE 80,20,140,25,100,80,"#040506""##,
            "FCIRCLE 190,45,24,460809,.6",
            "RANDOMIZE 1234",
            r##"FRECTANGLE RND*WIDTH,RND*HEIGHT,RND*WIDTH,RND*HEIGHT,"#292A2B""##,
            r##"FTRIANGLE RND*WIDTH,RND*HEIGHT,RND*WIDTH,RND*HEIGHT,RND*WIDTH,RND*HEIGHT,"#2C2D2E""##,
            r##"FCIRCLE RND*WIDTH,RND*HEIGHT,8+RND*24,"#2F3031",.5+RND"##,
            "DEG",
            r##"FCIRCLE 260,45,28,"#0A0B0C",15,250,1.4"##,
            "RAD",
            "MOVE 330,45",
            r##"FCIRCLER 25,10,18,"#0D0E0F""##,
            r##"RECTANGLE 390,20,450,80,"#101112""##,
            r##"FILL 420,50,"#131415""##,
            r##"RECTANGLE 480,20,540,80,"#161718""##,
            "MOVE 510,50",
            r##"FILL "#191A1B""##,
            r##"INK "#222324":RECTANGLE 560,20,620,80,"#161718":FILL 590,50"##,
            r##"INK "#252627":RECTANGLE 10,100,60,150,"#161718":MOVE 35,125:FILL"##,
            "ORIGIN 0,0,30,610,450,30",
            r##"FRECTANGLE -50,-50,90,90,"#1C1D1E""##,
            r##"FTRIANGLE 500,400,680,300,560,560,"#1F2021""##,
            "ORIGIN 0,0",
        ];

        let mut cached = Interpreter::new();
        cached.graphics_window_enabled = false;
        let program = commands
            .iter()
            .enumerate()
            .map(|(index, command)| format!("{} {command}", (index + 1) * 10))
            .collect::<Vec<_>>()
            .join("\n");
        cached.program.load_text(&program).unwrap();
        cached.run_loaded().unwrap();

        let mut immediate = Interpreter::new();
        immediate.graphics_window_enabled = false;
        for command in commands {
            immediate.process_immediate(command).unwrap();
        }

        assert_eq!(
            cached.graphics.capture_screen(),
            immediate.graphics.capture_screen()
        );
        assert_eq!(cached.graphics.xpos(), immediate.graphics.xpos());
        assert_eq!(cached.graphics.ypos(), immediate.graphics.ypos());
    }

    #[test]
    fn unit_frectangle_preserves_coordinate_evaluation_and_drawing_state() {
        let mut rectangle = Interpreter::new();
        rectangle.graphics_window_enabled = false;
        rectangle
            .program
            .load_text(
                r#"10 RANDOMIZE 1234
20 SCREEN
30 PENWIDTH 4:MASK 0:MOVE 12,34
40 FRECTANGLE RND*0,RND*0,RND*0,RND*0,7
50 NEXTVALUE=RND"#,
            )
            .unwrap();
        rectangle.run_loaded().unwrap();

        let mut reference = Interpreter::new();
        reference.graphics_window_enabled = false;
        reference
            .program
            .load_text(
                r#"10 RANDOMIZE 1234
20 A=RND:B=RND:C=RND:D=RND
30 NEXTVALUE=RND"#,
            )
            .unwrap();
        reference.run_loaded().unwrap();

        assert_eq!(
            rectangle.numeric_variables.get("NEXTVALUE"),
            reference.numeric_variables.get("NEXTVALUE")
        );
        assert_ne!(rectangle.graphics.test(0.0, 0.0), 0);
        assert_eq!(rectangle.graphics.test(1.0, 0.0), 0);
        assert_eq!(rectangle.graphics.test(0.0, 1.0), 0);
        assert_eq!(rectangle.graphics.xpos(), 12.0);
        assert_eq!(rectangle.graphics.ypos(), 34.0);
    }

    #[test]
    fn screen_restores_pixels_for_hud_composition_and_validates_before_mutation() {
        let mut interp = Interpreter::new();
        interp.graphics_window_enabled = false;
        interp
            .process_immediate("INK 7:MOVE 12,34:PLOT 2,3,4")
            .unwrap();
        let image = interp.graphics.capture_screen();
        interp
            .string_variables
            .insert("IMAGE$".into(), image.clone().into());
        interp.process_immediate("CLG OFFSCREEN").unwrap();
        interp.process_immediate("SCREEN IMAGE$").unwrap();
        assert_eq!(interp.graphics.capture_screen(), image);
        assert!(interp.graphics.buffer_dirty());
        interp
            .process_immediate("LOCATE 1,1:GPRINT \"HUD\"")
            .unwrap();
        assert_ne!(interp.graphics.capture_screen(), image);

        let composed = interp.graphics.capture_screen();
        let error = interp
            .process_immediate("SCREEN \"1x1:ff0000\"")
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidValue);
        assert_eq!(interp.graphics.capture_screen(), composed);
    }

    #[test]
    fn python_reserved_words_are_rejected_as_assignment_names() {
        for source in [
            "SUB=6",
            "LET SUB=6",
            "DIM SUB(2)",
            "SIN=1",
            "TIME=1",
            r#"LEFT$="x""#,
            "BASE=1",
            "ROW=1",
            "COL=1",
            "OFFSCREEN=1",
            "TQUAD=1",
            "AND=1",
            "INF=1",
        ] {
            let mut interp = Interpreter::new();
            assert!(interp.process_immediate(source).is_err(), "{source}");
        }

        let mut interp = Interpreter::new();
        interp.process_immediate("A=1").unwrap();
        interp.process_immediate("A1=2").unwrap();
        interp.process_immediate("PRINT TIME").unwrap();
        interp.process_immediate("PRINT SIN(0)").unwrap();
    }

    #[test]
    fn closing_graphics_window_interrupts_run_after_graphics_use() {
        let mut interp = Interpreter::new();
        interp.current_line = Some(20);
        interp.graphics_window_used_this_run = true;

        interp.mark_graphics_window_user_closed();

        assert!(interp.test_interrupt_requested);
        assert!(interp.graphics_window_suppressed);
    }

    #[test]
    fn closing_graphics_window_preserves_sprites_until_interrupt_is_delivered() {
        let mut interp = Interpreter::new();
        interp.current_line = Some(20);
        interp.graphics_window_used_this_run = true;
        interp
            .graphics
            .draw_sprite("1x1:010203", 0.0, 0.0, None, Some(1), false)
            .unwrap();

        interp.mark_graphics_window_user_closed();

        assert!(interp.graphics.sprite_move(1, 1.0, 1.0, None).is_ok());
        assert!(interp
            .check_user_interrupt(&Cursor {
                line_idx: 0,
                cmd_idx: 0,
            })
            .is_err());
        assert!(interp.graphics.sprite_move(1, 2.0, 2.0, None).is_err());
    }

    #[test]
    fn closing_graphics_window_suppresses_reopen_until_next_immediate_command() {
        let mut interp = Interpreter::new();
        interp.current_line = Some(20);
        interp.graphics_window_used_this_run = true;

        interp.mark_graphics_window_user_closed();
        assert!(interp.graphics_window_suppressed);

        // The running program delivers the close request before the prompt
        // can accept another command.
        let error = interp
            .check_user_interrupt(&Cursor {
                line_idx: 0,
                cmd_idx: 0,
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::KeyboardInterrupt);

        interp.process_immediate("A=1").unwrap();
        assert!(!interp.graphics_window_suppressed);
    }

    #[test]
    fn dirty_graphics_are_presented_at_ctrl_c_run_boundary() {
        let mut interp = Interpreter::new();
        interp.current_line = Some(60);
        interp.run_depth = 1;
        interp.graphics_window_dirty = true;
        interp.graphics_window_used_this_run = true;

        assert!(interp.should_present_dirty_graphics_at_run_boundary());
    }

    #[test]
    fn dirty_graphics_are_not_presented_after_window_close_interrupt() {
        let mut interp = Interpreter::new();
        interp.current_line = Some(60);
        interp.run_depth = 1;
        interp.graphics_window_dirty = true;
        interp.graphics_window_used_this_run = true;

        interp.mark_graphics_window_user_closed();

        assert!(!interp.should_present_dirty_graphics_at_run_boundary());
    }

    #[test]
    fn fast_index_integer_round_trip_matches_fraction_check_at_float_boundaries() {
        let mut interp = Interpreter::new();
        let mut values = vec![
            0.0,
            -0.0,
            f64::from_bits(1),
            -f64::from_bits(1),
            f64::MIN_POSITIVE,
            -f64::MIN_POSITIVE,
            0.5,
            -0.5,
            1.0,
            -1.0,
            i32::MIN as f64,
            i32::MAX as f64,
            i32::MIN as f64 - 1.0,
            i32::MAX as f64 + 1.0,
            f64::MAX,
            f64::MIN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
            -f64::NAN,
        ];
        // The immediately adjacent representable values distinguish fractional
        // values from exact integers on both sides of the signed-i32 limits.
        for boundary in [1.0_f64, -1.0, i32::MIN as f64, i32::MAX as f64] {
            values.push(f64::from_bits(boundary.to_bits() - 1));
            values.push(f64::from_bits(boundary.to_bits() + 1));
        }
        let mut bits = 0x9e37_79b9_7f4a_7c15_u64;
        for _ in 0..2048 {
            bits = bits.wrapping_mul(6364136223846793005).wrapping_add(1);
            values.push(f64::from_bits(bits));
        }
        for value in values {
            let expected = if value.fract() != 0.0 {
                Err(ErrorCode::InvalidIndex)
            } else {
                Ok(value as i32)
            };
            let actual = eval_fast_index(&mut interp, &FastIndexExpr::Number(value))
                .map_err(|error| error.code);
            assert_eq!(actual, expected, "index bits {:016x}", value.to_bits());
        }
    }

    #[test]
    fn fast_index_leaves_preserve_conversion_and_array_read_errors() {
        let variable = compile_fast_index_expr(&compile_expression("I").unwrap(), false).unwrap();
        assert!(matches!(&variable, FastIndexExpr::Var { .. }));
        let mut interp = Interpreter::new();
        assert_eq!(eval_fast_index(&mut interp, &variable).unwrap(), 0);
        for (value, expected) in [
            (0.0, Ok(0)),
            (-0.0, Ok(0)),
            (2.0, Ok(2)),
            (-1.0, Ok(-1)),
            (i32::MAX as f64, Ok(i32::MAX)),
            (i32::MIN as f64, Ok(i32::MIN)),
            (i32::MAX as f64 + 1.0, Ok(i32::MAX)),
            (i32::MIN as f64 - 1.0, Ok(i32::MIN)),
            (1.0e100, Ok(i32::MAX)),
            (-1.0e100, Ok(i32::MIN)),
            (0.5, Err(ErrorCode::InvalidIndex)),
            (-0.5, Err(ErrorCode::InvalidIndex)),
            (f64::MIN_POSITIVE, Err(ErrorCode::InvalidIndex)),
            (f64::INFINITY, Err(ErrorCode::InvalidIndex)),
            (f64::NEG_INFINITY, Err(ErrorCode::InvalidIndex)),
            (f64::NAN, Err(ErrorCode::InvalidIndex)),
        ] {
            interp.numeric_variables.insert("I".to_string(), value);
            assert_eq!(
                eval_fast_index(&mut interp, &FastIndexExpr::Number(value)).map_err(|e| e.code),
                expected,
                "literal index {value:?}"
            );
            assert_eq!(
                eval_fast_index(&mut interp, &variable).map_err(|e| e.code),
                expected,
                "cached variable index {value:?}"
            );
        }

        let expression = compile_expression("A(I)").unwrap();
        let fast = compile_fast_number_expr(&expression, true).unwrap();
        let mut generic = Interpreter::new();
        for ctx in [&mut interp, &mut generic] {
            let mut array = ArrayValue::new("A", vec![2]);
            array.set_number_direct_1d(0, 11.0).unwrap();
            array.set_number_direct_1d(2, 23.0).unwrap();
            ctx.arrays.insert("A".to_string(), array);
        }
        for (index, expected) in [
            (-0.0, Ok(11.0)),
            (2.0, Ok(23.0)),
            (2.5, Err(ErrorCode::InvalidIndex)),
            (-1.0, Err(ErrorCode::IndexOutOfRange)),
            (3.0, Err(ErrorCode::IndexOutOfRange)),
            (1.0e100, Err(ErrorCode::IndexOutOfRange)),
            (f64::INFINITY, Err(ErrorCode::InvalidIndex)),
        ] {
            interp.numeric_variables.insert("I".to_string(), index);
            generic.numeric_variables.insert("I".to_string(), index);
            let actual = fast.eval(&mut interp);
            assert_eq!(actual.as_ref().map(|v| *v).map_err(|e| e.code), expected);
            assert_number_results_match(
                "A(I)",
                actual,
                eval_compiled_number(&mut generic, &expression),
            );
        }
    }

    #[test]
    fn fast_index_offsets_and_variable_pairs_preserve_ieee_and_bounds() {
        for source in ["A(I+1)", "A(1+I)", "A(I-1)", "A(1-I)", "A(I+S)", "A(I-S)"] {
            let expression = compile_expression(source).unwrap();
            let fast = compile_fast_number_expr(&expression, true).unwrap();
            for (index, shift) in [
                (2.0, 1.0),
                (0.5, 0.5),
                (0.5, -0.5),
                (-0.0, 0.0),
                (i32::MAX as f64 + 1.0, 1.0),
                (i32::MIN as f64 - 1.0, -1.0),
                (1.0e100, -1.0e100),
                (f64::MAX, f64::MAX),
                (f64::INFINITY, f64::NEG_INFINITY),
                (f64::NEG_INFINITY, f64::NEG_INFINITY),
                (f64::NAN, 1.0),
            ] {
                let mut candidate = Interpreter::new();
                let mut generic = Interpreter::new();
                for ctx in [&mut candidate, &mut generic] {
                    ctx.numeric_variables.insert("I".to_string(), index);
                    ctx.numeric_variables.insert("S".to_string(), shift);
                    let mut array = ArrayValue::new("A", vec![4]);
                    for position in 0..=4 {
                        array
                            .set_number_direct_1d(position, 10.0 + position as f64)
                            .unwrap();
                    }
                    ctx.arrays.insert("A".to_string(), array);
                }
                assert_number_results_match(
                    source,
                    fast.eval(&mut candidate),
                    eval_compiled_number(&mut generic, &expression),
                );
            }
        }
    }

    #[test]
    fn fast_index_composite_caches_rebind_and_respect_function_scope() {
        let expression = compile_expression("A(I+S)+A(I-1)").unwrap();
        let fast = compile_fast_number_expr(&expression, true).unwrap();
        let make_array = || {
            let mut array = ArrayValue::new("A", vec![4]);
            for position in 0..=4 {
                array
                    .set_number_direct_1d(position, 10.0 + position as f64)
                    .unwrap();
            }
            array
        };
        let mut first = Interpreter::new();
        first.arrays.insert("A".to_string(), make_array());
        first.numeric_variables.insert("I".to_string(), 1.0);
        first.numeric_variables.insert("S".to_string(), 1.0);
        assert_eq!(fast.eval(&mut first).unwrap(), 22.0);

        let mut second = Interpreter::new();
        second.arrays.insert("A".to_string(), make_array());
        second.numeric_variables.insert("S".to_string(), 1.0);
        second.numeric_variables.insert("OTHER".to_string(), 99.0);
        second.numeric_variables.insert("I".to_string(), 2.0);
        assert_eq!(fast.eval(&mut second).unwrap(), 24.0);
        assert_eq!(fast.eval(&mut first).unwrap(), 22.0);

        first.numeric_variables.clear();
        first.numeric_variables.insert("S".to_string(), 0.0);
        first.numeric_variables.insert("I".to_string(), 3.0);
        assert_eq!(fast.eval(&mut first).unwrap(), 25.0);
        first.numeric_variables.remove("I");
        first.set_array_alias_binding("I", "A".to_string());
        first.function_call_stack.push(Rc::from("FNREAD"));
        assert_eq!(
            fast.eval(&mut first).unwrap_err().code,
            ErrorCode::TypeMismatch
        );
    }

    #[test]
    fn fast_index_leaves_preserve_function_scope_and_composite_index_order() {
        let expression = compile_expression("A(I)").unwrap();
        let fast = compile_fast_number_expr(&expression, true).unwrap();
        let mut scoped = Interpreter::new();
        let mut array = ArrayValue::new("A", vec![1]);
        array.set_number_direct_1d(0, 11.0).unwrap();
        array.set_number_direct_1d(1, 17.0).unwrap();
        scoped.arrays.insert("A".to_string(), array);
        scoped.set_array_alias_binding("I", "A".to_string());
        assert_eq!(fast.eval(&mut scoped).unwrap(), 11.0);
        // A function's array-valued name must not use the absent-scalar zero.
        scoped.function_call_stack.push(Rc::from("FNREAD"));
        assert_eq!(
            fast.eval(&mut scoped).unwrap_err().code,
            ErrorCode::TypeMismatch
        );
        scoped.numeric_variables.insert("I".to_string(), 1.0);
        assert_eq!(fast.eval(&mut scoped).unwrap(), 17.0);
        scoped.function_call_stack.pop();

        let mut local = Interpreter::new();
        local
            .program
            .load_text(
                "10 DIM A(2):A(0)=11:A(1)=17:A(2)=23:I=2\n\
    20 FIRST=FNREAD(0):SECOND=FNREAD(1):OUTER=A(I)\n\
    30 END\n\
    100 DEF FNREAD(I)\n\
    110 LOCAL K\n\
    120 K=I\n\
    130 FNREAD=A(K)\n\
    140 FNEND",
            )
            .unwrap();
        local.run_loaded().unwrap();
        assert_eq!(local.numeric_variables.get("FIRST"), Some(&11.0));
        assert_eq!(local.numeric_variables.get("SECOND"), Some(&17.0));
        assert_eq!(local.numeric_variables.get("OUTER"), Some(&23.0));
        assert_eq!(local.numeric_variables.get("I"), Some(&2.0));
        assert!(!local.numeric_variables.contains_key("K"));

        for (source, index, expected, draws) in [
            ("M(I,RND+1/0)", 0.5, Err(ErrorCode::InvalidIndex), 0),
            ("M(I,RND+1/0)", 1.0, Err(ErrorCode::DivisionByZero), 1),
            ("M(RND*0+I,RND*0+1)", 0.5, Err(ErrorCode::InvalidIndex), 1),
            ("M(RND*0+I,RND*0+1)", 1.0, Ok(37.0), 2),
            ("M(I,RND*0+1)", -1.0, Err(ErrorCode::IndexOutOfRange), 1),
            ("M(RND+1/0,RND)", 1.0, Err(ErrorCode::DivisionByZero), 1),
            ("M(I+S,RND+1/0)", 0.0, Err(ErrorCode::InvalidIndex), 0),
            ("M(I+S,RND+1/0)", 0.5, Err(ErrorCode::DivisionByZero), 1),
            ("M(I-S,RND*0+1)", 1.5, Ok(37.0), 1),
            ("M(I+S,RND)", f64::INFINITY, Err(ErrorCode::Overflow), 0),
            ("M(I-S,RND)", f64::NAN, Err(ErrorCode::InvalidValue), 0),
        ] {
            let expression = compile_expression(source).unwrap();
            let fast = compile_fast_number_expr(&expression, true).unwrap();
            let mut candidate = Interpreter::new();
            let mut generic = Interpreter::new();
            for ctx in [&mut candidate, &mut generic] {
                ctx.rng = SimpleRng::new(1234);
                ctx.numeric_variables.insert("I".to_string(), index);
                ctx.numeric_variables.insert("S".to_string(), 0.5);
                let mut matrix = ArrayValue::new("M", vec![1, 1]);
                matrix.set_number_direct_2d(1, 1, 37.0).unwrap();
                ctx.arrays.insert("M".to_string(), matrix);
            }
            let actual = fast.eval(&mut candidate);
            assert_eq!(
                actual.as_ref().map(|v| *v).map_err(|e| e.code),
                expected,
                "{source}"
            );
            assert_number_results_match(
                source,
                actual,
                eval_compiled_number(&mut generic, &expression),
            );
            let mut expected_rng = SimpleRng::new(1234);
            for _ in 0..draws {
                expected_rng.next_f64();
            }
            let expected_next = expected_rng.next_f64().to_bits();
            assert_eq!(
                candidate.rng.next_f64().to_bits(),
                expected_next,
                "{source}: fast RNG order"
            );
            assert_eq!(
                generic.rng.next_f64().to_bits(),
                expected_next,
                "{source}: generic RNG order"
            );
        }
    }

    #[test]
    fn pi_compiles_as_fast_number_constant() {
        let expr = compile_expression("7*PI").unwrap();
        let fast = compile_fast_number_expr(&expr, false).expect("PI should stay on fast path");
        let mut interp = Interpreter::new();

        let value = fast.eval(&mut interp).unwrap();

        assert!((value - 7.0 * std::f64::consts::PI).abs() < 1e-12);
    }

    #[test]
    fn unary_numeric_builtins_share_the_compact_function_variant() {
        for name in ["ABS", "INT", "SQR", "SIN", "COS"] {
            let source = format!("{name}(X)");
            let expr = compile_expression(&source).unwrap();
            assert!(
                matches!(
                    compile_fast_number_expr(&expr, true).map(|node| match node {
                        FastNumberExpr::FunctionLeaf(node) => FastNumberExpr::Function1 {
                            function: node.function(),
                            arg: Box::new(FastNumberExpr::Number(0.0)),
                        },
                        node => node,
                    }),
                    Some(FastNumberExpr::Function1 {
                        function: FastNumberFunction::Abs
                            | FastNumberFunction::Int
                            | FastNumberFunction::Sqr
                            | FastNumberFunction::Sin
                            | FastNumberFunction::Cos,
                        ..
                    })
                ),
                "{source} must retain the original fast-function representation"
            );
        }

        for name in [
            "FIX", "SGN", "FRAC", "LOG", "LOG10", "EXP", "TAN", "ASN", "ACS", "ATN", "COT", "RTD",
            "DTR", "ROUND",
        ] {
            let source = format!("{name}(X)");
            let expr = compile_expression(&source).unwrap();
            assert!(
                matches!(
                    compile_fast_number_expr(&expr, true).map(|node| match node {
                        FastNumberExpr::FunctionLeaf(node) => FastNumberExpr::Function1 {
                            function: node.function(),
                            arg: Box::new(FastNumberExpr::Number(0.0)),
                        },
                        node => node,
                    }),
                    Some(FastNumberExpr::Function1 {
                        function: FastNumberFunction::Fix
                            | FastNumberFunction::Sgn
                            | FastNumberFunction::Frac
                            | FastNumberFunction::Log
                            | FastNumberFunction::Log10
                            | FastNumberFunction::Exp
                            | FastNumberFunction::Tan
                            | FastNumberFunction::Asn
                            | FastNumberFunction::Acs
                            | FastNumberFunction::Atn
                            | FastNumberFunction::Cot
                            | FastNumberFunction::Rtd
                            | FastNumberFunction::Dtr
                            | FastNumberFunction::Round,
                        ..
                    })
                ),
                "{source}"
            );
        }

        for source in [
            "ROUND(X,2)",
            "ROUND(X,RND)",
            "FIX(X,2)",
            "TAN()",
            r#"FIX("X")"#,
        ] {
            let expr = compile_expression(source).unwrap();
            assert!(
                compile_fast_number_expr(&expr, true).is_none(),
                "{source} must retain the generic evaluator"
            );
        }
    }

    #[test]
    fn unary_numeric_fast_builtins_match_generic_values_boundaries_and_errors() {
        for source in [
            "FIX(1.75)",
            "FIX(-1.75)",
            "FIX(-0)",
            "FIX(INF)",
            "FIX(FRAC(INF))",
            "SGN(3)",
            "SGN(-3)",
            "SGN(0)",
            "SGN(-0)",
            "SGN(INF)",
            "SGN(FRAC(INF))",
            "FRAC(1.75)",
            "FRAC(-1.75)",
            "FRAC(INF)",
            "LOG(1)",
            "LOG(EXP(1))",
            "LOG(FRAC(INF))",
            "LOG10(1000)",
            "LOG10(INF)",
            "LOG10(FRAC(INF))",
            "EXP(-1000)",
            "EXP(1)",
            "TAN(PI/4)",
            "TAN(INF)",
            "TAN(FRAC(INF))",
            "ASN(-1)",
            "ASN(.5)",
            "ASN(1)",
            "ACS(-1)",
            "ACS(.5)",
            "ACS(1)",
            "ATN(-2)",
            "ATN(0)",
            "ATN(INF)",
            "ATN(FRAC(INF))",
            "COT(PI/4)",
            "COT(INF)",
            "COT(FRAC(INF))",
            "RTD(PI)",
            "RTD(INF)",
            "RTD(FRAC(INF))",
            "DTR(180)",
            "DTR(INF)",
            "DTR(FRAC(INF))",
            "ROUND(1.5)",
            "ROUND(-1.5)",
            "ROUND(INF)",
            "ROUND(FRAC(INF))",
            "FIX(RND*10)+SGN(RND-.5)+FRAC(RND*10)+ROUND(RND*10)+TAN(RND/10)",
        ] {
            assert_fast_number_matches_generic(source, false);
        }

        for source in [
            "LOG(0)",
            "LOG(-1)",
            "LOG10(0)",
            "LOG10(-1)",
            "EXP(1000)",
            "EXP(INF)",
            "EXP(FRAC(INF))",
            "ASN(1.0000001)",
            "ASN(-1.0000001)",
            "ASN(FRAC(INF))",
            "ACS(1.0000001)",
            "ACS(-1.0000001)",
            "ACS(FRAC(INF))",
            "COT(0)",
            "FIX(1/0)",
            "ROUND(1/0)",
            "LOG(EXP(1000))",
            "LOG(0)+EXP(1000)",
            "EXP(1000)+LOG(0)",
            "EXP(RND*0+1000)",
            "LOG(RND*0-1)",
            "COT(RND*0)",
            "LOG(RND*0-1)+EXP(RND*0+1000)",
        ] {
            assert_fast_number_matches_generic(source, false);
        }
    }

    #[test]
    fn unary_numeric_fast_builtins_follow_dynamic_degree_and_radian_modes() {
        for angle_degrees in [false, true] {
            for source in [
                "SIN(.5)", "COS(.5)", "TAN(.5)", "ASN(.5)", "ACS(.5)", "ATN(.5)", "COT(.5)",
                "RTD(.5)", "DTR(.5)",
            ] {
                assert_fast_number_matches_generic(source, angle_degrees);
            }
        }

        let expr =
            compile_expression("TAN(.5)+ASN(.5)+ACS(.5)+ATN(.5)+COT(.5)+RTD(.5)+DTR(.5)").unwrap();
        let fast = compile_fast_number_expr(&expr, true).unwrap();
        let mut interpreter = Interpreter::new();
        let radians = fast.eval(&mut interpreter).unwrap();
        interpreter.angle_degrees = true;
        let degrees = fast.eval(&mut interpreter).unwrap();
        assert_ne!(radians.to_bits(), degrees.to_bits());

        for source in ["RTD(.5)", "DTR(.5)"] {
            let expr = compile_expression(source).unwrap();
            let fast = compile_fast_number_expr(&expr, true).unwrap();
            interpreter.angle_degrees = false;
            let radians = fast.eval(&mut interpreter).unwrap();
            interpreter.angle_degrees = true;
            let degrees = fast.eval(&mut interpreter).unwrap();
            assert_eq!(radians.to_bits(), degrees.to_bits(), "{source}");
        }
    }

    #[test]
    fn unary_numeric_fast_builtin_errors_preserve_on_error_resume_next() {
        let mut interp = Interpreter::new();
        for command in ["A=LOG(0)", "B=EXP(1000)", "C=FIX(1/0)"] {
            let CachedCommand::NumericAssignment(compiled) = interp.compile_cached_command(command)
            else {
                panic!("{command} should compile as a numeric assignment");
            };
            assert!(
                matches!(
                    compiled.as_ref(),
                    CompiledNumericAssignment::Scalar {
                        rhs: FastNumericScalarRhs::Expr(_),
                        ..
                    }
                ),
                "{command} should use the fast numeric evaluator"
            );
        }

        interp
            .program
            .load_text(
                r#"10 ON ERROR GOTO 100
20 A=LOG(0)
30 B=EXP(1000)
40 C=FIX(1/0)
50 DONE=1
60 END
100 CODES=CODES*100+ERR
110 LINES=LINES*100+ERL
120 RESUME NEXT"#,
            )
            .unwrap();
        interp.run_loaded().unwrap();

        assert_eq!(interp.numeric_variables.get("CODES"), Some(&260706.0));
        assert_eq!(interp.numeric_variables.get("LINES"), Some(&203040.0));
        assert_eq!(interp.numeric_variables.get("DONE"), Some(&1.0));
        assert!(interp.last_error.is_none());
    }

    #[test]
    fn inf_is_a_fast_constant_and_string_variables_never_become_fast_numbers() {
        let inf = compile_expression("INF").unwrap();
        assert!(matches!(
            compile_fast_number_expr(&inf, false),
            Some(FastNumberExpr::Number(value))
                if value.is_infinite() && value.is_sign_positive()
        ));

        let string = compile_expression("S$").unwrap();
        assert!(compile_fast_number_expr(&string, false).is_none());
        let mixed = compile_expression("S$+1").unwrap();
        assert!(compile_fast_number_expr(&mixed, false).is_none());
    }

    #[test]
    fn fast_variables_preserve_inf_clear_and_function_frame_semantics() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 X=7
20 DEF FNM(V)
30 FNM=V
40 FNEND
50 GOSUB 200
60 PRINT VALUE;FNM(X)
70 CLEAR
80 X=11:GOSUB 200
90 PRINT VALUE;FNM(X)
100 END
200 CONSTANT=INF
210 VALUE=X
220 RETURN"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        assert_eq!(interp.take_output(), " 7  7\n 11  11\n");
        assert_eq!(interp.numeric_variables.get("VALUE"), Some(&11.0));
        assert_eq!(interp.numeric_variables.get("X"), Some(&11.0));
        assert!(interp
            .numeric_variables
            .get("CONSTANT")
            .is_some_and(|value| value.is_infinite() && value.is_sign_positive()));
        assert!(interp.active_functions.is_empty());
        assert!(interp.function_call_stack.is_empty());
    }

    #[test]
    fn console_refocus_after_run_requires_current_graphics_use() {
        let mut interp = Interpreter::new();
        interp.graphics_window_used_this_run = false;

        assert!(!interp.should_refocus_console_after_run(false));

        interp.graphics_window_used_this_run = true;
        assert!(interp.should_refocus_console_after_run(false));
    }

    #[test]
    fn console_refocus_after_run_skips_window_close_interrupt() {
        let mut interp = Interpreter::new();
        interp.graphics_window_used_this_run = true;

        assert!(!interp.should_refocus_console_after_run(true));
    }

    #[test]
    fn graphics_keyboard_is_used_only_after_current_run_uses_window() {
        let mut interp = Interpreter::new();
        interp.current_line = Some(20);
        interp.graphics_window_used_this_run = false;
        assert!(!interp.current_run_uses_graphics_window());

        interp.graphics_window_used_this_run = true;
        assert!(interp.current_run_uses_graphics_window());

        interp.current_line = None;
        assert!(!interp.current_run_uses_graphics_window());
    }

    #[test]
    fn mouse_events_do_not_interrupt_until_current_run_claims_window() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"100 A=A+1
110 RETURN"#,
            )
            .unwrap();
        interp.rebuild_command_cache();
        interp.mouse_handlers.insert("LEFTDOWN".to_string(), 100);
        interp.mouse_state = MouseSnapshot {
            x: 10,
            y: 20,
            left: true,
            right: false,
            event: "LEFTDOWN".to_string(),
        };
        interp.current_line = Some(20);
        interp.run_depth = 1;
        interp.graphics_window_used_this_run = false;

        interp.process_mouse_event().unwrap();
        assert_eq!(interp.numeric_variables.get("A").copied(), None);
        assert!(!interp.mouse_event_consumed);

        interp.graphics_window_used_this_run = true;
        interp.process_mouse_event().unwrap();
        assert_eq!(interp.numeric_variables.get("A").copied(), Some(1.0));
        assert!(interp.mouse_event_consumed);
    }

    #[test]
    fn stale_graphics_window_uses_coarse_pump_interval_during_unattached_run() {
        let mut interp = Interpreter::new();
        interp.current_line = Some(20);
        interp.graphics_window_used_this_run = false;
        assert_eq!(
            interp.graphics_window_pump_interval(),
            STALE_GRAPHICS_WINDOW_PUMP_INTERVAL
        );

        interp.graphics_window_used_this_run = true;
        assert_eq!(
            interp.graphics_window_pump_interval(),
            ACTIVE_GRAPHICS_WINDOW_PUMP_INTERVAL
        );

        interp.current_line = None;
        assert_eq!(
            interp.graphics_window_pump_interval(),
            ACTIVE_GRAPHICS_WINDOW_PUMP_INTERVAL
        );
    }

    #[test]
    fn mouse_reads_without_window_do_not_claim_graphics_window() {
        let mut interp = Interpreter::new();
        interp.current_line = Some(20);
        interp.graphics_window_used_this_run = false;

        interp.prepare_mouse_read().unwrap();

        assert!(!interp.graphics_window_used_this_run);
    }

    #[test]
    fn mouse_reads_follow_active_scale_and_restore_physical_origin() {
        let mut interp = Interpreter::new();
        interp
            .graphics
            .set_origin(91, 73, Some((40, 240, 300, 100)))
            .unwrap();
        interp
            .graphics
            .set_scale(Some((-1.0, 1.0, -1.0, 1.0, 10)))
            .unwrap();
        interp.mouse_state = MouseSnapshot {
            x: 140,
            y: 200,
            ..MouseSnapshot::default()
        };

        assert_eq!(interp.eval_number("MOUSEX").unwrap(), 0.0);
        assert_eq!(interp.eval_number("MOUSEY").unwrap(), 0.0);

        interp.graphics.set_scale(None).unwrap();
        assert_eq!(interp.eval_number("MOUSEX").unwrap(), 49.0);
        assert_eq!(interp.eval_number("MOUSEY").unwrap(), 127.0);
    }

    #[test]
    fn numeric_zero_slot_reads_keep_presence_and_signed_values() {
        let cache = CachedNumericSlot::default();
        let mut variables = NumericVariables::default();
        assert_eq!(variables.get_cached_or_zero("A", &cache).to_bits(), 0);
        assert_eq!(variables.get_cached("A", &cache), None);
        assert!(!variables.contains_key("A"));

        let index = cache.index.get();
        for bits in [
            (-0.0_f64).to_bits(),
            0x7ff8_0000_0000_0042,
            7.5_f64.to_bits(),
        ] {
            let value = f64::from_bits(bits);
            variables.insert_cached("A", &cache, value);
            assert_eq!(variables.get_cached_or_zero("A", &cache).to_bits(), bits);
            assert_eq!(variables.get_resolved_or_zero(index).to_bits(), bits);
            assert_eq!(variables.remove("A").unwrap().to_bits(), bits);
            assert_eq!(variables.get_cached_or_zero("A", &cache).to_bits(), 0);
            assert_eq!(variables.get_resolved_or_zero(index).to_bits(), 0);
            assert_eq!(variables.get_cached("A", &cache), None);
            assert_eq!(variables.remove("A"), None);
        }

        // NEXT and self-updates have separate absent-variable behavior: an
        // absent slot receives the delta itself, including its negative zero.
        assert_eq!(
            variables.add_to_slot(index, -0.0).to_bits(),
            (-0.0_f64).to_bits()
        );
        assert!(variables.contains_key("A"));
    }

    #[test]
    fn numeric_zero_slot_reads_follow_local_restore_and_clear() {
        let expression = compile_number_expression("A").unwrap();
        let mut interp = Interpreter::new();
        interp.numeric_variables.insert("A".to_string(), -0.0);
        assert_eq!(
            expression.eval(&mut interp).unwrap().to_bits(),
            (-0.0_f64).to_bits()
        );

        let specs = [LocalSpec::Scalar("A".to_string())];
        let mut saved_numeric = Vec::new();
        let mut saved_string = Vec::new();
        let mut saved_arrays = Vec::new();
        let mut saved_aliases = Vec::new();
        interp
            .bind_local_specs_vec(
                &specs,
                &mut saved_numeric,
                &mut saved_string,
                &mut saved_arrays,
                &mut saved_aliases,
            )
            .unwrap();
        assert_eq!(expression.eval(&mut interp).unwrap().to_bits(), 0);
        assert_eq!(interp.numeric_variables.get("A"), Some(&0.0));
        interp.numeric_variables.insert("A".to_string(), 91.0);
        restore_numeric_bindings_ref(&mut interp.numeric_variables, saved_numeric);
        assert_eq!(
            expression.eval(&mut interp).unwrap().to_bits(),
            (-0.0_f64).to_bits()
        );

        restore_numeric_bindings_ref(&mut interp.numeric_variables, vec![("A", None)]);
        assert_eq!(expression.eval(&mut interp).unwrap().to_bits(), 0);
        assert_eq!(interp.numeric_variables.get("A"), None);
        interp.process_immediate("A=42").unwrap();
        assert_eq!(expression.eval(&mut interp).unwrap(), 42.0);
        interp.process_immediate("CLEAR").unwrap();
        assert_eq!(expression.eval(&mut interp).unwrap().to_bits(), 0);
        assert_eq!(interp.numeric_variables.get("A"), None);
    }

    #[test]
    fn numeric_zero_slot_failed_assignments_preserve_rng_and_first_error() {
        let (optimized, reference) = compile_numeric_assignment_pair("RESULT=ABSENT+RND+A(3)");
        let prepare = || {
            let mut interp = Interpreter::new();
            interp.current_line = Some(40);
            interp.numeric_variables.insert("RESULT".to_string(), 73.0);
            interp.numeric_variables.insert("ABSENT".to_string(), 99.0);
            interp.numeric_variables.remove("ABSENT");
            interp
                .arrays
                .insert("A".to_string(), ArrayValue::new("A", vec![2]));
            interp
        };
        let mut fast = prepare();
        let mut normal = prepare();
        let fast_error = execute_numeric_assignment_candidate(&mut fast, &optimized).unwrap_err();
        let normal_error = normal
            .execute_compiled_assignment(reference.as_ref())
            .unwrap_err();
        assert_eq!(fast_error.code, ErrorCode::IndexOutOfRange);
        assert_eq!(fast_error.line, Some(40));
        assert_eq!(fast_error.code, normal_error.code);
        assert_eq!(fast_error.line, normal_error.line);
        assert_eq!(fast.numeric_variables.get("RESULT"), Some(&73.0));
        assert_eq!(fast.numeric_variables.get("ABSENT"), None);
        assert_eq!(fast.rng.next_f64(), normal.rng.next_f64());
    }

    #[test]
    fn numeric_direct_1d_bounds_keep_rank_index_type_error_order() {
        for name in ["A", "A$"] {
            let mut array = ArrayValue::new(name, vec![2]);
            for index in [i32::MIN, -1, 3, i32::MAX] {
                assert_eq!(
                    array.get_number_direct_1d(index).unwrap_err().code,
                    ErrorCode::IndexOutOfRange
                );
                assert_eq!(
                    array.set_number_direct_1d(index, 7.0).unwrap_err().code,
                    ErrorCode::IndexOutOfRange
                );
            }
            for index in [0, 2] {
                if name.ends_with('$') {
                    assert_eq!(
                        array.get_number_direct_1d(index).unwrap_err().code,
                        ErrorCode::TypeMismatch
                    );
                    assert_eq!(
                        array.set_number_direct_1d(index, 7.0).unwrap_err().code,
                        ErrorCode::TypeMismatch
                    );
                } else {
                    assert_eq!(array.get_number_direct_1d(index).unwrap().to_bits(), 0);
                    array.set_number_direct_1d(index, -0.0).unwrap();
                    assert_eq!(
                        array.get_number_direct_1d(index).unwrap().to_bits(),
                        (-0.0_f64).to_bits()
                    );
                    assert_eq!(
                        array.get_number(&[index]).unwrap().to_bits(),
                        (-0.0_f64).to_bits()
                    );
                }
            }
            let mut wrong_rank = ArrayValue::new(name, vec![1, 1]);
            for index in [-1, 0, i32::MAX] {
                assert_eq!(
                    wrong_rank.get_number_direct_1d(index).unwrap_err().code,
                    ErrorCode::InvalidIndex
                );
                assert_eq!(
                    wrong_rank
                        .set_number_direct_1d(index, 7.0)
                        .unwrap_err()
                        .code,
                    ErrorCode::InvalidIndex
                );
            }
        }
    }

    #[test]
    fn numeric_slots_preserve_presence_clear_remove_and_table_identity() {
        let cache = CachedNumericSlot::default();
        let mut first = NumericVariables::default();

        assert_eq!(first.get_cached("A", &cache), None);
        assert!(!first.contains_key("A"));
        first.insert_cached("A", &cache, 7.0);
        assert_eq!(first.get_cached("A", &cache), Some(7.0));
        assert_eq!(first.remove("A"), Some(7.0));
        assert_eq!(first.remove("A"), None);
        first.insert_cached("A", &cache, 8.0);
        let first_table_id = first.table_id;
        first.clear();
        assert_ne!(first.table_id, first_table_id);
        assert!(first.names.is_empty());
        assert!(first.slots.is_empty());
        assert_eq!(first.get_cached("A", &cache), None);

        let shared_cache = cache.clone();
        let mut second = NumericVariables::default();
        second.insert("B".to_string(), 1.0);
        second.insert("A".to_string(), 9.0);
        assert_eq!(second.get_cached("A", &shared_cache), Some(9.0));
        assert_eq!(first.get_cached("A", &cache), None);
    }

    #[test]
    fn numeric_assignment_cache_covers_scalar_and_array_fast_rhs_and_immediate_stays_normal() {
        let mut interp = Interpreter::new();
        let CachedCommand::NumericAssignment(self_update) = interp.compile_cached_command("A=A+1")
        else {
            panic!("A=A+1 should compile as a numeric scalar assignment");
        };
        assert!(matches!(
            self_update.as_ref(),
            CompiledNumericAssignment::Scalar {
                rhs: FastNumericScalarRhs::SelfUpdate(_),
                ..
            }
        ));

        for source in ["A=B+A", "A=(A+1)+2"] {
            let CachedCommand::NumericAssignment(compiled) = interp.compile_cached_command(source)
            else {
                panic!("{source} should compile as a numeric scalar assignment");
            };
            assert!(
                matches!(
                    compiled.as_ref(),
                    CompiledNumericAssignment::Scalar {
                        rhs: FastNumericScalarRhs::Expr(_),
                        ..
                    }
                ),
                "{source} should retain the complete fast expression"
            );
        }

        let CachedCommand::NumericAssignment(array) = interp.compile_cached_command("A(0)=A(0)+1")
        else {
            panic!("numeric array target should use the numeric assignment command");
        };
        assert!(matches!(
            array.as_ref(),
            CompiledNumericAssignment::Array { .. }
        ));
        assert!(!matches!(
            interp.compile_cached_command("A$=A$+\"X\""),
            CachedCommand::NumericAssignment(_)
        ));

        interp.process_immediate("A=2").unwrap();
        interp.process_immediate("A=A+3").unwrap();
        assert_eq!(interp.numeric_variables.get("A"), Some(&5.0));
    }

    #[test]
    fn fast_numeric_scalar_expr_matches_normal_path() {
        let (optimized, reference) = compile_numeric_assignment_pair("A=B+C*2");
        assert!(matches!(
            &optimized,
            CompiledNumericAssignment::Scalar {
                rhs: FastNumericScalarRhs::Expr(_),
                ..
            }
        ));
        let mut fast = Interpreter::new();
        let mut normal = Interpreter::new();
        for interp in [&mut fast, &mut normal] {
            interp.numeric_variables.insert("B".to_string(), 4.0);
            interp.numeric_variables.insert("C".to_string(), 7.0);
        }

        execute_numeric_assignment_candidate(&mut fast, &optimized).unwrap();
        normal
            .execute_compiled_assignment(reference.as_ref())
            .unwrap();

        assert_eq!(fast.numeric_variables.get("A"), Some(&18.0));
        assert_eq!(
            fast.numeric_variables.get("A"),
            normal.numeric_variables.get("A")
        );
    }

    #[test]
    fn fast_numeric_scalar_expr_matches_rng_and_error_order_without_writing() {
        let (optimized, reference) = compile_numeric_assignment_pair("A=RND+1/0");
        assert!(matches!(
            &optimized,
            CompiledNumericAssignment::Scalar {
                rhs: FastNumericScalarRhs::Expr(_),
                ..
            }
        ));
        let mut fast = Interpreter::new();
        let mut normal = Interpreter::new();
        fast.current_line = Some(35);
        normal.current_line = Some(35);
        fast.numeric_variables.insert("A".to_string(), 11.0);
        normal.numeric_variables.insert("A".to_string(), 11.0);

        let fast_error = execute_numeric_assignment_candidate(&mut fast, &optimized)
            .expect_err("division by zero should abort the assignment");
        let normal_error = normal
            .execute_compiled_assignment(reference.as_ref())
            .expect_err("division by zero should abort the assignment");

        assert_eq!(fast_error.code, ErrorCode::DivisionByZero);
        assert_eq!(fast_error.line, Some(35));
        assert_eq!(fast_error.code, normal_error.code);
        assert_eq!(fast_error.line, normal_error.line);
        assert_eq!(fast.numeric_variables.get("A"), Some(&11.0));
        assert_eq!(
            fast.numeric_variables.get("A"),
            normal.numeric_variables.get("A")
        );
        assert_eq!(fast.rng.next_f64(), normal.rng.next_f64());
    }

    #[test]
    fn fast_numeric_scalar_update_matches_normal_path_for_absent_variable() {
        let (optimized, reference) = compile_numeric_update_pair("A=A+3");
        let mut fast = Interpreter::new();
        let mut normal = Interpreter::new();
        fast.current_line = Some(20);
        normal.current_line = Some(20);

        execute_numeric_assignment_candidate(&mut fast, &optimized).unwrap();
        normal
            .execute_compiled_assignment(reference.as_ref())
            .unwrap();

        assert_eq!(fast.numeric_variables.get("A"), Some(&3.0));
        assert_eq!(
            fast.numeric_variables.get("A"),
            normal.numeric_variables.get("A")
        );
    }

    #[test]
    fn fast_numeric_scalar_update_matches_normal_rng_and_error_order_without_writing() {
        let (optimized, reference) = compile_numeric_update_pair("A=A+(RND+1/0)");
        let mut fast = Interpreter::new();
        let mut normal = Interpreter::new();
        fast.current_line = Some(40);
        normal.current_line = Some(40);
        fast.numeric_variables.insert("A".to_string(), 11.0);
        normal.numeric_variables.insert("A".to_string(), 11.0);

        let fast_error = execute_numeric_assignment_candidate(&mut fast, &optimized)
            .expect_err("division by zero should abort the update");
        let normal_error = normal
            .execute_compiled_assignment(reference.as_ref())
            .expect_err("division by zero should abort the assignment");

        assert_eq!(fast_error.code, ErrorCode::DivisionByZero);
        assert_eq!(fast_error.line, Some(40));
        assert_eq!(fast_error.code, normal_error.code);
        assert_eq!(fast_error.line, normal_error.line);
        assert_eq!(fast.numeric_variables.get("A"), Some(&11.0));
        assert_eq!(
            fast.numeric_variables.get("A"),
            normal.numeric_variables.get("A")
        );
        assert_eq!(fast.rng.next_f64(), normal.rng.next_f64());
    }

    #[test]
    fn fast_numeric_scalar_update_matches_normal_path_for_local_shadowing() {
        let (optimized, reference) = compile_numeric_update_pair("A=A+3");

        let run_local = |fast_update: Option<&CompiledNumericAssignment>| {
            let mut interp = Interpreter::new();
            interp.numeric_variables.insert("A".to_string(), 100.0);
            let specs = [LocalSpec::Scalar("A".to_string())];
            let mut saved_numeric = Vec::new();
            let mut saved_string = Vec::new();
            let mut saved_arrays = Vec::new();
            let mut saved_aliases = Vec::new();
            interp
                .bind_local_specs_vec(
                    &specs,
                    &mut saved_numeric,
                    &mut saved_string,
                    &mut saved_arrays,
                    &mut saved_aliases,
                )
                .unwrap();
            interp.active_subs.push(ActiveSubFrame {
                name: Rc::from("WORK"),
            });

            if let Some(compiled) = fast_update {
                execute_numeric_assignment_candidate(&mut interp, compiled).unwrap();
            } else {
                interp
                    .execute_compiled_assignment(reference.as_ref())
                    .unwrap();
            }
            let local = interp.numeric_variables.get("A").copied();

            interp.active_subs.pop();
            restore_numeric_bindings_ref(&mut interp.numeric_variables, saved_numeric);
            let restored = interp.numeric_variables.get("A").copied();
            (local, restored)
        };

        let fast = run_local(Some(&optimized));
        let normal = run_local(None);
        assert_eq!(fast, (Some(3.0), Some(100.0)));
        assert_eq!(fast, normal);
    }

    #[test]
    fn fast_numeric_scalar_update_matches_normal_for_global_and_aliased_arrays() {
        let (optimized, reference) = compile_numeric_update_pair("S=S+P(0)");
        let run = |fast_update: bool, alias: bool| {
            let mut interp = Interpreter::new();
            let array_name = if alias { "Z" } else { "P" };
            let mut array = ArrayValue::new(array_name, vec![1]);
            array.set_number_direct_1d(0, 5.0).unwrap();
            interp.arrays.insert(array_name.to_string(), array);
            if alias {
                interp.set_array_alias_binding("P", "Z".to_string());
            }
            interp.numeric_variables.insert("S".to_string(), 2.0);

            if fast_update {
                let command = CachedCommand::NumericAssignment(Rc::new(optimized.clone()));
                interp
                    .execute_cached_command(
                        &command,
                        &mut Cursor {
                            line_idx: 0,
                            cmd_idx: 0,
                        },
                        &[],
                    )
                    .unwrap();
            } else {
                interp
                    .execute_compiled_assignment(reference.as_ref())
                    .unwrap();
            }
            interp.numeric_variables.get("S").copied()
        };

        assert_eq!(run(true, false), Some(7.0));
        assert_eq!(run(true, false), run(false, false));
        assert_eq!(run(true, true), Some(7.0));
        assert_eq!(run(true, true), run(false, true));
    }

    #[test]
    fn cached_fn_numeric_reads_preserve_types_and_rebound_scalar_slots() {
        let mut interp = Interpreter::new();
        let name = Rc::<str>::from("FNWORK");
        interp.function_call_stack.push(name.clone());
        interp.active_functions.push(ActiveFunctionFrame {
            name,
            return_value: None,
        });
        let slot = CachedNumericSlot::default();

        assert_eq!(
            interp.get_fast_number_variable("VALUE", &slot).unwrap(),
            0.0
        );
        assert_eq!(interp.numeric_variables.get("VALUE"), None);
        interp
            .arrays
            .insert("SOURCE".to_string(), ArrayValue::new("SOURCE", vec![0]));
        interp.set_array_alias_binding("VALUE", "SOURCE".to_string());
        let fast_error = interp.get_fast_number_variable("VALUE", &slot).unwrap_err();
        let normal_error = interp.get_number_variable("VALUE").unwrap_err();
        assert_eq!(fast_error.code, ErrorCode::TypeMismatch);
        assert_eq!(fast_error.code, normal_error.code);

        for value in [7.0, 0.0, 12.0] {
            interp.assign_numeric_scalar_target("VALUE", &slot, value);
            assert_eq!(
                interp.get_fast_number_variable("VALUE", &slot).unwrap(),
                value
            );
            assert_eq!(interp.get_number_variable("VALUE").unwrap(), value);
        }
        interp.numeric_variables.remove("VALUE");
        assert_eq!(
            interp
                .get_fast_number_variable("VALUE", &slot)
                .unwrap_err()
                .code,
            ErrorCode::TypeMismatch
        );

        let return_slot = CachedNumericSlot::default();
        interp.active_functions[0].return_value = Some(Value::number(23.0));
        assert_eq!(
            interp
                .get_fast_number_variable("FNWORK", &return_slot)
                .unwrap(),
            23.0
        );
        interp.active_functions[0].return_value = Some(Value::ArrayRef("SOURCE".to_string()));
        assert_eq!(
            interp
                .get_fast_number_variable("FNWORK", &return_slot)
                .unwrap_err()
                .code,
            ErrorCode::TypeMismatch
        );
    }

    #[test]
    fn cached_sub_scalar_updates_preserve_same_named_array_aliases() {
        let (optimized, reference) = compile_numeric_update_pair("ITEMS=ITEMS+3");
        let run = |fast_update: bool| {
            let mut interp = Interpreter::new();
            let mut source = ArrayValue::new("SOURCE", vec![0]);
            source.set_number_direct_1d(0, 5.0).unwrap();
            interp.arrays.insert("SOURCE".to_string(), source);
            interp.set_array_alias_binding("ITEMS", "SOURCE".to_string());
            if fast_update {
                execute_numeric_assignment_candidate(&mut interp, &optimized).unwrap();
            } else {
                interp
                    .execute_compiled_assignment(reference.as_ref())
                    .unwrap();
            }
            (
                interp.numeric_variables.get("ITEMS").copied(),
                interp.array_ref("ITEMS").unwrap().get_number(&[0]).unwrap(),
                interp.array_aliases.get("ITEMS").cloned(),
            )
        };
        let fast = run(true);
        assert_eq!(fast, (Some(3.0), 5.0, Some("SOURCE".to_string())));
        assert_eq!(fast, run(false));
    }

    #[test]
    fn fast_numeric_scalar_expr_matches_normal_for_active_function_return() {
        let (optimized, reference) = compile_numeric_assignment_pair("FNACC=V+3");
        assert!(matches!(
            &optimized,
            CompiledNumericAssignment::Scalar {
                rhs: FastNumericScalarRhs::Expr(_),
                ..
            }
        ));

        let run_active_function = |fast_assignment: bool| {
            let mut interp = Interpreter::new();
            let name = Rc::<str>::from("FNACC");
            interp.numeric_variables.insert("V".to_string(), 4.0);
            interp.function_call_stack.push(name.clone());
            interp.active_functions.push(ActiveFunctionFrame {
                name,
                return_value: Some(Value::number(0.0)),
            });

            if fast_assignment {
                execute_numeric_assignment_candidate(&mut interp, &optimized).unwrap();
            } else {
                interp
                    .execute_compiled_assignment(reference.as_ref())
                    .unwrap();
            }
            interp.active_functions[0]
                .return_value
                .as_ref()
                .unwrap()
                .as_number()
                .unwrap()
        };

        assert_eq!(run_active_function(true), 7.0);
        assert_eq!(run_active_function(true), run_active_function(false));
    }

    #[test]
    fn fast_numeric_scalar_update_falls_back_for_active_function_return() {
        let reference = Rc::new(compile_assignment_statement("FNACC=FNACC+3").unwrap());
        assert!(compile_cached_numeric_assignment(reference.clone()).is_none());
        let CompiledLValue::Scalar {
            name, numeric_slot, ..
        } = &reference.targets[0]
        else {
            panic!("function return should compile as a scalar");
        };
        let optimized = CompiledNumericAssignment::Scalar {
            target: name.clone(),
            target_slot: numeric_slot.clone(),
            rhs: FastNumericScalarRhs::SelfUpdate(FastNumericScalarUpdate::Constant {
                op: BinaryOp::Add,
                right: 3.0,
            }),
            fallback: reference.clone(),
        };

        let run_active_function = |fast_update: bool| {
            let mut interp = Interpreter::new();
            let name = Rc::<str>::from("FNACC");
            interp.functions.insert(
                "FNACC".to_string(),
                UserFunction::Single {
                    name: name.clone(),
                    params: Rc::from(Vec::<String>::new().into_boxed_slice()),
                    expr: "0".to_string(),
                },
            );
            interp.function_call_stack.push(name.clone());
            interp.active_functions.push(ActiveFunctionFrame {
                name,
                return_value: Some(Value::number(4.0)),
            });

            if fast_update {
                execute_numeric_assignment_candidate(&mut interp, &optimized).unwrap();
            } else {
                interp
                    .execute_compiled_assignment(reference.as_ref())
                    .unwrap();
            }
            interp.active_functions[0]
                .return_value
                .as_ref()
                .unwrap()
                .as_number()
                .unwrap()
        };

        assert_eq!(run_active_function(true), 7.0);
        assert_eq!(run_active_function(true), run_active_function(false));
    }

    #[test]
    fn fast_numeric_scalar_update_matches_normal_overflow_and_does_not_write() {
        let (optimized, reference) = compile_numeric_update_pair("A=A*1E308");
        let run = |fast_update: bool| {
            let mut interp = Interpreter::new();
            interp.current_line = Some(60);
            interp.numeric_variables.insert("A".to_string(), 1e308);
            let result = if fast_update {
                execute_numeric_assignment_candidate(&mut interp, &optimized)
            } else {
                interp.execute_compiled_assignment(reference.as_ref())
            };
            let error = result.expect_err("overflow should abort the update");
            (
                error.code,
                error.line,
                interp.numeric_variables.get("A").copied(),
            )
        };

        let fast = run(true);
        let normal = run(false);
        assert_eq!(fast, (ErrorCode::Overflow, Some(60), Some(1e308)));
        assert_eq!(fast, normal);
    }

    #[test]
    fn fast_numeric_scalar_update_preserves_on_error_resume_next_and_trace() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 A=11
20 ON ERROR GOTO 100
30 TRON
40 A=A+(RND+1/0)
50 TROFF
60 END
100 SEEN=A:SEENERR=ERR:SEENERL=ERL
110 TROFF
120 RESUME NEXT"#,
            )
            .unwrap();
        interp.run_loaded().unwrap();

        assert_eq!(interp.numeric_variables.get("A"), Some(&11.0));
        assert_eq!(interp.numeric_variables.get("SEEN"), Some(&11.0));
        assert_eq!(interp.numeric_variables.get("SEENERR"), Some(&6.0));
        assert_eq!(interp.numeric_variables.get("SEENERL"), Some(&40.0));
        assert_eq!(interp.take_output(), "[40][100][110]\n");
    }

    #[test]
    fn fast_numeric_array_assignment_matches_normal_for_1d_2d_and_autodim() {
        let (optimized_1d, reference_1d) = compile_numeric_array_assignment_pair("A(I)=B+3");
        let mut fast_1d = Interpreter::new();
        let mut normal_1d = Interpreter::new();
        for interp in [&mut fast_1d, &mut normal_1d] {
            interp
                .arrays
                .insert("A".to_string(), ArrayValue::new("A", vec![3]));
            interp.numeric_variables.insert("I".to_string(), 2.0);
            interp.numeric_variables.insert("B".to_string(), 4.0);
        }
        execute_numeric_assignment_candidate(&mut fast_1d, &optimized_1d).unwrap();
        normal_1d
            .execute_compiled_assignment(reference_1d.as_ref())
            .unwrap();
        assert_eq!(
            fast_1d.array_ref("A").unwrap().get_number(&[2]).unwrap(),
            7.0
        );
        assert_eq!(
            fast_1d.array_ref("A").unwrap().get_number(&[2]).unwrap(),
            normal_1d.array_ref("A").unwrap().get_number(&[2]).unwrap()
        );

        let (optimized_2d, reference_2d) = compile_numeric_array_assignment_pair("M(I,J)=B*2");
        let mut fast_2d = Interpreter::new();
        let mut normal_2d = Interpreter::new();
        for interp in [&mut fast_2d, &mut normal_2d] {
            interp
                .arrays
                .insert("M".to_string(), ArrayValue::new("M", vec![2, 2]));
            interp.numeric_variables.insert("I".to_string(), 1.0);
            interp.numeric_variables.insert("J".to_string(), 2.0);
            interp.numeric_variables.insert("B".to_string(), 6.0);
        }
        execute_numeric_assignment_candidate(&mut fast_2d, &optimized_2d).unwrap();
        normal_2d
            .execute_compiled_assignment(reference_2d.as_ref())
            .unwrap();
        assert_eq!(
            fast_2d.array_ref("M").unwrap().get_number(&[1, 2]).unwrap(),
            12.0
        );
        assert_eq!(
            fast_2d.array_ref("M").unwrap().get_number(&[1, 2]).unwrap(),
            normal_2d
                .array_ref("M")
                .unwrap()
                .get_number(&[1, 2])
                .unwrap()
        );

        let (optimized_auto, reference_auto) = compile_numeric_array_assignment_pair("AUTO(7)=B+1");
        let mut fast_auto = Interpreter::new();
        let mut normal_auto = Interpreter::new();
        fast_auto.numeric_variables.insert("B".to_string(), 8.0);
        normal_auto.numeric_variables.insert("B".to_string(), 8.0);
        execute_numeric_assignment_candidate(&mut fast_auto, &optimized_auto).unwrap();
        normal_auto
            .execute_compiled_assignment(reference_auto.as_ref())
            .unwrap();
        let fast_array = fast_auto.array_ref("AUTO").unwrap();
        let normal_array = normal_auto.array_ref("AUTO").unwrap();
        assert_eq!(fast_array.dims, normal_array.dims);
        assert_eq!(fast_array.get_number(&[7]).unwrap(), 9.0);
        assert_eq!(
            fast_array.get_number(&[7]).unwrap(),
            normal_array.get_number(&[7]).unwrap()
        );
    }

    #[test]
    fn fast_numeric_array_assignment_matches_fractional_and_range_behavior() {
        let (optimized_fractional, reference_fractional) =
            compile_numeric_array_assignment_pair("A(1.9)=4");
        let mut fast_fractional = Interpreter::new();
        let mut normal_fractional = Interpreter::new();
        for interp in [&mut fast_fractional, &mut normal_fractional] {
            interp
                .arrays
                .insert("A".to_string(), ArrayValue::new("A", vec![2]));
        }
        execute_numeric_assignment_candidate(&mut fast_fractional, &optimized_fractional).unwrap();
        normal_fractional
            .execute_compiled_assignment(reference_fractional.as_ref())
            .unwrap();
        assert_eq!(
            fast_fractional
                .array_ref("A")
                .unwrap()
                .get_number(&[1])
                .unwrap(),
            4.0
        );
        assert_eq!(
            fast_fractional
                .array_ref("A")
                .unwrap()
                .get_number(&[1])
                .unwrap(),
            normal_fractional
                .array_ref("A")
                .unwrap()
                .get_number(&[1])
                .unwrap()
        );

        let (optimized_range, reference_range) = compile_numeric_array_assignment_pair("A(3)=4");
        let run_range = |fast_assignment: bool| {
            let mut interp = Interpreter::new();
            interp.current_line = Some(65);
            let mut array = ArrayValue::new("A", vec![2]);
            array.set_number_direct_1d(1, 9.0).unwrap();
            interp.arrays.insert("A".to_string(), array);
            let result = if fast_assignment {
                execute_numeric_assignment_candidate(&mut interp, &optimized_range)
            } else {
                interp.execute_compiled_assignment(reference_range.as_ref())
            };
            let error = result.expect_err("the array range error should abort the write");
            (
                error.code,
                error.line,
                interp
                    .array_ref("A")
                    .unwrap()
                    .get_number_direct_1d(1)
                    .unwrap(),
            )
        };
        let fast_range = run_range(true);
        let normal_range = run_range(false);
        assert_eq!(fast_range, (ErrorCode::IndexOutOfRange, Some(65), 9.0));
        assert_eq!(fast_range, normal_range);
    }

    #[test]
    fn fast_numeric_array_assignment_matches_alias_and_local_bindings() {
        let (optimized_alias, reference_alias) = compile_numeric_array_assignment_pair("P(0)=V+1");
        let run_alias = |fast_assignment: bool| {
            let mut interp = Interpreter::new();
            interp
                .arrays
                .insert("Z".to_string(), ArrayValue::new("Z", vec![1]));
            interp.set_array_alias_binding("P", "Z".to_string());
            interp.numeric_variables.insert("V".to_string(), 6.0);
            if fast_assignment {
                execute_numeric_assignment_candidate(&mut interp, &optimized_alias).unwrap();
            } else {
                interp
                    .execute_compiled_assignment(reference_alias.as_ref())
                    .unwrap();
            }
            interp
                .array_ref("Z")
                .unwrap()
                .get_number_direct_1d(0)
                .unwrap()
        };
        assert_eq!(run_alias(true), 7.0);
        assert_eq!(run_alias(true), run_alias(false));

        let (optimized_local, reference_local) = compile_numeric_array_assignment_pair("A(0)=V+1");
        let run_local = |fast_assignment: bool| {
            let mut interp = Interpreter::new();
            let mut global = ArrayValue::new("A", vec![1]);
            global.set_number_direct_1d(0, 100.0).unwrap();
            interp.arrays.insert("A".to_string(), global);
            interp.numeric_variables.insert("V".to_string(), 8.0);
            let specs = [LocalSpec::Array {
                name: "A".to_string(),
                dims: vec!["1".to_string()],
            }];
            let mut saved_numeric = Vec::new();
            let mut saved_string = Vec::new();
            let mut saved_arrays = Vec::new();
            let mut saved_aliases = Vec::new();
            interp
                .bind_local_specs_vec(
                    &specs,
                    &mut saved_numeric,
                    &mut saved_string,
                    &mut saved_arrays,
                    &mut saved_aliases,
                )
                .unwrap();
            interp.active_subs.push(ActiveSubFrame {
                name: Rc::from("WORK"),
            });

            if fast_assignment {
                execute_numeric_assignment_candidate(&mut interp, &optimized_local).unwrap();
            } else {
                interp
                    .execute_compiled_assignment(reference_local.as_ref())
                    .unwrap();
            }
            let local = interp
                .array_ref("A")
                .unwrap()
                .get_number_direct_1d(0)
                .unwrap();

            interp.active_subs.pop();
            interp.restore_array_alias_bindings(saved_aliases);
            interp.restore_array_bindings(saved_arrays);
            let restored = interp
                .array_ref("A")
                .unwrap()
                .get_number_direct_1d(0)
                .unwrap();
            (local, restored)
        };
        assert_eq!(run_local(true), (9.0, 100.0));
        assert_eq!(run_local(true), run_local(false));
    }

    #[test]
    fn fast_numeric_array_assignment_preserves_rng_error_order_and_no_write() {
        let (optimized, reference) = compile_numeric_array_assignment_pair("A(RND)=RND+1/0");
        let run = |fast_assignment: bool| {
            let mut interp = Interpreter::new();
            interp.current_line = Some(70);
            let mut array = ArrayValue::new("A", vec![1]);
            array.set_number_direct_1d(0, 11.0).unwrap();
            array.set_number_direct_1d(1, 12.0).unwrap();
            interp.arrays.insert("A".to_string(), array);
            let result = if fast_assignment {
                execute_numeric_assignment_candidate(&mut interp, &optimized)
            } else {
                interp.execute_compiled_assignment(reference.as_ref())
            };
            let error = result.expect_err("the RHS error should abort before the target index");
            (
                error.code,
                error.line,
                interp
                    .array_ref("A")
                    .unwrap()
                    .get_number_direct_1d(0)
                    .unwrap(),
                interp
                    .array_ref("A")
                    .unwrap()
                    .get_number_direct_1d(1)
                    .unwrap(),
                interp.rng.next_f64(),
            )
        };
        let fast = run(true);
        let normal = run(false);
        assert_eq!(fast.0, ErrorCode::DivisionByZero);
        assert_eq!(fast.1, Some(70));
        assert_eq!((fast.2, fast.3), (11.0, 12.0));
        assert_eq!(fast, normal);
    }

    #[test]
    fn fast_numeric_array_assignment_matches_active_function_return() {
        let (optimized, reference) = compile_numeric_array_assignment_pair("FNACC(0)=V+3");
        let run = |fast_assignment: bool| {
            let mut interp = Interpreter::new();
            let name = Rc::<str>::from("FNACC");
            interp
                .arrays
                .insert("FNACC".to_string(), ArrayValue::new("FNACC", vec![1]));
            interp.numeric_variables.insert("V".to_string(), 4.0);
            interp.function_call_stack.push(name.clone());
            interp.active_functions.push(ActiveFunctionFrame {
                name,
                return_value: Some(Value::number(0.0)),
            });
            if fast_assignment {
                execute_numeric_assignment_candidate(&mut interp, &optimized).unwrap();
            } else {
                interp
                    .execute_compiled_assignment(reference.as_ref())
                    .unwrap();
            }
            (
                interp
                    .array_ref("FNACC")
                    .unwrap()
                    .get_number_direct_1d(0)
                    .unwrap(),
                interp.active_functions[0]
                    .return_value
                    .as_ref()
                    .unwrap()
                    .as_number()
                    .unwrap(),
            )
        };
        assert_eq!(run(true), (7.0, 7.0));
        assert_eq!(run(true), run(false));
    }

    #[test]
    fn array_slots_preserve_presence_clear_remove_and_table_identity() {
        let cache = CachedArraySlot::default();
        let mut first = ArrayVariables::default();
        let make_array = |name: &str, value: f64| {
            let mut array = ArrayValue::new(name, vec![2]);
            array.set_number_direct_1d(1, value).unwrap();
            array
        };

        assert!(first.get_cached("A", &cache).is_none());
        assert!(!first.contains_key("A"));
        first.insert_cached("A", &cache, make_array("A", 7.0));
        assert_eq!(
            first
                .get_cached("A", &cache)
                .unwrap()
                .get_number_direct_1d(1)
                .unwrap(),
            7.0
        );
        assert!(first.remove("A").is_some());
        assert!(first.remove("A").is_none());
        first.insert_cached("A", &cache, make_array("A", 8.0));
        let first_table_id = first.table_id;
        first.clear();
        assert_ne!(first.table_id, first_table_id);
        assert!(first.names.is_empty());
        assert!(first.slots.is_empty());
        assert!(first.get_cached("A", &cache).is_none());

        let shared_cache = cache.clone();
        let mut second = ArrayVariables::default();
        second.insert("B".to_string(), make_array("B", 1.0));
        second.insert("A".to_string(), make_array("A", 9.0));
        assert_eq!(
            second
                .get_cached("A", &shared_cache)
                .unwrap()
                .get_number_direct_1d(1)
                .unwrap(),
            9.0
        );
        assert!(first.get_cached("A", &cache).is_none());
    }

    #[test]
    fn cached_array_slots_rebind_for_alias_changes_and_ignore_unrelated_aliases() {
        let mut interp = Interpreter::new();
        interp
            .arrays
            .insert("A".to_string(), ArrayValue::new("A", vec![1]));
        interp
            .arrays
            .insert("B".to_string(), ArrayValue::new("B", vec![1]));

        let direct = CachedArraySlot::default();
        let a_index = interp.resolve_cached_array_slot("A", &direct);
        let direct_table_id = direct.table_id.get();
        assert_eq!(interp.resolve_cached_array_slot("A", &direct), a_index);
        assert_eq!(direct.table_id.get(), direct_table_id);

        interp.set_array_alias_binding("UNRELATED", "B".to_string());
        assert_ne!(interp.arrays.table_id, direct_table_id);
        assert_eq!(interp.resolve_cached_array_slot("A", &direct), a_index);
        let rebound_table_id = direct.table_id.get();
        assert_eq!(interp.resolve_cached_array_slot("A", &direct), a_index);
        assert_eq!(direct.table_id.get(), rebound_table_id);

        let alias = CachedArraySlot::default();
        interp.set_array_alias_binding("P", "A".to_string());
        assert_eq!(interp.resolve_cached_array_slot("P", &alias), a_index);
        let same_binding_table_id = interp.arrays.table_id;
        interp.set_array_alias_binding("P", "A".to_string());
        assert_eq!(interp.arrays.table_id, same_binding_table_id);
        let b_index = interp.arrays.names["B"];
        interp.restore_array_alias_bindings(vec![("P", Some("B".to_string()))]);
        assert_eq!(interp.resolve_cached_array_slot("P", &alias), b_index);

        interp.restore_array_alias_bindings(vec![("P", None)]);
        let p_index = interp.resolve_cached_array_slot("P", &alias);
        assert_ne!(p_index, a_index);
        assert_ne!(p_index, b_index);
        assert_eq!(interp.resolve_cached_array_slot("P", &alias), p_index);

        interp.set_array_alias_binding("LOCAL", "A".to_string());
        let before_remove = interp.arrays.table_id;
        interp.remove_array_alias_binding("LOCAL");
        assert_ne!(interp.arrays.table_id, before_remove);
    }

    #[test]
    fn cached_numeric_slots_survive_run_reset_locals_and_scalar_array_names() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 DIM A(2)
20 A=3:A(1.9)=4
30 X=UNDEF+A+A(1)
35 DEF FNINC(V)=V+1
40 DEF SUB WORK(P)
50 LOCAL L
60 L=P+1
70 P=L+1
80 SEEN=P
90 SUBEND
100 CALL WORK(5)
105 F=FNINC(X)
110 Z=P+1"#,
            )
            .unwrap();

        for _ in 0..2 {
            interp.run_loaded().unwrap();
            assert_eq!(interp.numeric_variables.get("UNDEF"), None);
            assert_eq!(interp.numeric_variables.get("A"), Some(&3.0));
            assert_eq!(interp.numeric_variables.get("X"), Some(&7.0));
            assert_eq!(interp.numeric_variables.get("SEEN"), Some(&7.0));
            assert_eq!(interp.numeric_variables.get("P"), None);
            assert_eq!(interp.numeric_variables.get("L"), None);
            assert_eq!(interp.numeric_variables.get("V"), None);
            assert_eq!(interp.numeric_variables.get("F"), Some(&8.0));
            assert_eq!(interp.numeric_variables.get("Z"), Some(&1.0));
            assert_eq!(
                interp.array_ref("A").unwrap().get_number(&[1]).unwrap(),
                4.0
            );
        }
    }

    #[test]
    fn cached_array_slots_survive_redim_clear_locals_aliases_and_run_reset() {
        let mut interp = Interpreter::new();
        assert_fast_numeric_array_write_is_compiled(&mut interp, "P(1)=P(1)+10");
        interp
            .program
            .load_text(
                r#"10 DIM A(1),Z(1),W(1),D(1)
20 A=3:A(1)=2:Z(1)=1:W(1)=2:D(1)=4
30 GOSUB 300
35 PRINT A
40 REDIM A(2):A(1.9)=7:GOSUB 300
50 DEF SUB BUMP(P)
60 P(1)=P(1)+10
70 PRINT P(1)
80 SUBEND
90 CALL BUMP(Z):CALL BUMP(W)
100 DEF SUB HIDE()
110 LOCAL D(1)
120 D(1)=9:PRINT D(1)
130 SUBEND
140 CALL HIDE
150 PRINT D(1)
160 CLEAR
170 A(1)=5
180 GOSUB 300
190 END
300 PRINT A(1)
310 RETURN"#,
            )
            .unwrap();

        let expected = " 2\n 3\n 7\n 11\n 12\n 9\n 4\n 5\n";
        for _ in 0..2 {
            interp.run_loaded().unwrap();
            assert_eq!(interp.take_output(), expected);
        }
    }

    #[test]
    fn cached_array_aliases_rebind_nested_local_string_and_unrelated_arrays() {
        let mut interp = Interpreter::new();
        assert_fast_array_read_is_compiled(&mut interp, "X=P(0)");
        assert_fast_numeric_array_write_is_compiled(&mut interp, "P(0)=P(0)+1");
        assert_fast_numeric_array_write_is_compiled(&mut interp, "P(1,1)=P(1,1)+7");
        interp
            .program
            .load_text(
                r#"10 DIM A(1),B(1),U(1),G(1),C(1,1),D(1,1),A$(1),B$(1)
20 A(0)=1:A(1)=2:B(0)=3:B(1)=4:U(0)=5
30 A$(0)="A":B$(0)="B"
40 DEF SUB INNER(Q)
50 Q(0)=Q(0)*10+Q(1)
60 SUBEND
70 DEF SUB LOCALHIDE()
80 LOCAL P(1)
90 P(0)=99
100 SUBEND
110 DEF SUB WORK(P,U)
120 P(0)=P(0)+1
130 CALL INNER(P)
140 CALL LOCALHIDE
150 P(1)=P(1)+1
160 U(0)=U(0)+100
170 G(0)=G(0)+1
180 SUBEND
190 DEF SUB TOUCHSTR(P$)
200 P$(0)=P$(0)+"!"
210 SUBEND
220 DEF SUB GRID(P)
230 P(1,1)=P(1,1)+7
240 SUBEND
250 CALL WORK(A,U)
260 CALL WORK(B,U)
270 CALL TOUCHSTR(A$)
280 CALL TOUCHSTR(B$)
290 CALL GRID(C):CALL GRID(D)"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        let a = interp.array_ref("A").unwrap();
        assert_eq!(a.get_number_direct_1d(0).unwrap(), 22.0);
        assert_eq!(a.get_number_direct_1d(1).unwrap(), 3.0);
        let b = interp.array_ref("B").unwrap();
        assert_eq!(b.get_number_direct_1d(0).unwrap(), 44.0);
        assert_eq!(b.get_number_direct_1d(1).unwrap(), 5.0);
        assert_eq!(
            interp
                .array_ref("U")
                .unwrap()
                .get_number_direct_1d(0)
                .unwrap(),
            205.0
        );
        assert_eq!(
            interp
                .array_ref("G")
                .unwrap()
                .get_number_direct_1d(0)
                .unwrap(),
            2.0
        );
        assert_eq!(
            interp
                .array_ref("C")
                .unwrap()
                .get_number_direct_2d(1, 1)
                .unwrap(),
            7.0
        );
        assert_eq!(
            interp
                .array_ref("D")
                .unwrap()
                .get_number_direct_2d(1, 1)
                .unwrap(),
            7.0
        );
        assert_eq!(
            interp.array_ref("A$").unwrap().get(&[0]).unwrap(),
            Value::string("A!")
        );
        assert_eq!(
            interp.array_ref("B$").unwrap().get(&[0]).unwrap(),
            Value::string("B!")
        );
        assert!(interp.arrays.get("P").is_none());
        assert!(interp.array_aliases.is_empty());
    }

    #[test]
    fn cached_array_slots_follow_mat_replacement_and_clear_inside_alias() {
        let mut interp = Interpreter::new();
        assert_fast_numeric_array_write_is_compiled(&mut interp, "P(1)=9");
        interp
            .program
            .load_text(
                r#"10 MAT BASE 1
20 DIM A(2,2),Z(1)
30 A(1,1)=2:Z(1)=4
40 GOSUB 300
50 MAT A=CON:GOSUB 300
60 MAT A=ZER:GOSUB 300
70 DEF SUB RESET(P)
80 PRINT P(1)
90 CLEAR
100 P(1)=9
110 PRINT P(1)
120 SUBEND
130 CALL RESET(Z)
140 PRINT Z(1)
150 END
300 PRINT A(1,1)
310 RETURN"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();
        assert_eq!(interp.take_output(), " 2\n 1\n 0\n 4\n 9\n 9\n");
    }

    #[test]
    fn root_error_handler_sees_restored_array_bindings_after_subroutine_unwind() {
        let mut interp = Interpreter::new();
        assert_fast_numeric_array_write_is_compiled(&mut interp, "P(0)=7");
        interp
            .program
            .load_text(
                r#"10 DIM Z(1),Q(1),P(1)
20 Z(0)=5:Q(0)=8:P(0)=3
30 DEF SUB FAIL(P)
40 LOCAL Q(1)
50 Q(0)=99:P(0)=7
60 ERROR 5
70 SUBEND
80 ON ERROR GOTO 120
90 CALL FAIL(Z)
100 END
120 P(0)=1:Caught=ERR:FaultLine=ERL
130 PRINT Z(0);Q(0);P(0);Caught;FaultLine"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();
        assert_eq!(interp.take_output(), " 7  8  1  5  60\n");
        assert!(interp.array_aliases.is_empty());
        assert!(interp.active_subs.is_empty());
        assert!(interp.sub_call_stack.is_empty());
    }

    #[test]
    fn cached_array_slots_preserve_numeric_arrays_across_chain() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.bas");
        let second = dir.path().join("second.bas");
        fs::write(
            &first,
            "10 DIM A(2)\n20 A(1)=7\n30 GOSUB 100\n40 CHAIN \"second.bas\"\n100 PRINT A(1)\n110 RETURN\n",
        )
        .unwrap();
        fs::write(
            &second,
            "10 A(1)=A(1)+1\n20 GOSUB 100\n30 END\n100 PRINT A(1)\n110 RETURN\n",
        )
        .unwrap();

        let mut interp = Interpreter::new();
        interp.root_dir = dir.path().to_path_buf();
        interp.current_dir = dir.path().to_path_buf();
        interp.load_file(&first).unwrap();
        interp.run_loaded().unwrap();
        assert_eq!(interp.take_output(), " 7\n 8\n");
    }

    #[test]
    fn chain_matches_existing_bas_filename_case() {
        let dir = tempfile::tempdir().unwrap();
        let second = dir.path().join("second.bas");
        fs::write(&second, "10 PRINT \"CASE OK\"\n20 END\n").unwrap();

        let mut interp = Interpreter::new();
        interp.root_dir = dir.path().to_path_buf();
        interp.current_dir = dir.path().to_path_buf();
        interp.program.load_text("10 CHAIN \"SECOND.BAS\"").unwrap();

        interp.run_loaded().unwrap();
        assert_eq!(interp.take_output(), "CASE OK\n");
    }

    #[test]
    fn fast_numeric_array_assignment_preserves_index_and_type_errors() {
        let mut fractional_lhs = Interpreter::new();
        fractional_lhs
            .program
            .load_text("10 DIM A(2)\n20 A(1.9)=4\n30 PRINT A(1)")
            .unwrap();
        fractional_lhs.run_loaded().unwrap();
        assert_eq!(fractional_lhs.take_output(), " 4\n");

        for (source, code, line) in [
            ("10 DIM A(2)\n20 X=A(1.9)", ErrorCode::InvalidIndex, 20),
            ("10 DIM A(2)\n20 A(1,1)=1", ErrorCode::InvalidIndex, 20),
            ("10 DIM A(2)\n20 A(3)=1", ErrorCode::IndexOutOfRange, 20),
            (
                "10 DIM S$(1)\n20 DEF SUB WORK(A)\n30 A(9)=1\n40 SUBEND\n50 CALL WORK(S$)",
                ErrorCode::TypeMismatch,
                50,
            ),
        ] {
            let mut interp = Interpreter::new();
            interp.program.load_text(source).unwrap();
            let error = interp.run_loaded().expect_err(source);
            assert_eq!(error.code, code, "{source}");
            assert_eq!(error.line, Some(line), "{source}");
        }
    }

    #[test]
    fn fast_array_errors_preserve_on_error_resume_and_resume_next() {
        let mut retry = Interpreter::new();
        assert_fast_array_read_is_compiled(&mut retry, "X=A(I)");
        let CachedCommand::NumericAssignment(err_assignment) =
            retry.compile_cached_command("SEENERR=ERR")
        else {
            panic!("ERR assignment should compile");
        };
        assert!(matches!(
            err_assignment.as_ref(),
            CompiledNumericAssignment::Scalar {
                rhs: FastNumericScalarRhs::Expr(FastNumberExpr::Function0(
                    FastZeroArgFunction::Err
                )),
                ..
            }
        ));
        let CachedCommand::NumericAssignment(erl_assignment) =
            retry.compile_cached_command("SEENERL=ERL")
        else {
            panic!("ERL assignment should compile");
        };
        assert!(matches!(
            erl_assignment.as_ref(),
            CompiledNumericAssignment::Scalar {
                rhs: FastNumericScalarRhs::Expr(FastNumberExpr::Function0(
                    FastZeroArgFunction::Erl
                )),
                ..
            }
        ));
        retry
            .program
            .load_text(
                r#"10 DIM A(1)
20 A(0)=7:I=2
30 ON ERROR GOTO 100
40 X=A(I)
50 RESULT=X:AFTERERR=ERR:AFTERERL=ERL
60 END
100 SEENERR=ERR:SEENERL=ERL:I=0
110 RESUME"#,
            )
            .unwrap();
        retry.run_loaded().unwrap();

        assert_eq!(retry.numeric_variables.get("SEENERR"), Some(&34.0));
        assert_eq!(retry.numeric_variables.get("SEENERL"), Some(&40.0));
        assert_eq!(retry.numeric_variables.get("RESULT"), Some(&7.0));
        assert_eq!(retry.numeric_variables.get("AFTERERR"), Some(&0.0));
        assert_eq!(retry.numeric_variables.get("AFTERERL"), Some(&0.0));

        let mut skip = Interpreter::new();
        assert_fast_numeric_array_write_is_compiled(&mut skip, "A(2)=9");
        assert_fast_numeric_array_write_is_compiled(&mut skip, "A(0)=A(0)+1");
        skip.program
            .load_text(
                r#"10 DIM A(1)
20 A(0)=4
30 ON ERROR GOTO 100
40 A(2)=9
50 A(0)=A(0)+1
60 RESULT=A(0):AFTERERR=ERR:AFTERERL=ERL
70 END
100 SEENERR=ERR:SEENERL=ERL
110 RESUME NEXT"#,
            )
            .unwrap();
        skip.run_loaded().unwrap();

        assert_eq!(skip.numeric_variables.get("SEENERR"), Some(&34.0));
        assert_eq!(skip.numeric_variables.get("SEENERL"), Some(&40.0));
        assert_eq!(skip.numeric_variables.get("RESULT"), Some(&5.0));
        assert_eq!(skip.numeric_variables.get("AFTERERR"), Some(&0.0));
        assert_eq!(skip.numeric_variables.get("AFTERERL"), Some(&0.0));
    }

    #[test]
    fn cached_array_slots_follow_deferred_timer_redim_and_mat() {
        let mut interp = Interpreter::new();
        assert_fast_array_read_is_compiled(&mut interp, "VALUE=A(0)");
        interp
            .program
            .load_text(
                r#"10 DIM A(1):A(0)=3
20 GOSUB 100
30 DI
40 AFTER 0,1 GOSUB 200
45 BEFOREEI=A(0)
50 EI
60 GOSUB 100
70 END
100 VALUE=A(0)
110 READBACK=READBACK*10+VALUE
120 RETURN
200 REDIM A(2)
210 MAT A=CON
220 RETURN"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        assert_eq!(interp.numeric_variables.get("BEFOREEI"), Some(&3.0));
        assert_eq!(interp.numeric_variables.get("READBACK"), Some(&31.0));
        let array = interp.array_ref("A").unwrap();
        assert_eq!(array.dims, vec![2]);
        assert_eq!(array.get_number(&[0]).unwrap(), 1.0);
    }

    #[test]
    fn cached_array_aliases_follow_timer_interrupt_during_compiled_call() {
        let mut interp = Interpreter::new();
        assert_fast_array_read_is_compiled(&mut interp, "VALUE=P(0)");
        assert_fast_numeric_array_write_is_compiled(&mut interp, "P(0)=P(0)+1");
        assert!(matches!(
            interp.compile_cached_command("CALL WAIT(Z)"),
            CachedCommand::Call(_)
        ));
        interp
            .program
            .load_text(
                r#"10 DIM Z(1):Z(0)=1
20 DEF SUB WAIT(P)
30 FOR J=1 TO 2
40 VALUE=P(0)
50 IF J=1 THEN BEFORE=VALUE:PAUSE 250 ELSE AFTERVALUE=VALUE
60 NEXT J
70 P(0)=P(0)+1
80 SUBEND
90 AFTER 5,1 GOSUB 200
100 CALL WAIT(Z)
110 RESULT=Z(0)
120 END
200 Z(0)=9
210 RETURN"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        assert_eq!(interp.numeric_variables.get("BEFORE"), Some(&1.0));
        assert_eq!(interp.numeric_variables.get("AFTERVALUE"), Some(&9.0));
        assert_eq!(interp.numeric_variables.get("RESULT"), Some(&10.0));
    }

    #[test]
    fn cached_array_slots_survive_nested_timer_priorities() {
        let mut interp = Interpreter::new();
        assert_fast_array_read_is_compiled(&mut interp, "VALUE=A(0)");
        interp
            .program
            .load_text(
                r#"10 DIM A(1):A(0)=2
20 AFTER 0,1 GOSUB 100
30 END
100 STAGE=1:GOSUB 300
110 AFTER 0,0 GOSUB 400
120 AFTER 0,3 GOSUB 200
130 PAUSE 1
140 STAGE=2:GOSUB 300
150 RETURN
200 REDIM A(2)
210 MAT A=CON
220 A(0)=7
230 RETURN
300 VALUE=A(0)
310 READBACK=READBACK*10+VALUE
320 RETURN
400 LOWSEEN=STAGE
410 RETURN"#,
            )
            .unwrap();

        interp.run_loaded().unwrap();

        assert_eq!(interp.numeric_variables.get("READBACK"), Some(&27.0));
        assert_eq!(interp.numeric_variables.get("LOWSEEN"), Some(&2.0));
        let array = interp.array_ref("A").unwrap();
        assert_eq!(array.dims, vec![2]);
        assert_eq!(array.get_number(&[0]).unwrap(), 7.0);
    }

    #[test]
    fn compiled_numeric_slots_rebind_when_an_expression_changes_interpreter() {
        let expr = compile_number_expression("A+B*2").unwrap();
        let mut first = Interpreter::new();
        first.numeric_variables.insert("A".to_string(), 1.0);
        first.numeric_variables.insert("B".to_string(), 2.0);
        assert_eq!(expr.eval(&mut first).unwrap(), 5.0);

        let mut second = Interpreter::new();
        second.numeric_variables.insert("B".to_string(), 20.0);
        second.numeric_variables.insert("X".to_string(), 99.0);
        second.numeric_variables.insert("A".to_string(), 10.0);
        assert_eq!(expr.eval(&mut second).unwrap(), 50.0);
        assert_eq!(expr.eval(&mut first).unwrap(), 5.0);
    }

    #[test]
    fn compiled_array_slots_rebind_between_interpreters_and_after_clear() {
        let expr = compile_number_expression("A(1)+B(1)*2").unwrap();
        let make_array = |name: &str, value: f64| {
            let mut array = ArrayValue::new(name, vec![2]);
            array.set_number_direct_1d(1, value).unwrap();
            array
        };

        let mut first = Interpreter::new();
        first.arrays.insert("A".to_string(), make_array("A", 1.0));
        first.arrays.insert("B".to_string(), make_array("B", 2.0));
        assert_eq!(expr.eval(&mut first).unwrap(), 5.0);

        let mut second = Interpreter::new();
        second.arrays.insert("B".to_string(), make_array("B", 20.0));
        second.arrays.insert("X".to_string(), make_array("X", 99.0));
        second.arrays.insert("A".to_string(), make_array("A", 10.0));
        assert_eq!(expr.eval(&mut second).unwrap(), 50.0);

        first.arrays.clear();
        first.arrays.insert("B".to_string(), make_array("B", 3.0));
        first.arrays.insert("A".to_string(), make_array("A", 4.0));
        assert_eq!(expr.eval(&mut first).unwrap(), 10.0);
        assert_eq!(expr.eval(&mut second).unwrap(), 50.0);
    }

    #[test]
    fn compiled_numeric_slots_rebind_after_clear_and_drive_for_next() {
        let mut interp = Interpreter::new();
        interp
            .program
            .load_text(
                r#"10 A=99
20 CLEAR
30 A=A+2
40 FOR I=1 TO 3
50 A=A+I
60 NEXT I"#,
            )
            .unwrap();

        for _ in 0..2 {
            interp.run_loaded().unwrap();
            assert_eq!(interp.numeric_variables.get("A"), Some(&8.0));
            assert_eq!(interp.numeric_variables.get("I"), Some(&4.0));
        }
    }

    #[test]
    fn compiled_for_shares_its_name_and_named_next_still_truncates_inner_frames() {
        let compiled = compile_for_statement("I=1 TO 2").unwrap();
        let compiled_name = compiled.var.clone();
        let mut direct = Interpreter::new();
        let mut cursor = Cursor {
            line_idx: 0,
            cmd_idx: 0,
        };
        direct.execute_compiled_for(&compiled, &mut cursor).unwrap();
        assert!(Rc::ptr_eq(
            &compiled_name,
            &direct.for_stack.last().unwrap().var
        ));

        let mut nested = Interpreter::new();
        nested
            .program
            .load_text(
                r#"10 S=0
20 FOR I=1 TO 2
30 FOR J=1 TO 2
40 S=S+I*10+J
50 NEXT I
60 END"#,
            )
            .unwrap();
        nested.run_loaded().unwrap();
        assert_eq!(nested.numeric_variables.get("S"), Some(&32.0));
        assert_eq!(nested.numeric_variables.get("I"), Some(&3.0));
        assert_eq!(nested.numeric_variables.get("J"), Some(&1.0));
        assert!(nested.for_stack.is_empty());
    }

    #[test]
    fn bsave_accepts_gscr_captures_independent_of_active_mode() {
        let dir = tempfile::tempdir().unwrap();
        let mut interp = Interpreter::new();
        interp.root_dir = dir.path().to_path_buf();
        interp.current_dir = dir.path().to_path_buf();
        interp.graphics_window_enabled = false;

        for (width, height) in [(3, 2), (800, 600), (1024, 768)] {
            let file_name = format!("capture-{width}.png");
            let screen = format!("{width}x{height}:{}", "123456".repeat(width * height));
            interp.assign("GSCR$", Value::string(screen)).unwrap();

            interp
                .execute_bsave(&format!("\"{file_name}\", GSCR$"))
                .unwrap();

            let file = fs::File::open(dir.path().join(file_name)).unwrap();
            let decoder = png::Decoder::new(std::io::BufReader::new(file));
            let mut reader = decoder.read_info().unwrap();
            let mut pixels = vec![0; reader.output_buffer_size()];
            let info = reader.next_frame(&mut pixels).unwrap();
            assert_eq!((info.width, info.height), (width as u32, height as u32));
            assert!(pixels[..info.buffer_size()]
                .chunks_exact(3)
                .all(|pixel| pixel == [0x12, 0x34, 0x56]));
        }
    }

    #[test]
    fn bload_to_variable_accepts_dimensions_independent_of_active_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.png");
        let screen = "3x2:010203112233abcdef000000ffffff445566";
        Graphics::save_gscr_png(screen, &path).unwrap();

        let mut interp = Interpreter::new();
        interp.root_dir = dir.path().to_path_buf();
        interp.current_dir = dir.path().to_path_buf();
        interp.execute_bload("\"capture.png\", GSCR$").unwrap();

        assert_eq!(interp.string_variables.get("GSCR$").unwrap(), screen);
        assert_eq!((interp.graphics.width, interp.graphics.height), (640, 480));
    }

    #[test]
    fn bload_to_screen_requires_dimensions_matching_the_active_mode() {
        let dir = tempfile::tempdir().unwrap();
        let matching_path = dir.path().join("matching.png");
        let mismatch_path = dir.path().join("mismatch.png");
        let matching = format!("800x600:{}", "654321".repeat(800 * 600));
        Graphics::save_gscr_png(&matching, &matching_path).unwrap();
        Graphics::save_gscr_png("3x2:010203112233abcdef000000ffffff445566", &mismatch_path)
            .unwrap();

        let mut interp = Interpreter::new();
        interp.root_dir = dir.path().to_path_buf();
        interp.current_dir = dir.path().to_path_buf();
        interp.graphics = Graphics::new(800);
        interp.graphics_window_enabled = false;

        interp.execute_bload("\"matching.png\"").unwrap();
        assert_eq!((interp.graphics.width, interp.graphics.height), (800, 600));
        assert_eq!(interp.graphics.test(0.0, 0.0), 0x654321);

        let error = interp.execute_bload("\"mismatch.png\"").unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidValue);
        assert_eq!((interp.graphics.width, interp.graphics.height), (800, 600));
        assert_eq!(interp.graphics.test(0.0, 0.0), 0x654321);
    }

    #[test]
    fn png_files_use_virtual_paths_case_matching_and_program_context() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("images")).unwrap();
        fs::create_dir(dir.path().join("programs")).unwrap();
        let mut interp = Interpreter::new();
        interp.root_dir = dir.path().to_path_buf();
        interp.current_dir = dir.path().to_path_buf();
        interp.graphics_window_enabled = false;
        let screen = "3x2:010203112233abcdef000000ffffff445566";
        interp.assign("GSCR$", Value::string(screen)).unwrap();
        interp.execute_cd("\"images\"").unwrap();
        interp
            .assign("NAME$", Value::string("  \"Mixed.PNG\"  "))
            .unwrap();
        interp.execute_bsave("NAME$, GSCR$").unwrap();
        interp
            .execute_bload("\"/images/mixed.png\", LOADED$")
            .unwrap();
        assert_eq!(interp.string_variables.get("LOADED$").unwrap(), screen);

        interp
            .execute_bsave("\"../../root\"+\".png\", GSCR$")
            .unwrap();
        assert_eq!(
            fs::read(dir.path().join("root.png")).unwrap(),
            fs::read(dir.path().join("images/Mixed.PNG")).unwrap()
        );
        let program = dir.path().join("programs/demo.bas");
        fs::write(
            &program,
            format!(
                "10 GSCR$=\"{screen}\"\n20 BSAVE \"capture.png\",GSCR$\n30 BLOAD \"capture.png\",LOADED$\n40 END\n"
            ),
        )
        .unwrap();
        interp.load_file(&program).unwrap();
        interp.run_loaded().unwrap();
        assert_eq!(interp.string_variables.get("LOADED$").unwrap(), screen);
        assert_eq!(
            fs::read(dir.path().join("programs/capture.png")).unwrap(),
            fs::read(dir.path().join("images/Mixed.PNG")).unwrap()
        );
        assert!(!dir.path().join("images/capture.png").exists());
        interp
            .process_immediate("BLOAD \"mixed.png\", LOADED$")
            .unwrap();
        assert_eq!(interp.string_variables.get("LOADED$").unwrap(), screen);
        assert!(interp.graphics_window.is_none());
    }

    #[test]
    fn png_file_errors_preserve_expression_failures_and_require_png_extension() {
        let dir = tempfile::tempdir().unwrap();
        let mut interp = Interpreter::new();
        interp.root_dir = dir.path().to_path_buf();
        interp.current_dir = dir.path().to_path_buf();
        interp.graphics_window_enabled = false;
        interp.assign("GSCR$", Value::string("1x1:123456")).unwrap();
        for (expression, code) in [
            ("1/0", ErrorCode::DivisionByZero),
            ("1+\"x\"", ErrorCode::TypeMismatch),
            ("123", ErrorCode::InvalidArgument),
            ("\"   \"", ErrorCode::InvalidArgument),
            ("CHR$(34)+CHR$(34)", ErrorCode::InvalidArgument),
            ("\"nul\"+CHR$(0)+\".png\"", ErrorCode::InvalidArgument),
            ("\"C:\\outside.png\"", ErrorCode::InvalidArgument),
            ("\"//host/share/outside.png\"", ErrorCode::InvalidArgument),
            (
                "\"\\\\host\\share\\outside.png\"",
                ErrorCode::InvalidArgument,
            ),
            ("\"capture\"", ErrorCode::OnlyPngFiles),
            ("\"capture.jpg\"", ErrorCode::OnlyPngFiles),
        ] {
            assert_eq!(
                interp
                    .execute_bload(&format!("{expression}, LOADED$"))
                    .unwrap_err()
                    .code,
                code,
                "BLOAD {expression}"
            );
            assert_eq!(
                interp
                    .execute_bsave(&format!("{expression}, GSCR$"))
                    .unwrap_err()
                    .code,
                code,
                "BSAVE {expression}"
            );
        }
        assert_eq!(
            interp
                .execute_bload("\"missing.png\", LOADED$")
                .unwrap_err()
                .code,
            ErrorCode::FileNotFound
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(!interp.string_variables.contains_key("LOADED$"));
    }

    #[test]
    fn png_files_follow_directory_mounts_and_normalize_parent_paths_logically() {
        let dir = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        let mounted = dir.path().join("images");
        #[cfg(unix)]
        std::os::unix::fs::symlink(external.path(), &mounted).unwrap();
        #[cfg(windows)]
        {
            let output = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&mounted)
                .arg(external.path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let mut interp = Interpreter::new();
        interp.root_dir = dir.path().to_path_buf();
        interp.current_dir = dir.path().to_path_buf();
        interp.graphics_window_enabled = false;
        let screen = "2x1:112233abcdef";
        interp.assign("GSCR$", Value::string(screen)).unwrap();
        interp
            .execute_bsave("\"images/capture.PNG\", GSCR$")
            .unwrap();
        assert_eq!(
            Graphics::load_png_to_gscr(&external.path().join("capture.PNG")).unwrap(),
            screen
        );
        interp.execute_cd("\"images\"").unwrap();
        interp.execute_bload("\"capture.png\", LOADED$").unwrap();
        assert_eq!(interp.string_variables.get("LOADED$").unwrap(), screen);
        interp.execute_bsave("\"../../root.png\", LOADED$").unwrap();
        assert_eq!(
            fs::read(dir.path().join("root.png")).unwrap(),
            fs::read(external.path().join("capture.PNG")).unwrap()
        );
        assert!(!external.path().join("root.png").exists());
        assert!(interp.graphics_window.is_none());
    }
}

fn graphics_window_enabled(prefer_window: bool) -> bool {
    match std::env::var("AVL_BASIC_WINDOW") {
        Ok(value)
            if matches!(
                value.to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            ) =>
        {
            true
        }
        Ok(value)
            if matches!(
                value.to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            ) =>
        {
            false
        }
        _ => prefer_window || io::stdout().is_terminal(),
    }
}

#[derive(Debug, Clone)]
struct SimpleRng {
    state: [u32; 624],
    index: usize,
}

impl SimpleRng {
    fn new(seed: u64) -> Self {
        let key = if seed <= u32::MAX as u64 {
            vec![seed as u32]
        } else {
            vec![seed as u32, (seed >> 32) as u32]
        };
        Self::from_key(&key)
    }

    fn from_key(key: &[u32]) -> Self {
        let mut state = [0u32; 624];
        state[0] = 19650218;
        for i in 1..624 {
            state[i] = 1812433253u32
                .wrapping_mul(state[i - 1] ^ (state[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        let mut i = 1usize;
        let mut j = 0usize;
        let mut k = 624usize.max(key.len());
        while k > 0 {
            state[i] = (state[i] ^ ((state[i - 1] ^ (state[i - 1] >> 30)).wrapping_mul(1664525)))
                .wrapping_add(key[j])
                .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= 624 {
                state[0] = state[623];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
            k -= 1;
        }
        for _ in 1..624 {
            state[i] = (state[i]
                ^ ((state[i - 1] ^ (state[i - 1] >> 30)).wrapping_mul(1566083941)))
            .wrapping_sub(i as u32);
            i += 1;
            if i >= 624 {
                state[0] = state[623];
                i = 1;
            }
        }
        state[0] = 0x8000_0000;
        Self { state, index: 624 }
    }

    fn next_f64(&mut self) -> f64 {
        Self::number_from_words(self.next_u32(), self.next_u32())
    }

    #[inline]
    fn number_from_words(first: u32, second: u32) -> f64 {
        let a = (first >> 5) as u64;
        let b = (second >> 6) as u64;
        ((a << 26) + b) as f64 / ((1u64 << 53) as f64)
    }

    fn fill_matrix(&mut self, values: &mut [f64], dims: &[usize], base_one: bool) {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 is available on the current CPU and OS.
            unsafe { mat_rng_avx2::fill(self, values, dims, base_one) };
            return;
        }
        self.fill_matrix_scalar(values, dims, base_one);
    }

    fn fill_matrix_scalar(&mut self, values: &mut [f64], dims: &[usize], base_one: bool) {
        if base_one {
            self.fill_base_one(values, dims, Self::fill_numbers);
        } else {
            self.fill_numbers(values);
        }
    }

    fn fill_numbers(&mut self, values: &mut [f64]) {
        for value in values {
            *value = self.next_f64();
        }
    }

    fn fill_base_one(
        &mut self,
        values: &mut [f64],
        dims: &[usize],
        fill_row: impl Fn(&mut Self, &mut [f64]) + Copy,
    ) {
        match dims {
            [_] => fill_row(self, &mut values[1..]),
            [bound, inner @ ..] => {
                let stride = values.len() / (bound + 1);
                for block in values.chunks_exact_mut(stride).skip(1) {
                    self.fill_base_one(block, inner, fill_row);
                }
            }
            [] => unreachable!("an array has at least one dimension"),
        }
    }

    fn next_u32(&mut self) -> u32 {
        if self.index >= 624 {
            self.twist();
        }
        let word = self.state[self.index];
        self.index += 1;
        Self::temper(word)
    }

    #[inline]
    fn temper(mut y: u32) -> u32 {
        y ^= y >> 11;
        y ^= (y << 7) & 0x9D2C5680;
        y ^= (y << 15) & 0xEFC60000;
        y ^= y >> 18;
        y
    }

    fn twist(&mut self) {
        for i in 0..624 {
            let x = (self.state[i] & 0x8000_0000) + (self.state[(i + 1) % 624] & 0x7fff_ffff);
            let mut x_a = x >> 1;
            if x & 1 != 0 {
                x_a ^= 0x9908_B0DF;
            }
            self.state[i] = self.state[(i + 397) % 624] ^ x_a;
        }
        self.index = 0;
    }
}

fn starts_with_line_number(line: &str) -> bool {
    let mut chars = line.chars().peekable();
    let mut saw_digit = false;
    while chars.peek().is_some_and(|ch| ch.is_ascii_digit()) {
        saw_digit = true;
        chars.next();
    }
    saw_digit && chars.peek().map_or(true, |ch| ch.is_whitespace())
}

fn is_assignment(command: &str) -> bool {
    find_assignment_equal(command).is_some()
}

fn starts_keyword(text: &str, word: &str) -> bool {
    text.strip_prefix(word).is_some_and(|rest| {
        rest.chars()
            .next()
            .is_none_or(|ch| !ch.is_alphanumeric() && ch != '_' && ch != '$')
    })
}

fn first_word_is(command: &str, word: &str) -> bool {
    command
        .trim_start()
        .split_whitespace()
        .next()
        .is_some_and(|first| first.eq_ignore_ascii_case(word))
}

fn immediate_arg<'a>(command: &'a str, upper_command: &str, word: &str) -> Option<&'a str> {
    let upper_word = word.to_ascii_uppercase();
    if upper_command == upper_word {
        return Some("");
    }
    let rest = upper_command.strip_prefix(&upper_word)?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(command[word.len()..].trim())
}

fn is_non_immediate_command(first: &str) -> bool {
    language::is_program_command_word(first)
}

fn is_immediate_only_command(first: &str, upper_command: &str) -> bool {
    language::is_immediate_command_word(first)
        || (matches!(first, "HELP" | "PACK" | "PROFILE") && !is_assignment(upper_command))
        || (first == "EXIT"
            && !matches!(
                upper_command,
                "EXIT FOR" | "EXIT WHILE" | "EXIT FN" | "EXIT SUB"
            ))
}

fn parse_line_number_literal(source: &str) -> Option<i32> {
    let trimmed = source.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<i32>().ok()
}

#[derive(Debug, Clone, Copy)]
enum LineRangeSpec {
    Single(i32),
    Range(Option<i32>, Option<i32>),
}

impl LineRangeSpec {
    fn bounds_for(self, lines: &[i32]) -> (i32, i32) {
        match self {
            LineRangeSpec::Single(line) => (line, line),
            LineRangeSpec::Range(start, end) => {
                let first = lines.first().copied().unwrap_or(0);
                let last = lines.last().copied().unwrap_or(0);
                (start.unwrap_or(first), end.unwrap_or(last))
            }
        }
    }
}

fn parse_line_range_spec(
    source: &str,
    single_invalid: ErrorCode,
    range_invalid: ErrorCode,
) -> BasicResult<LineRangeSpec> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Ok(LineRangeSpec::Range(None, None));
    }
    if let Some((start, end)) = trimmed.split_once('-') {
        let start = if start.trim().is_empty() {
            None
        } else {
            Some(parse_line_number_literal(start).ok_or_else(|| BasicError::new(range_invalid))?)
        };
        let end = if end.trim().is_empty() {
            None
        } else {
            Some(parse_line_number_literal(end).ok_or_else(|| BasicError::new(range_invalid))?)
        };
        if start.is_some() && end.is_some() && start > end {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        return Ok(LineRangeSpec::Range(start, end));
    }
    let line = parse_line_number_literal(trimmed).ok_or_else(|| BasicError::new(single_invalid))?;
    Ok(LineRangeSpec::Single(line))
}

fn parse_delete_range(source: &str) -> BasicResult<(i32, i32)> {
    let trimmed = source.trim();
    let Some((start, end)) = trimmed.split_once('-') else {
        let line = parse_line_number_literal(trimmed)
            .ok_or_else(|| BasicError::new(ErrorCode::InvalidLineNumber))?;
        return Ok((line, line));
    };
    let start = parse_line_number_literal(start)
        .ok_or_else(|| BasicError::new(ErrorCode::InvalidLineNumber))?;
    let end = parse_line_number_literal(end)
        .ok_or_else(|| BasicError::new(ErrorCode::InvalidLineNumber))?;
    Ok((start.min(end), start.max(end)))
}

fn parse_function_header(header: &str) -> BasicResult<(String, Vec<String>)> {
    let open = header.find('(');
    let (name, params) = if let Some(open) = open {
        let close = header
            .rfind(')')
            .ok_or_else(|| BasicError::new(ErrorCode::Syntax))?;
        let raw_params = header[open + 1..close].trim();
        let params = if raw_params.is_empty() {
            Vec::new()
        } else {
            split_arguments(raw_params)
                .into_iter()
                .map(|s| s.to_ascii_uppercase())
                .collect()
        };
        (header[..open].trim().to_ascii_uppercase(), params)
    } else {
        (header.trim().to_ascii_uppercase(), Vec::new())
    };
    if !is_basic_identifier(&name) || !name.starts_with("FN") {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    if params.iter().any(|param| !is_basic_identifier(param)) {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    Ok((name, params))
}

fn parse_sub_header(header: &str) -> BasicResult<(String, Vec<String>)> {
    let open = header.find('(');
    let (name, params) = if let Some(open) = open {
        let close = header
            .rfind(')')
            .ok_or_else(|| BasicError::new(ErrorCode::Syntax))?;
        if !header[close + 1..].trim().is_empty() {
            return Err(BasicError::new(ErrorCode::Syntax));
        }
        let raw_params = header[open + 1..close].trim();
        let params = if raw_params.is_empty() {
            Vec::new()
        } else {
            split_arguments(raw_params)
                .into_iter()
                .map(|s| s.to_ascii_uppercase())
                .collect()
        };
        (header[..open].trim().to_ascii_uppercase(), params)
    } else {
        (header.trim().to_ascii_uppercase(), Vec::new())
    };
    if !is_basic_identifier(&name) {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    let mut seen = Vec::new();
    for param in &params {
        if !is_basic_identifier(param)
            || param.eq_ignore_ascii_case(&name)
            || seen.iter().any(|existing: &String| existing == param)
        {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        seen.push(param.clone());
    }
    Ok((name, params))
}

fn axis_tics_token_is_scientific(token: &str) -> bool {
    let mut text = token.trim();
    if text.is_empty() {
        return false;
    }

    loop {
        let Some(inner) = text.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
            break;
        };
        let mut depth = 0i32;
        let mut encloses_all = true;
        for (idx, ch) in text.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && idx != text.len() - 1 {
                        encloses_all = false;
                        break;
                    }
                }
                _ => {}
            }
            if depth < 0 {
                encloses_all = false;
                break;
            }
        }
        if !encloses_all || depth != 0 {
            break;
        }
        text = inner.trim();
        if text.is_empty() {
            return false;
        }
    }

    let normalized = text.replace('_', "");
    let mut chars = normalized.chars().peekable();
    if matches!(chars.peek().copied(), Some('+') | Some('-')) {
        chars.next();
    }

    let mut digits_before = 0usize;
    while matches!(chars.peek().copied(), Some(ch) if ch.is_ascii_digit()) {
        digits_before += 1;
        chars.next();
    }

    let mut digits_after = 0usize;
    if matches!(chars.peek().copied(), Some('.')) {
        chars.next();
        while matches!(chars.peek().copied(), Some(ch) if ch.is_ascii_digit()) {
            digits_after += 1;
            chars.next();
        }
    }

    if digits_before == 0 && digits_after == 0 {
        return false;
    }
    if !matches!(chars.next(), Some('E') | Some('e')) {
        return false;
    }
    if matches!(chars.peek().copied(), Some('+') | Some('-')) {
        chars.next();
    }

    let mut exponent_digits = 0usize;
    while matches!(chars.peek().copied(), Some(ch) if ch.is_ascii_digit()) {
        exponent_digits += 1;
        chars.next();
    }
    exponent_digits > 0 && chars.next().is_none()
}

fn simple_string_variable_name(name: &str) -> Option<Cow<'_, str>> {
    let name = name.trim();
    if !name.ends_with('$') || !is_basic_identifier_shape(name) {
        return None;
    }
    let upper = uppercase_name(name);
    (!is_reserved_uppercase_identifier_name(&upper)).then_some(upper)
}

fn replace_mid_general(
    original: &mut String,
    start: usize,
    count: Option<usize>,
    replacement: &str,
) {
    let mut remaining = original.char_indices().skip(start).peekable();
    let Some(&(first, _)) = remaining.peek() else {
        return;
    };
    let mut end = first;
    let mut bytes = 0;
    for ((at, old), new) in remaining
        .zip(replacement.chars())
        .take(count.unwrap_or(usize::MAX))
    {
        end = at + old.len_utf8();
        bytes += new.len_utf8();
    }
    original.replace_range(first..end, &replacement[..bytes]);
}

fn parse_call_statement(args: &str) -> BasicResult<(String, Vec<String>)> {
    let text = args.trim();
    if text.is_empty() {
        return Err(BasicError::new(ErrorCode::Syntax));
    }
    let mut end = 0usize;
    for (idx, ch) in text.char_indices() {
        if idx == 0 {
            if !ch.is_ascii_alphabetic() && ch != '_' {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
        } else if !is_ident_char_for_parse(ch) && ch != '.' {
            break;
        }
        end = idx + ch.len_utf8();
    }
    let name = text[..end].to_ascii_uppercase();
    let valid_name = match name.split_once('.') {
        Some((alias, routine)) => is_import_alias(alias) && is_basic_identifier(routine),
        None => is_basic_identifier(&name),
    };
    if !valid_name {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    let rest = text[end..].trim();
    if rest.is_empty() {
        return Ok((name, Vec::new()));
    }
    if !rest.starts_with('(') || !rest.ends_with(')') {
        return Err(BasicError::new(ErrorCode::Syntax));
    }
    let body = rest[1..rest.len() - 1].trim();
    let args = if body.is_empty() {
        Vec::new()
    } else {
        split_arguments(body)
    };
    Ok((name, args))
}

fn is_ident_char_for_parse(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

fn parse_local_specs(args: &str) -> BasicResult<Vec<LocalSpec>> {
    if args.trim().is_empty() {
        return Err(BasicError::new(ErrorCode::Syntax));
    }
    split_arguments(args)
        .into_iter()
        .map(|spec| {
            let spec = spec.trim().to_string();
            if spec.is_empty() {
                return Err(BasicError::new(ErrorCode::InvalidArgument));
            }
            if let Some(open) = spec.find('(') {
                let close = spec
                    .rfind(')')
                    .ok_or_else(|| BasicError::new(ErrorCode::Syntax))?;
                if !spec[close + 1..].trim().is_empty() {
                    return Err(BasicError::new(ErrorCode::Syntax));
                }
                let name = spec[..open].trim().to_ascii_uppercase();
                if !is_basic_identifier(&name) {
                    return Err(BasicError::new(ErrorCode::InvalidArgument));
                }
                let dims = split_arguments(&spec[open + 1..close]);
                if dims.is_empty() || dims.iter().any(|dim| dim.trim().is_empty()) {
                    return Err(BasicError::new(ErrorCode::NoDimension));
                }
                Ok(LocalSpec::Array { name, dims })
            } else {
                let name = spec.to_ascii_uppercase();
                if !is_basic_identifier(&name) {
                    return Err(BasicError::new(ErrorCode::InvalidArgument));
                }
                Ok(LocalSpec::Scalar(name))
            }
        })
        .collect()
}

fn local_spec_name(spec: &LocalSpec) -> &str {
    match spec {
        LocalSpec::Scalar(name) => name,
        LocalSpec::Array { name, .. } => name,
    }
}

#[cfg(test)]
mod data_file_debug_tests {
    use super::*;

    #[test]
    fn data_file_debug_restart_reopens_and_abort_closes_channels() {
        for restart in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let mut interpreter = Interpreter::new();
            interpreter.root_dir = directory.path().to_path_buf();
            interpreter.current_dir = directory.path().to_path_buf();
            interpreter
                .program
                .load_text("10 OPEN \"out\" FOR APPEND AS #1\n20 WRITE #1,1\n30 A=1\n40 END")
                .unwrap();
            let mut debugger = Debugger::scripted(if restart {
                vec![
                    DebugAction::Continue,
                    DebugAction::Restart,
                    DebugAction::Continue,
                    DebugAction::Continue,
                ]
            } else {
                vec![DebugAction::Continue, DebugAction::Abort]
            });
            debugger.set_breakpoint(30, true);
            interpreter.run_debug_session(debugger).unwrap();
            assert_eq!(
                fs::read_to_string(directory.path().join("out")).unwrap(),
                if restart { "1\n1\n" } else { "1\n" }
            );
            assert_eq!(
                interpreter
                    .process_immediate("WRITE #1,2")
                    .unwrap_err()
                    .code,
                ErrorCode::FileNotOpen
            );
        }
    }

    #[test]
    fn data_file_debug_stop_retains_channel_until_cont_completion() {
        let directory = tempfile::tempdir().unwrap();
        let mut interpreter = Interpreter::new();
        interpreter.root_dir = directory.path().to_path_buf();
        interpreter.current_dir = directory.path().to_path_buf();
        interpreter
            .program
            .load_text(
                "10 OPEN \"out\" FOR OUTPUT AS #1\n20 WRITE #1,1\n30 STOP\n40 WRITE #1,3\n50 END",
            )
            .unwrap();
        let (outcome, _) = interpreter
            .run_debug_session(Debugger::scripted([DebugAction::Continue]))
            .unwrap();
        assert_eq!(outcome, RunOutcome::Stop);
        interpreter.process_immediate("WRITE #1,2").unwrap();
        interpreter.process_immediate("CONT").unwrap();
        assert_eq!(
            fs::read_to_string(directory.path().join("out")).unwrap(),
            "1\n2\n3\n"
        );
        assert_eq!(
            interpreter
                .process_immediate("WRITE #1,4")
                .unwrap_err()
                .code,
            ErrorCode::FileNotOpen
        );
    }
}

fn file_syntax_separator(source: &str, separator: &str) -> Option<usize> {
    let mut depth = 0;
    let mut quoted = false;
    for (pos, ch) in source.char_indices() {
        if ch == '"' {
            quoted = !quoted;
            continue;
        }
        if quoted {
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => (),
        }
        if depth != 0 {
            continue;
        }
        if separator == "," {
            if ch == ',' {
                return Some(pos);
            }
            continue;
        }
        if source
            .get(pos..pos + separator.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(separator))
            && (pos == 0
                || source[..pos]
                    .chars()
                    .last()
                    .is_some_and(char::is_whitespace))
            && source[pos + separator.len()..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace)
        {
            return Some(pos);
        }
    }
    None
}

fn assignment_target_is_string(lhs: &str) -> bool {
    lhs.trim()
        .split('(')
        .next()
        .unwrap_or("")
        .trim()
        .ends_with('$')
}

fn numbered_line_code(source: &str) -> Option<&str> {
    let text = source.trim_start();
    let digit_end = text
        .char_indices()
        .take_while(|(_, ch)| ch.is_ascii_digit())
        .map(|(idx, ch)| idx + ch.len_utf8())
        .last()?;
    let rest = &text[digit_end..];
    if rest.is_empty() || rest.chars().next().is_some_and(char::is_whitespace) {
        Some(rest)
    } else {
        None
    }
}

fn numbered_line_number(source: &str) -> Option<i32> {
    let text = source.trim_start();
    let digit_end = text
        .char_indices()
        .take_while(|(_, ch)| ch.is_ascii_digit())
        .map(|(idx, ch)| idx + ch.len_utf8())
        .last()?;
    text[..digit_end].parse().ok()
}

pub(crate) fn record_identifier_case_forms(
    source: &str,
    cases: &mut HashMap<String, String>,
    overwrite: bool,
) {
    if crate::labels::label_definition(source).is_some() {
        return;
    }
    let original_cases = overwrite.then(|| cases.clone());
    for command in split_commands(source) {
        let trimmed = command.trim_start();
        let first = trimmed
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if matches!(first.as_str(), "DATA" | "REM")
            || console::import_alias_offset(&command).is_some()
        {
            continue;
        }

        let chars: Vec<char> = command.chars().collect();
        let symbolic_ranges = crate::labels::symbolic_name_ranges(&command);
        let contextual_offsets = console::contextual_keyword_byte_offsets(&command);
        let mut i = 0usize;
        let mut in_string = false;
        let mut after_def = false;
        let mut skip_callable_name = false;
        while i < chars.len() {
            let ch = chars[i];
            if ch == '"' {
                in_string = !in_string;
                i += 1;
                continue;
            }
            if in_string {
                i += 1;
                continue;
            }
            if ch.is_ascii_alphabetic() || ch == '_' {
                let start = i;
                i += 1;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '$')
                {
                    i += 1;
                }
                let ident: String = chars[start..i].iter().collect();
                let byte_start: usize = chars[..start].iter().map(|ch| ch.len_utf8()).sum();
                if symbolic_ranges
                    .iter()
                    .any(|range| range.contains(&byte_start))
                {
                    continue;
                }
                let upper = ident.to_ascii_uppercase();

                if chars.get(start.wrapping_sub(1)) == Some(&'.') || chars.get(i) == Some(&'.') {
                    skip_callable_name = false;
                    after_def = false;
                    continue;
                }
                if skip_callable_name {
                    skip_callable_name = false;
                    after_def = false;
                    continue;
                }
                if upper == "DEF" {
                    after_def = true;
                    continue;
                }
                if upper == "CALL" {
                    skip_callable_name = true;
                    after_def = false;
                    continue;
                }
                if after_def {
                    after_def = false;
                    if upper == "SUB" {
                        skip_callable_name = true;
                    }
                    continue;
                }
                if upper.starts_with("FN")
                    || console::is_known_basic_word(&upper)
                    || contextual_offsets.contains(&byte_start)
                {
                    continue;
                }
                if is_basic_identifier(&ident) {
                    if overwrite {
                        // Unchanged references must not undo a spelling edited earlier in the line.
                        if original_cases.as_ref().and_then(|forms| forms.get(&upper))
                            != Some(&ident)
                        {
                            cases.insert(upper, ident);
                        }
                    } else {
                        cases.entry(upper).or_insert(ident);
                    }
                }
                continue;
            }
            if !ch.is_whitespace() {
                after_def = false;
            }
            i += 1;
        }
    }
}

fn assignment_target_is_reserved_function(lhs: &str) -> bool {
    let name = lhs
        .trim()
        .split('(')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    is_reserved_matrix_function_name(&name)
}

fn is_reserved_matrix_function_name(name: &str) -> bool {
    matches!(
        name,
        "ABSUM"
            | "AMAX"
            | "AMAXCOL"
            | "AMAXROW"
            | "AMIN"
            | "AMINCOL"
            | "AMINROW"
            | "CNORM"
            | "CNORMCOL"
            | "DOT"
            | "FNORM"
            | "MAXAB"
            | "MAXABCOL"
            | "MAXABROW"
            | "RNORM"
            | "RNORMROW"
            | "SUM"
    )
}

fn assignment_identifier_case(lhs: &str) -> Option<(String, String)> {
    let trimmed = lhs.trim();
    let base = trimmed
        .split('(')
        .next()
        .unwrap_or("")
        .trim()
        .strip_prefix("MID$")
        .unwrap_or_else(|| trimmed.split('(').next().unwrap_or("").trim());
    if is_basic_identifier(base) {
        Some((base.to_ascii_uppercase(), base.to_string()))
    } else {
        None
    }
}

fn is_basic_identifier(name: &str) -> bool {
    if is_reserved_identifier_name(name) {
        return false;
    }
    is_basic_identifier_shape(name)
}

fn is_basic_identifier_shape(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic() && first != '_' {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '$')
}

fn apply_identifier_case(source: &str, cases: &HashMap<String, String>) -> String {
    if cases.is_empty() {
        return source.to_string();
    }
    let mut out = String::with_capacity(source.len());
    let symbolic_ranges = crate::labels::symbolic_name_ranges(source);
    let import_alias = console::import_alias_offset(source);
    let contextual_offsets = console::contextual_keyword_byte_offsets(source);
    let mut chars = source.char_indices().peekable();
    let mut in_string = false;
    let mut in_data = false;
    while let Some((idx, ch)) = chars.next() {
        if ch == '"' {
            in_string = !in_string;
            out.push(ch);
            continue;
        }
        if !in_string && ch == '\'' {
            out.push_str(&source[idx..]);
            break;
        }
        if !in_string && ch == ':' {
            in_data = false;
        }
        if !in_string && !in_data && (ch.is_ascii_alphabetic() || ch == '_') {
            let start = idx;
            let mut end = idx + ch.len_utf8();
            while let Some((next_idx, next_ch)) = chars.peek().copied() {
                if next_ch.is_ascii_alphanumeric() || next_ch == '_' || next_ch == '$' {
                    chars.next();
                    end = next_idx + next_ch.len_utf8();
                } else {
                    break;
                }
            }
            let ident = &source[start..end];
            if symbolic_ranges.iter().any(|range| range.contains(&start))
                || import_alias == Some(start)
                || contextual_offsets.contains(&start)
                || source.as_bytes().get(start.wrapping_sub(1)) == Some(&b'.')
                || source.as_bytes().get(end) == Some(&b'.')
            {
                out.push_str(ident);
                continue;
            }
            if ident.eq_ignore_ascii_case("REM") && identifier_boundary(source, start, end) {
                out.push_str(ident);
                out.push_str(&source[end..]);
                break;
            } else if ident.eq_ignore_ascii_case("DATA") && identifier_boundary(source, start, end)
            {
                out.push_str(ident);
                in_data = true;
            } else if let Some(display) = cases.get(&ident.to_ascii_uppercase()) {
                out.push_str(display);
            } else {
                out.push_str(ident);
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn identifier_boundary(source: &str, start: usize, end: usize) -> bool {
    let before = source[..start]
        .chars()
        .next_back()
        .map_or(true, |ch| !is_basic_identifier_char(ch));
    let after = source[end..]
        .chars()
        .next()
        .map_or(true, |ch| !is_basic_identifier_char(ch));
    before && after
}

fn is_basic_identifier_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

fn is_mouse_event_name(name: &str) -> bool {
    matches!(
        name,
        "MOVE"
            | "LEFTDOWN"
            | "LEFTUP"
            | "LEFTDRAG"
            | "RIGHTDOWN"
            | "RIGHTUP"
            | "RIGHTDRAG"
            | "WHEEL"
    )
}

fn cursor_before(left: &Cursor, right: &Cursor) -> bool {
    left.line_idx < right.line_idx
        || (left.line_idx == right.line_idx && left.cmd_idx < right.cmd_idx)
}

fn cursor_after(left: &Cursor, right: &Cursor) -> bool {
    left.line_idx > right.line_idx
        || (left.line_idx == right.line_idx && left.cmd_idx > right.cmd_idx)
}

fn cursor_in_exited_block(cursor: &Cursor, start: &Cursor, target: &Cursor) -> bool {
    (cursor == start || cursor_after(cursor, start)) && cursor_before(cursor, target)
}

fn set_numeric_binding_ref(variables: &mut NumericVariables, name: &str, value: f64) {
    if let Some(slot) = variables.get_mut(name) {
        *slot = value;
    } else {
        variables.insert(name.to_string(), value);
    }
}

fn set_string_binding_ref(variables: &mut StringVariables, name: &str, value: String) {
    if let Some(slot) = variables.get_mut(name) {
        *slot = value;
    } else {
        variables.insert(name.to_string(), value);
    }
}

fn set_array_binding_ref(arrays: &mut ArrayVariables, name: &str, value: ArrayValue) {
    if let Some(slot) = arrays.get_cell_mut(name) {
        *slot = value;
    } else {
        arrays.insert(name.to_string(), value);
    }
}

fn save_numeric_binding_ref<'a>(
    variables: &NumericVariables,
    saved: &mut Vec<(&'a str, Option<f64>)>,
    name: &'a str,
) {
    if saved.iter().any(|(existing, _)| *existing == name) {
        return;
    }
    saved.push((name, variables.get(name).copied()));
}

fn save_string_binding_ref<'a>(
    variables: &StringVariables,
    saved: &mut Vec<(&'a str, Option<String>)>,
    name: &'a str,
) {
    if saved.iter().any(|(existing, _)| *existing == name) {
        return;
    }
    saved.push((name, variables.get(name).cloned()));
}

fn save_array_binding_ref<'a>(
    arrays: &ArrayVariables,
    saved: &mut Vec<(&'a str, SavedArrayBinding)>,
    name: &'a str,
) {
    if saved.iter().any(|(existing, _)| *existing == name) {
        return;
    }
    let value = arrays.get(name).map(|array| {
        let saved = array.clone();
        saved.debug_binding_id.set(array.debug_binding_id.get());
        saved
    });
    saved.push((name, SavedArrayBinding::Value(value)));
}

fn save_array_alias_binding_ref<'a>(
    aliases: &FastHashMap<String, String>,
    saved: &mut Vec<(&'a str, Option<String>)>,
    name: &'a str,
) {
    if saved.iter().any(|(existing, _)| *existing == name) {
        return;
    }
    saved.push((name, aliases.get(name).cloned()));
}

fn restore_numeric_bindings_ref(variables: &mut NumericVariables, saved: Vec<(&str, Option<f64>)>) {
    for (name, value) in saved {
        if let Some(value) = value {
            set_numeric_binding_ref(variables, name, value);
        } else {
            variables.remove(name);
        }
    }
}

fn restore_string_bindings_ref(
    variables: &mut StringVariables,
    saved: Vec<(&str, Option<String>)>,
) {
    for (name, value) in saved {
        if let Some(value) = value {
            set_string_binding_ref(variables, name, value);
        } else {
            variables.remove(name);
        }
    }
}

fn tokenize_mat_input_line(line: &str) -> (Vec<String>, bool) {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in line.chars() {
        if in_quotes {
            current.push(ch);
            if ch == '"' {
                in_quotes = false;
            }
            continue;
        }
        if ch == '"' {
            in_quotes = true;
            current.push(ch);
        } else if ch == ',' {
            tokens.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    tokens.push(current.trim().to_string());
    (tokens, in_quotes)
}

#[cfg(windows)]
fn console_read_key_code() -> Option<u8> {
    #[cfg_attr(not(target_feature = "crt-static"), link(name = "msvcrt"))]
    extern "C" {
        fn _kbhit() -> i32;
        fn _getch() -> i32;
    }

    unsafe {
        if _kbhit() == 0 {
            return None;
        }
        let first = _getch();
        if first == 0 || first == 224 {
            let second = _getch();
            return (0..=255)
                .contains(&second)
                .then_some(second as u8)
                .and_then(crate::keyboard::windows_extended_key_code);
        }
        (0..=255).contains(&first).then_some(first as u8)
    }
}

#[cfg(not(windows))]
fn console_read_key_code() -> Option<u8> {
    console::read_runtime_key_code()
}

fn write_program_file(path: &Path, backup: &Path, content: &[u8]) -> io::Result<()> {
    use std::io::Read;

    let link_target;
    let path = if path
        .symlink_metadata()
        .is_ok_and(|entry| entry.is_symlink())
    {
        link_target = path.canonicalize()?;
        link_target.as_path()
    } else {
        path
    };
    let parent = path.parent().expect("resolved program path has a parent");
    let mut original = match fs::OpenOptions::new().read(true).write(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let staged = stage_program_file(parent, content, None)?;
            return staged
                .persist_noclobber(path)
                .map(|_| ())
                .map_err(|error| error.error);
        }
        Err(error) => return Err(error),
    };
    let metadata = original.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "SAVE requires a regular file.",
        ));
    }
    let mut previous = Vec::new();
    original.read_to_end(&mut previous)?;
    drop(original);
    if previous == content {
        return Ok(());
    }

    let permissions = metadata.permissions();
    let staged = stage_program_file(parent, content, Some(&permissions))?;
    let backup_parent = backup.parent().expect("resolved backup path has a parent");
    let staged_backup = stage_program_file(backup_parent, &previous, Some(&permissions))?;
    staged_backup.persist(backup).map_err(|error| error.error)?;
    staged
        .persist(path)
        .map(|_| ())
        .map_err(|error| error.error)
}

fn stage_program_file(
    parent: &Path,
    content: &[u8],
    permissions: Option<&fs::Permissions>,
) -> io::Result<tempfile::NamedTempFile> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".avl-save-");
    #[cfg(unix)]
    if permissions.is_none() {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    let mut staged = builder.tempfile_in(parent)?;
    staged.write_all(content)?;
    if let Some(permissions) = permissions {
        staged.as_file().set_permissions(permissions.clone())?;
    }
    staged.as_file().sync_all()?;
    Ok(staged)
}

fn read_program_file(path: &Path) -> BasicResult<Program> {
    let file = fs::File::open(path).map_err(file_io_error)?;
    let mut program = Program::default();
    for (index, line) in io::BufReader::new(file).lines().enumerate() {
        let file_line = index + 1;
        let line = line.map_err(|error| {
            if error.kind() == io::ErrorKind::InvalidData {
                BasicError::new(ErrorCode::InvalidLineFormat)
                    .with_detail(format!("File line {file_line}. Invalid UTF-8."))
            } else {
                file_io_error(error)
            }
        })?;
        program.add_source_line(&line).map_err(|error| {
            let message = error.code.message();
            error.with_detail(format!("File line {file_line}. {message}"))
        })?;
    }
    Ok(program)
}

fn read_validated_program_text(path: &Path) -> BasicResult<String> {
    let text = fs::read_to_string(path).map_err(|error| {
        if error.kind() == io::ErrorKind::InvalidData {
            BasicError::new(ErrorCode::InvalidLineFormat)
        } else {
            file_io_error(error)
        }
    })?;
    // Validate the physical line format before replacing or overlaying any
    // live program lines; declaration/body validation remains separate.
    let mut validated = Program::default();
    validated.load_text(&text)?;
    Ok(text)
}

fn file_io_error(err: io::Error) -> BasicError {
    if err.kind() == io::ErrorKind::NotFound {
        BasicError::new(ErrorCode::FileNotFound)
    } else {
        BasicError::new(ErrorCode::InvalidValue).with_detail(err.to_string())
    }
}

fn extract_quoted_path_text(value: &str) -> BasicResult<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        let path = &trimmed[1..trimmed.len() - 1];
        if path.is_empty() {
            return Err(BasicError::new(ErrorCode::InvalidArgument));
        }
        Ok(path.to_string())
    } else {
        Err(BasicError::new(ErrorCode::MissingQuotes))
    }
}

fn extract_quoted_text_allow_empty(value: &str) -> BasicResult<String> {
    let trimmed = value.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        Ok(trimmed[1..trimmed.len() - 1].to_string())
    } else {
        Err(BasicError::new(ErrorCode::MissingQuotes))
    }
}

fn resolve_wildcard_pattern(value: &str) -> BasicResult<String> {
    let wildcard = extract_quoted_text_allow_empty(value)?;
    if wildcard.contains('/') || wildcard.contains('\\') || wildcard.contains("..") {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    if !wildcard
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | '?' | '*'))
    {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    Ok(if wildcard.is_empty() {
        "*.bas".to_string()
    } else {
        wildcard
    })
}

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn basic_error_number(err: &BasicError) -> i32 {
    if let Some(detail) = &err.detail {
        if let Some(rest) = detail.strip_prefix("Error ") {
            if let Ok(number) = rest.trim().parse::<i32>() {
                return number;
            }
        }
    }
    err.code.number()
}

fn color_number_from_value(value: Value) -> BasicResult<i32> {
    match value {
        Value::Number(n) => color_number_from_number(n),
        Value::Str(text) => color_number_from_string(&text),
        Value::ArrayRef(_) => Err(BasicError::new(ErrorCode::TypeMismatch)),
    }
}

fn color_number_from_number(n: f64) -> BasicResult<i32> {
    if !n.is_finite() {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    let color = n as i32;
    if color < 0 || color > 0x00ff_ffff {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    Ok(color)
}

fn rgb_component_from_value(value: &Value) -> BasicResult<i32> {
    match value {
        Value::Number(n) => rgb_component_from_number(*n),
        Value::Str(text) => rgb_component_from_string(text),
        Value::ArrayRef(_) => Err(BasicError::new(ErrorCode::TypeMismatch)),
    }
}

fn rgb_component_from_number(n: f64) -> BasicResult<i32> {
    if !n.is_finite() {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    let component = n as i32;
    validate_rgb_component(component)
}

fn rgb_component_from_string(text: &str) -> BasicResult<i32> {
    let value = text
        .trim()
        .parse::<f64>()
        .map_err(|_| BasicError::new(ErrorCode::InvalidArgument))?;
    if !value.is_finite() {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    validate_rgb_component(value.round() as i32)
}

fn validate_rgb_component(component: i32) -> BasicResult<i32> {
    if !(0..=255).contains(&component) {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    Ok(component)
}

fn color_number_from_string(text: &str) -> BasicResult<i32> {
    let trimmed = text.trim();
    if let Some((r, g, b)) = parse_rgb_string_components(trimmed)? {
        return rgb_number(r, g, b);
    }
    if let Some(hex) = trimmed.strip_prefix('#') {
        let expanded = if hex.len() == 3 {
            let mut out = String::with_capacity(6);
            for ch in hex.chars() {
                out.push(ch);
                out.push(ch);
            }
            out
        } else {
            hex.to_string()
        };
        if expanded.len() == 6 && expanded.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return i32::from_str_radix(&expanded, 16)
                .map_err(|_| BasicError::new(ErrorCode::InvalidArgument));
        }
    }
    if let Some((r, g, b)) = named_color_rgb(trimmed) {
        return rgb_number(r, g, b);
    }
    Err(BasicError::new(ErrorCode::InvalidArgument))
}

fn parse_rgb_string(text: &str) -> BasicResult<(i32, i32, i32)> {
    if let Some(rgb) = parse_rgb_string_components(text)? {
        return Ok(rgb);
    }
    if let Some((r, g, b)) = named_color_rgb(text) {
        return Ok((r, g, b));
    }
    Err(BasicError::new(ErrorCode::InvalidArgument))
}

fn parse_rgb_string_components(text: &str) -> BasicResult<Option<(i32, i32, i32)>> {
    if !text.contains(',') {
        return Ok(None);
    }
    let parts: Vec<_> = text.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    let mut rgb = [0i32; 3];
    for (idx, part) in parts.iter().enumerate() {
        rgb[idx] = rgb_component_from_string(part)?;
    }
    Ok(Some((rgb[0], rgb[1], rgb[2])))
}

fn array_dimension_bound(value: f64) -> BasicResult<usize> {
    if value.is_nan() || value < 0.0 {
        return Err(BasicError::new(ErrorCode::InvalidValue));
    }
    // Array indexes are i32 throughout the evaluator. Larger declared bounds
    // would create cells that no BASIC index can address. Keep the established
    // truncation of nonnegative fractional bounds before checking that limit.
    if !value.is_finite() || value.trunc() > i32::MAX as f64 {
        return Err(BasicError::new(ErrorCode::Overflow));
    }
    Ok(value as usize)
}

fn nonnegative_usize_arg(value: f64) -> BasicResult<usize> {
    if value.is_nan() {
        return Err(BasicError::new(ErrorCode::InvalidValue));
    }
    if !value.is_finite() || value > usize::MAX as f64 {
        return Err(BasicError::new(ErrorCode::Overflow));
    }
    Ok(value.max(0.0) as usize)
}

fn nonnegative_millis_arg(value: f64) -> BasicResult<u64> {
    if value.is_nan() {
        return Err(BasicError::new(ErrorCode::InvalidValue));
    }
    if !value.is_finite() || value > u64::MAX as f64 {
        return Err(BasicError::new(ErrorCode::Overflow));
    }
    Ok(value.max(0.0) as u64)
}

fn expression_uses_numeric_variable(expr: &Expr, variable: &str) -> bool {
    match expr {
        Expr::Var(name) => name.eq_ignore_ascii_case(variable),
        Expr::ArrayOrCall { args, .. } => args
            .iter()
            .any(|arg| expression_uses_numeric_variable(arg, variable)),
        Expr::StringIndex { target, index } => {
            expression_uses_numeric_variable(target, variable)
                || expression_uses_numeric_variable(index, variable)
        }
        Expr::Unary { expr, .. } => expression_uses_numeric_variable(expr, variable),
        Expr::Binary { left, right, .. } => {
            expression_uses_numeric_variable(left, variable)
                || expression_uses_numeric_variable(right, variable)
        }
        Expr::Number(_) | Expr::Str(_) | Expr::ArraySlice { .. } => false,
    }
}

fn clip_graph_segment(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    xmin: f64,
    xmax: f64,
    ymin: f64,
    ymax: f64,
) -> Option<(f64, f64, f64, f64)> {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let p = [-dx, dx, -dy, dy];
    let q = [x0 - xmin, xmax - x0, y0 - ymin, ymax - y0];
    let mut u1 = 0.0;
    let mut u2 = 1.0;
    for (pi, qi) in p.into_iter().zip(q) {
        if pi == 0.0 {
            if qi < 0.0 {
                return None;
            }
            continue;
        }
        let u = qi / pi;
        if pi < 0.0 {
            if u > u2 {
                return None;
            }
            if u > u1 {
                u1 = u;
            }
        } else {
            if u < u1 {
                return None;
            }
            if u < u2 {
                u2 = u;
            }
        }
    }
    Some((x0 + u1 * dx, y0 + u1 * dy, x0 + u2 * dx, y0 + u2 * dy))
}

fn graph_is_discontinuity_bridge(
    y0: f64,
    y1: f64,
    y_mid: Option<f64>,
    y_min: f64,
    y_max: f64,
) -> bool {
    let opposite_outside = (y0 > y_max && y1 < y_min) || (y0 < y_min && y1 > y_max);
    if !opposite_outside {
        return false;
    }
    match y_mid {
        Some(value) => value < y_min || value > y_max,
        None => true,
    }
}

fn named_color_rgb(name: &str) -> Option<(i32, i32, i32)> {
    let rgb = match name.trim().to_ascii_lowercase().as_str() {
        "black" => (0x00, 0x00, 0x00),
        "white" => (0xff, 0xff, 0xff),
        "red" => (0xff, 0x00, 0x00),
        "green" => (0x00, 0x80, 0x00),
        "blue" => (0x00, 0x00, 0xff),
        "yellow" => (0xff, 0xff, 0x00),
        "magenta" => (0xff, 0x00, 0xff),
        "cyan" => (0x00, 0xff, 0xff),
        "darkorange" => (0xff, 0x8c, 0x00),
        "purple" => (0x80, 0x00, 0x80),
        "brown" => (0xa5, 0x2a, 0x2a),
        "gray" => (0x80, 0x80, 0x80),
        "lightgreen" => (0x90, 0xee, 0x90),
        "lightblue" => (0xad, 0xd8, 0xe6),
        "lightgray" => (0xd3, 0xd3, 0xd3),
        "mediumpurple" => (0x93, 0x70, 0xdb),
        "lightcyan" => (0xe0, 0xff, 0xff),
        "hotpink" => (0xff, 0x69, 0xb4),
        "gold" => (0xff, 0xd7, 0x00),
        "indigo" => (0x4b, 0x00, 0x82),
        "violet" => (0xee, 0x82, 0xee),
        "steelblue" => (0x46, 0x82, 0xb4),
        "salmon" => (0xfa, 0x80, 0x72),
        "khaki" => (0xf0, 0xe6, 0x8c),
        "pink" => (0xff, 0xc0, 0xcb),
        "olive" => (0x80, 0x80, 0x00),
        "lime" => (0x00, 0xff, 0x00),
        "navy" => (0x00, 0x00, 0x80),
        "teal" => (0x00, 0x80, 0x80),
        "tan" => (0xd2, 0xb4, 0x8c),
        "maroon" => (0x80, 0x00, 0x00),
        "ivory" => (0xff, 0xff, 0xf0),
        _ => return None,
    };
    Some((rgb.0, rgb.1, rgb.2))
}

fn strip_wrapping_parens(source: &str) -> &str {
    let trimmed = source.trim();
    if !trimmed.starts_with('(') || !trimmed.ends_with(')') {
        return trimmed;
    }
    let mut depth = 0i32;
    let mut in_string = false;
    for (idx, ch) in trimmed.char_indices() {
        if ch == '"' {
            in_string = !in_string;
            continue;
        }
        if in_string {
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 && idx != trimmed.len() - 1 {
                    return trimmed;
                }
            }
            _ => {}
        }
    }
    &trimmed[1..trimmed.len() - 1]
}

fn whole_function_argument<'a>(source: &'a str, function: &str) -> Option<&'a str> {
    let mut trimmed = source.trim();
    loop {
        let stripped = strip_wrapping_parens(trimmed).trim();
        if stripped == trimmed {
            break;
        }
        trimmed = stripped;
    }
    let prefix_len = function.len();
    let Some(prefix) = trimmed.get(..prefix_len) else {
        return None;
    };
    if trimmed.len() <= prefix_len + 1
        || !prefix.eq_ignore_ascii_case(function)
        || !trimmed[prefix_len..].starts_with('(')
        || !trimmed.ends_with(')')
    {
        return None;
    }
    if strip_wrapping_parens(&trimmed[prefix_len..]) == &trimmed[prefix_len..] {
        return None;
    }
    Some(&trimmed[prefix_len + 1..trimmed.len() - 1])
}

fn parse_mat_print_item(item: &str) -> BasicResult<(MatOrientation, CopyReference)> {
    let trimmed = item.trim();
    let (orientation, operand) = match trimmed.get(..4) {
        Some(prefix) if prefix.eq_ignore_ascii_case("ROW ") => (MatOrientation::Row, &trimmed[4..]),
        Some(prefix) if prefix.eq_ignore_ascii_case("COL ") => (MatOrientation::Col, &trimmed[4..]),
        _ => (MatOrientation::Normal, trimmed),
    };
    let reference = CopyReference::parse(operand)
        .ok_or_else(|| BasicError::new(ErrorCode::ForbiddenExpression))?;
    Ok((orientation, reference))
}

fn classify_if_branch_command(command: &str) -> Option<IfBranchKind> {
    let upper = command.trim().to_ascii_uppercase();
    if upper.starts_with("ELSEIF ") {
        Some(IfBranchKind::ElseIf)
    } else if upper == "ELSE" {
        Some(IfBranchKind::Else)
    } else if upper == "END IF" || upper == "ENDIF" {
        Some(IfBranchKind::EndIf)
    } else {
        None
    }
}

fn validate_immediate_structure(commands: &[Rc<CachedCommand>]) -> BasicResult<()> {
    let mut loops = Vec::new();
    for (idx, command) in commands.iter().enumerate() {
        if let CachedCommand::InlineIfGuard {
            then_end_cmd_idx,
            else_cmd_idx,
            end_cmd_idx,
            ..
        } = command.as_ref()
        {
            if *then_end_cmd_idx == idx + 1
                || else_cmd_idx.is_some_and(|start| start == *end_cmd_idx)
            {
                return Err(BasicError::new(ErrorCode::NonImmediateCommand));
            }
        }
        match classify_cached_structure(command.as_ref()) {
            Some(CachedStructureKind::For) => loops.push(CachedStructureKind::For),
            Some(CachedStructureKind::While) => loops.push(CachedStructureKind::While),
            Some(CachedStructureKind::Next) => {
                if loops.pop() != Some(CachedStructureKind::For) {
                    return Err(BasicError::new(ErrorCode::NextWithoutFor));
                }
            }
            Some(CachedStructureKind::Wend) => {
                if loops.pop() != Some(CachedStructureKind::While) {
                    return Err(BasicError::new(ErrorCode::WendWithoutWhile));
                }
            }
            Some(
                CachedStructureKind::IfStart
                | CachedStructureKind::ElseIf
                | CachedStructureKind::Else
                | CachedStructureKind::EndIf,
            ) => {
                return Err(BasicError::new(ErrorCode::NonImmediateCommand));
            }
            None => {}
        }
    }
    match loops.last() {
        Some(CachedStructureKind::For) => Err(BasicError::new(ErrorCode::ForWithoutNext)),
        Some(CachedStructureKind::While) => Err(BasicError::new(ErrorCode::WhileWithoutWend)),
        _ => Ok(()),
    }
}

fn find_after_immediate_loop(
    commands: &[Rc<CachedCommand>],
    cursor: &Cursor,
    opening: CachedStructureKind,
    closing: CachedStructureKind,
    missing: ErrorCode,
) -> BasicResult<Cursor> {
    let mut depth = 0;
    for (cmd_idx, command) in commands.iter().enumerate().skip(cursor.cmd_idx + 1) {
        match classify_cached_structure(command.as_ref()) {
            Some(kind) if kind == opening => depth += 1,
            Some(kind) if kind == closing => {
                if depth == 0 {
                    return Ok(Cursor {
                        line_idx: 0,
                        cmd_idx: cmd_idx + 1,
                    });
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    Err(BasicError::new(missing))
}

fn classify_cached_structure(command: &CachedCommand) -> Option<CachedStructureKind> {
    match command {
        CachedCommand::BlockIf(_) => Some(CachedStructureKind::IfStart),
        CachedCommand::BlockElseIf(_) => Some(CachedStructureKind::ElseIf),
        CachedCommand::Else => Some(CachedStructureKind::Else),
        CachedCommand::EndIf => Some(CachedStructureKind::EndIf),
        CachedCommand::For(_) => Some(CachedStructureKind::For),
        CachedCommand::Next(_) => Some(CachedStructureKind::Next),
        CachedCommand::While(_) => Some(CachedStructureKind::While),
        CachedCommand::Wend => Some(CachedStructureKind::Wend),
        CachedCommand::Raw(source) => {
            if is_multiline_if_start(source) {
                return Some(CachedStructureKind::IfStart);
            }
            if let Some(branch) = classify_if_branch_command(source) {
                return Some(match branch {
                    IfBranchKind::ElseIf => CachedStructureKind::ElseIf,
                    IfBranchKind::Else => CachedStructureKind::Else,
                    IfBranchKind::EndIf => CachedStructureKind::EndIf,
                });
            }
            match source
                .trim_start()
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_uppercase()
                .as_str()
            {
                "FOR" => Some(CachedStructureKind::For),
                "NEXT" => Some(CachedStructureKind::Next),
                "WHILE" => Some(CachedStructureKind::While),
                "WEND" => Some(CachedStructureKind::Wend),
                _ => None,
            }
        }
        _ => None,
    }
}

fn is_multiline_if_start(command: &str) -> bool {
    let trimmed = command.trim();
    let upper = trimmed.to_ascii_uppercase();
    if !upper.starts_with("IF ") {
        return false;
    }
    let Some((_pos, then_end)) = find_then_keyword(&upper) else {
        return false;
    };
    trimmed[then_end..].trim().is_empty()
}

fn split_if_condition_and_rest<'a>(command: &'a str, upper: &str) -> Option<(&'a str, &'a str)> {
    if let Some((then_pos, then_end)) = find_then_keyword(upper) {
        return Some((command[2..then_pos].trim(), command[then_end..].trim()));
    }
    let goto_pos = find_keyword_after_if(upper, " GOTO ")?;
    Some((command[2..goto_pos].trim(), command[goto_pos + 1..].trim()))
}

fn compile_block_elseif(command: &str) -> BasicResult<CompiledNumberExpr> {
    let trimmed = command.trim();
    let upper = trimmed.to_ascii_uppercase();
    if !upper.starts_with("ELSEIF ") {
        return Err(BasicError::new(ErrorCode::Syntax));
    }
    let Some((then_pos, then_end)) = find_then_keyword(&upper) else {
        return Err(BasicError::new(ErrorCode::Syntax));
    };
    if !trimmed[then_end..].trim().is_empty() {
        return Err(BasicError::new(ErrorCode::Syntax));
    }
    compile_number_expression(trimmed[6..then_pos].trim())
}

fn find_then_keyword(upper: &str) -> Option<(usize, usize)> {
    let mut depth = 0i32;
    let mut in_string = false;
    for (idx, ch) in upper.char_indices().skip(2) {
        if ch == '"' {
            in_string = !in_string;
            continue;
        }
        if in_string {
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 && upper[idx..].starts_with(" THEN") => {
                let end = idx + 5;
                if upper[end..]
                    .chars()
                    .next()
                    .is_none_or(|ch| ch.is_whitespace() || ch == ':')
                {
                    return Some((idx, end));
                }
            }
            _ => {}
        }
    }
    None
}

fn find_keyword_after_if(upper: &str, keyword: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_string = false;
    for (idx, ch) in upper.char_indices().skip(2) {
        if ch == '"' {
            in_string = !in_string;
            continue;
        }
        if in_string {
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 && upper[idx..].starts_with(keyword) => return Some(idx),
            _ => {}
        }
    }
    None
}

fn find_assignment_equal(source: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_string = false;
    let chars: Vec<(usize, char)> = source.char_indices().collect();
    for (i, ch) in chars.iter().copied() {
        if ch == '"' {
            in_string = !in_string;
            continue;
        }
        if in_string {
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            '=' if depth == 0 => {
                let prev = source[..i].chars().rev().find(|c| !c.is_whitespace());
                let next = source[i + 1..].chars().find(|c| !c.is_whitespace());
                if !matches!(prev, Some('<' | '>')) && !matches!(next, Some('=' | '<' | '>')) {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn contains_double_equal_top_level(source: &str) -> bool {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut previous_equal = false;
    for ch in source.chars() {
        if ch == '"' {
            in_string = !in_string;
            previous_equal = false;
            continue;
        }
        if in_string {
            continue;
        }
        match ch {
            '(' => {
                depth += 1;
                previous_equal = false;
            }
            ')' => {
                depth -= 1;
                previous_equal = false;
            }
            '=' if depth == 0 => {
                if previous_equal {
                    return true;
                }
                previous_equal = true;
            }
            ch if ch.is_whitespace() => {}
            _ => previous_equal = false,
        }
    }
    false
}

fn split_assignment_targets_and_rhs(source: &str) -> Option<(Vec<&str>, &str)> {
    let mut targets = Vec::new();
    let mut start = 0usize;
    loop {
        let eq = find_assignment_equal_from(source, start)?;
        let candidate = source[start..eq].trim();
        if !is_assignment_target(candidate) {
            if targets.is_empty() {
                return None;
            }
            return Some((targets, source[start..].trim()));
        }
        targets.push(candidate);
        start = eq + 1;
        if find_assignment_equal_from(source, start).is_none() {
            return Some((targets, source[start..].trim()));
        }
    }
}

fn compile_for_statement(source: &str) -> BasicResult<CompiledFor> {
    let upper = source.to_ascii_uppercase();
    let Some(eq) = source.find('=') else {
        return Err(BasicError::new(ErrorCode::Syntax));
    };
    let var = source[..eq].trim().to_ascii_uppercase();
    if !is_basic_identifier(&var) {
        return Err(BasicError::new(ErrorCode::InvalidArgument));
    }
    if var.ends_with('$') {
        return Err(BasicError::new(ErrorCode::TypeMismatch));
    }
    let Some(to_pos) = upper[eq + 1..].find(" TO ") else {
        return Err(BasicError::new(ErrorCode::Syntax));
    };
    let to_pos = eq + 1 + to_pos;
    let start_expr = source[eq + 1..to_pos].trim();
    let after_to = source[to_pos + 4..].trim();
    let after_to_upper = after_to.to_ascii_uppercase();
    let (end_expr, step_expr) = if let Some(step_pos) = after_to_upper.find(" STEP ") {
        (&after_to[..step_pos], Some(after_to[step_pos + 6..].trim()))
    } else {
        (after_to, None)
    };
    Ok(CompiledFor {
        var: Rc::<str>::from(var),
        var_slot: CachedNumericSlot::default(),
        start: compile_number_expression(start_expr)?,
        end: compile_number_expression(end_expr.trim())?,
        step: step_expr.map(compile_number_expression).transpose()?,
    })
}

fn compile_mid_assignment_statement(source: &str) -> BasicResult<CompiledMidAssignment> {
    let pos = find_assignment_equal(source).ok_or_else(|| BasicError::new(ErrorCode::Syntax))?;
    let lhs = source[..pos].trim();
    let rhs = source[pos + 1..].trim();
    let lhs_upper = lhs.to_ascii_uppercase();
    if !lhs_upper.starts_with("MID$(") || !lhs.ends_with(')') {
        return Err(BasicError::new(ErrorCode::Syntax));
    }
    let args = split_arguments(&lhs[5..lhs.len() - 1]);
    if args.len() < 2 || args.len() > 3 {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    let target = simple_string_variable_name(args[0].trim())
        .ok_or_else(|| BasicError::new(ErrorCode::Syntax))?;
    let start = compile_expression(args[1].trim())?;
    let count = args
        .get(2)
        .map(|arg| compile_expression(arg.trim()))
        .transpose()?;
    let rhs = compile_expression(rhs)?;
    let first_variable_char = matches!(&count, Some(Expr::Number(n)) if *n == 1.0)
        && matches!(&rhs, Expr::Var(name) if name.ends_with('$')
            && !name.starts_with("FN")
            && !is_zero_arg_function(name)
            && !is_reserved_uppercase_identifier_name(name));
    Ok(CompiledMidAssignment {
        target: target.into_owned(),
        start,
        count,
        rhs,
        first_variable_char,
    })
}

fn compile_call_statement(source: &str) -> BasicResult<CompiledCall> {
    let (name, args) = parse_call_statement(source)?;
    let args = args
        .into_iter()
        .map(|source| {
            let trimmed = source.trim();
            let expr = compile_expression(trimmed)?;
            let fast_numeric = compile_fast_number_expr(&expr, true);
            let array_candidate = match &expr {
                Expr::Var(name) => Some(Rc::<str>::from(name.as_str())),
                _ => None,
            };
            Ok(CompiledSubCallArgument {
                array_candidate,
                expr,
                fast_numeric,
            })
        })
        .collect::<BasicResult<Vec<_>>>()?
        .into_boxed_slice();
    Ok(CompiledCall {
        name: Rc::<str>::from(name.as_str()),
        args,
        target: RefCell::new(None),
    })
}

fn compile_color_expression(source: &str) -> BasicResult<CompiledColorExpr> {
    let expr = compile_expression(source)?;
    let is_numeric = expr.is_statically_numeric();
    let lut = is_numeric
        .then(|| color_lut::CompiledColorLutExpr::compile(&expr))
        .flatten();
    let fast_numeric = (is_numeric && lut.is_none())
        .then(|| compile_fast_number_expr(&expr, true))
        .flatten();
    Ok(CompiledColorExpr {
        expr,
        fast_numeric,
        lut,
        is_numeric,
    })
}

fn compile_color_arguments(source: &str) -> BasicResult<CompiledColorArguments> {
    let args = split_arguments(source);
    match args.as_slice() {
        [color] if !color.trim().is_empty() => Ok(CompiledColorArguments::Single(
            compile_color_expression(color.trim())?,
        )),
        [red, green, blue]
            if !red.trim().is_empty() && !green.trim().is_empty() && !blue.trim().is_empty() =>
        {
            Ok(CompiledColorArguments::Rgb(Box::new([
                compile_number_expression(red.trim())?,
                compile_number_expression(green.trim())?,
                compile_number_expression(blue.trim())?,
            ])))
        }
        _ => Err(BasicError::new(ErrorCode::ArgumentMismatch)),
    }
}

fn compile_plot_statement(source: &str, relative: bool) -> BasicResult<CompiledPlot> {
    let args = split_arguments(source);
    if !(2..=3).contains(&args.len()) || args.iter().any(|arg| arg.trim().is_empty()) {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    Ok(CompiledPlot {
        x: compile_number_expression(args[0].trim())?,
        y: compile_number_expression(args[1].trim())?,
        color: args
            .get(2)
            .map(|arg| compile_color_expression(arg.trim()))
            .transpose()?,
        relative,
    })
}

fn compile_move_statement(source: &str, relative: bool) -> BasicResult<CompiledMove> {
    let args = split_arguments(source);
    if args.len() != 2 || args.iter().any(|arg| arg.trim().is_empty()) {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    Ok(CompiledMove {
        x: compile_number_expression(args[0].trim())?,
        y: compile_number_expression(args[1].trim())?,
        relative,
    })
}

fn compile_draw_statement(source: &str, relative: bool) -> BasicResult<CompiledDraw> {
    let args = split_arguments(source);
    if args.iter().any(|arg| arg.trim().is_empty()) {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    match (relative, args.len()) {
        (_, 2 | 3) => Ok(CompiledDraw::To {
            x: compile_number_expression(args[0].trim())?,
            y: compile_number_expression(args[1].trim())?,
            color: args
                .get(2)
                .map(|arg| compile_color_expression(arg.trim()))
                .transpose()?,
            relative,
        }),
        (false, 4 | 5) => Ok(CompiledDraw::Between {
            x1: compile_number_expression(args[0].trim())?,
            y1: compile_number_expression(args[1].trim())?,
            x2: compile_number_expression(args[2].trim())?,
            y2: compile_number_expression(args[3].trim())?,
            color: args
                .get(4)
                .map(|arg| compile_color_expression(arg.trim()))
                .transpose()?,
        }),
        _ => Err(BasicError::new(ErrorCode::ArgumentMismatch)),
    }
}

fn compile_rect_statement(source: &str, filled: bool) -> BasicResult<CompiledRect> {
    let (source, alpha) = compile_alpha_clause(source)?;
    if !filled && alpha.is_some() {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    let args = split_arguments(source);
    if !(4..=5).contains(&args.len()) || args.iter().any(|arg| arg.trim().is_empty()) {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    Ok(CompiledRect {
        x1: compile_number_expression(args[0].trim())?,
        y1: compile_number_expression(args[1].trim())?,
        x2: compile_number_expression(args[2].trim())?,
        y2: compile_number_expression(args[3].trim())?,
        color: args
            .get(4)
            .map(|arg| compile_color_expression(arg.trim()))
            .transpose()?,
        filled,
        alpha,
    })
}

fn compile_fast_number_expr(expr: &Expr, allow_arrays: bool) -> Option<FastNumberExpr> {
    compile_fast_number_expr_tree(expr, allow_arrays)
}

fn compile_fast_number_expr_tree(expr: &Expr, allow_arrays: bool) -> Option<FastNumberExpr> {
    match expr {
        Expr::Number(value) => Some(FastNumberExpr::Number(*value)),
        Expr::Var(name) => {
            if is_pi_constant_name(name) {
                Some(FastNumberExpr::Number(std::f64::consts::PI))
            } else if name == "INF" {
                Some(FastNumberExpr::Number(f64::INFINITY))
            } else if let Some(function) = compile_fast_zero_arg_function(name) {
                Some(FastNumberExpr::Function0(function))
            } else if !name.ends_with('$') && !name.starts_with("FN") && !is_zero_arg_function(name)
            {
                Some(FastNumberExpr::Var {
                    name: name.clone(),
                    slot: CachedNumericSlot::default(),
                })
            } else {
                None
            }
        }
        Expr::ArrayOrCall { name, args, .. } if args.is_empty() => {
            if is_pi_constant_name(name) {
                Some(FastNumberExpr::Number(std::f64::consts::PI))
            } else {
                compile_fast_zero_arg_function(name).map(FastNumberExpr::Function0)
            }
        }
        Expr::ArrayOrCall { name, args, kind }
            if allow_arrays && !name.ends_with('$') && *kind == ArrayOrCallKind::Array =>
        {
            match args.as_slice() {
                [index] => Some(FastNumberExpr::Array1 {
                    name: name.clone(),
                    slot: CachedArraySlot::default(),
                    index: Box::new(compile_fast_index_expr(index, allow_arrays)?),
                }),
                [index0, index1] => Some(FastNumberExpr::Array2 {
                    name: name.clone(),
                    slot: CachedArraySlot::default(),
                    index0: Box::new(compile_fast_index_expr(index0, allow_arrays)?),
                    index1: Box::new(compile_fast_index_expr(index1, allow_arrays)?),
                }),
                args if (3..=MAX_FAST_ARRAY_RANK).contains(&args.len()) => {
                    let indexes = args
                        .iter()
                        .map(|arg| compile_fast_index_expr(arg, allow_arrays))
                        .collect::<Option<Vec<_>>>()?;
                    Some(FastNumberExpr::ArrayN {
                        name: name.as_str().into(),
                        slot: CachedArraySlot::default(),
                        indexes: indexes.into_boxed_slice(),
                    })
                }
                _ => None,
            }
        }
        Expr::ArrayOrCall { name, args, .. }
            if !args.is_empty() && matches!(name.as_str(), "MIN" | "MAX") =>
        {
            let args = args
                .iter()
                .map(|arg| compile_fast_number_expr_tree(arg, allow_arrays))
                .collect::<Option<Vec<_>>>()?;
            if name == "MIN" {
                Some(FastNumberExpr::Min(args))
            } else {
                Some(FastNumberExpr::Max(args))
            }
        }
        Expr::ArrayOrCall { name, args, .. } if args.len() == 1 => {
            let function = FastNumberFunction::from_name(name)?;
            Some(fused_leaves::function(
                function,
                compile_fast_number_expr_tree(&args[0], allow_arrays)?,
            ))
        }
        Expr::Unary { op, expr } => Some(fused_leaves::unary(
            *op,
            compile_fast_number_expr_tree(expr, allow_arrays)?,
        )),
        Expr::Binary { op, left, right } => {
            let left = compile_fast_number_expr_tree(left, allow_arrays)?;
            let right = compile_fast_number_expr_tree(right, allow_arrays)?;
            Some(fused_leaves::binary(*op, left, right))
        }
        _ => None,
    }
}

#[cfg(test)]
fn compile_fast_number_expr_unfused(expr: &Expr, allow_arrays: bool) -> Option<FastNumberExpr> {
    match expr {
        Expr::Number(value) => Some(FastNumberExpr::Number(*value)),
        Expr::Var(name) => {
            if is_pi_constant_name(name) {
                Some(FastNumberExpr::Number(std::f64::consts::PI))
            } else if name == "INF" {
                Some(FastNumberExpr::Number(f64::INFINITY))
            } else if let Some(function) = compile_fast_zero_arg_function(name) {
                Some(FastNumberExpr::Function0(function))
            } else if !name.ends_with('$') && !name.starts_with("FN") && !is_zero_arg_function(name)
            {
                Some(FastNumberExpr::Var {
                    name: name.clone(),
                    slot: CachedNumericSlot::default(),
                })
            } else {
                None
            }
        }
        Expr::ArrayOrCall { name, args, .. } if args.is_empty() => {
            if is_pi_constant_name(name) {
                Some(FastNumberExpr::Number(std::f64::consts::PI))
            } else {
                compile_fast_zero_arg_function(name).map(FastNumberExpr::Function0)
            }
        }
        Expr::ArrayOrCall { name, args, kind }
            if allow_arrays && !name.ends_with('$') && *kind == ArrayOrCallKind::Array =>
        {
            match args.as_slice() {
                [index] => Some(FastNumberExpr::Array1 {
                    name: name.clone(),
                    slot: CachedArraySlot::default(),
                    index: Box::new(compile_fast_index_expr(index, allow_arrays)?),
                }),
                [index0, index1] => Some(FastNumberExpr::Array2 {
                    name: name.clone(),
                    slot: CachedArraySlot::default(),
                    index0: Box::new(compile_fast_index_expr(index0, allow_arrays)?),
                    index1: Box::new(compile_fast_index_expr(index1, allow_arrays)?),
                }),
                _ => None,
            }
        }
        Expr::ArrayOrCall { name, args, .. }
            if !args.is_empty() && matches!(name.as_str(), "MIN" | "MAX") =>
        {
            let args = args
                .iter()
                .map(|arg| compile_fast_number_expr_unfused(arg, allow_arrays))
                .collect::<Option<Vec<_>>>()?;
            if name == "MIN" {
                Some(FastNumberExpr::Min(args))
            } else {
                Some(FastNumberExpr::Max(args))
            }
        }
        Expr::ArrayOrCall { name, args, .. } if args.len() == 1 => {
            let function = FastNumberFunction::from_name(name)?;
            Some(FastNumberExpr::Function1 {
                function,
                arg: Box::new(compile_fast_number_expr_unfused(&args[0], allow_arrays)?),
            })
        }
        Expr::Unary { op, expr } => Some(FastNumberExpr::Unary {
            op: *op,
            expr: Box::new(compile_fast_number_expr_unfused(expr, allow_arrays)?),
        }),
        Expr::Binary { op, left, right } => {
            let left = compile_fast_number_expr_unfused(left, allow_arrays)?;
            let right = compile_fast_number_expr_unfused(right, allow_arrays)?;
            Some(match (left, right) {
                (FastNumberExpr::Number(constant), expr) => FastNumberExpr::BinaryConst {
                    op: *op,
                    expr: Box::new(expr),
                    constant,
                    constant_left: true,
                },
                (expr, FastNumberExpr::Number(constant)) => FastNumberExpr::BinaryConst {
                    op: *op,
                    expr: Box::new(expr),
                    constant,
                    constant_left: false,
                },
                (left, right) => FastNumberExpr::Binary {
                    op: *op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
            })
        }
        _ => None,
    }
}

fn compile_fast_index_expr(expr: &Expr, allow_arrays: bool) -> Option<FastIndexExpr> {
    let fast = compile_fast_number_expr(expr, allow_arrays)?;
    #[cfg(not(windows))]
    return Some(fast);

    #[cfg(windows)]
    {
        let operation = |op: BinaryOp| match op {
            BinaryOp::Add => Some(FastIndexOperation::Add),
            BinaryOp::Sub => Some(FastIndexOperation::Sub),
            _ => None,
        };
        let index = match fast {
            FastNumberExpr::BinaryLeaves(node) => node.into_index(),
            FastNumberExpr::BinaryConstVariable(node) => node.into_index(),
            FastNumberExpr::Number(value) => FastIndexExpr::Number(value),
            FastNumberExpr::Var { name, slot } => FastIndexExpr::Var { name, slot },
            FastNumberExpr::BinaryConst {
                op,
                expr,
                constant,
                constant_left,
            } => match (operation(op), *expr) {
                (Some(op), FastNumberExpr::Var { name, slot }) => FastIndexExpr::Offset {
                    name,
                    slot,
                    op,
                    constant,
                    constant_left,
                },
                (_, expr) => FastIndexExpr::General(FastNumberExpr::BinaryConst {
                    op,
                    expr: Box::new(expr),
                    constant,
                    constant_left,
                }),
            },
            FastNumberExpr::Binary { op, left, right } => match (operation(op), *left, *right) {
                (
                    Some(op),
                    FastNumberExpr::Var {
                        name: left_name,
                        slot: left_slot,
                    },
                    FastNumberExpr::Var {
                        name: right_name,
                        slot: right_slot,
                    },
                ) => FastIndexExpr::Variables {
                    left_name,
                    left_slot,
                    right_name,
                    right_slot,
                    op,
                },
                (_, left, right) => FastIndexExpr::General(FastNumberExpr::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                }),
            },
            expr => FastIndexExpr::General(expr),
        };
        Some(index)
    }
}

fn compile_fast_zero_arg_function(name: &str) -> Option<FastZeroArgFunction> {
    Some(match name {
        "RND" => FastZeroArgFunction::Rnd,
        "TIME" => FastZeroArgFunction::Time,
        "ERR" => FastZeroArgFunction::Err,
        "ERL" => FastZeroArgFunction::Erl,
        "WIDTH" => FastZeroArgFunction::Width,
        "HEIGHT" => FastZeroArgFunction::Height,
        "XMIN" => FastZeroArgFunction::Xmin,
        "XMAX" => FastZeroArgFunction::Xmax,
        "YMIN" => FastZeroArgFunction::Ymin,
        "YMAX" => FastZeroArgFunction::Ymax,
        "BORDER" => FastZeroArgFunction::Border,
        "XPOS" => FastZeroArgFunction::Xpos,
        "YPOS" => FastZeroArgFunction::Ypos,
        "HPOS" => FastZeroArgFunction::Hpos,
        "VPOS" => FastZeroArgFunction::Vpos,
        _ => return None,
    })
}

fn compile_number_expression(source: &str) -> BasicResult<CompiledNumberExpr> {
    let expr = compile_expression(source)?;
    let fast = compile_fast_number_expr(&expr, true);
    Ok(CompiledNumberExpr { expr, fast })
}

fn compile_triangle_command(source: &str, filled: bool) -> BasicResult<CachedCommand> {
    let (source, alpha) = compile_alpha_clause(source)?;
    let args = split_arguments(source);
    if filled && matches!(args.len(), 10 | 11) {
        let compiled = CompiledFlatTriangle::compile(&args, alpha.is_some())?;
        return Ok(CachedCommand::FlatTriangle(Rc::new(compiled)));
    }
    let compiled = compile_triangle_statement(&args, filled, alpha)?;
    Ok(CachedCommand::Triangle(Rc::new(compiled)))
}

fn compile_triangle_statement(
    args: &[String],
    filled: bool,
    alpha: Option<CompiledNumberExpr>,
) -> BasicResult<CompiledTriangle> {
    if !filled && alpha.is_some() {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    if !(6..=7).contains(&args.len()) || args.iter().any(|arg| arg.trim().is_empty()) {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    Ok(CompiledTriangle {
        x0: compile_number_expression(args[0].trim())?,
        y0: compile_number_expression(args[1].trim())?,
        x1: compile_number_expression(args[2].trim())?,
        y1: compile_number_expression(args[3].trim())?,
        x2: compile_number_expression(args[4].trim())?,
        y2: compile_number_expression(args[5].trim())?,
        color: args
            .get(6)
            .map(|arg| compile_color_expression(arg.trim()))
            .transpose()?,
        filled,
        alpha,
    })
}

fn compile_circle_statement(
    source: &str,
    relative: bool,
    filled: bool,
) -> BasicResult<CompiledCircle> {
    let (source, alpha) = compile_alpha_clause(source)?;
    if !filled && alpha.is_some() {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    let args = split_arguments(source);
    if !(3..=7).contains(&args.len()) || args.iter().any(|arg| arg.trim().is_empty()) {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    let (start, end, aspect) = if args.len() == 5 {
        (None, None, Some(compile_number_expression(args[4].trim())?))
    } else {
        (
            args.get(4)
                .map(|arg| compile_number_expression(arg.trim()))
                .transpose()?,
            args.get(5)
                .map(|arg| compile_number_expression(arg.trim()))
                .transpose()?,
            args.get(6)
                .map(|arg| compile_number_expression(arg.trim()))
                .transpose()?,
        )
    };
    Ok(CompiledCircle {
        x: compile_number_expression(args[0].trim())?,
        y: compile_number_expression(args[1].trim())?,
        radius: compile_number_expression(args[2].trim())?,
        color: args
            .get(3)
            .map(|arg| compile_color_expression(arg.trim()))
            .transpose()?,
        start,
        end,
        aspect,
        relative,
        filled,
        alpha,
    })
}

fn compile_fill_statement(source: &str) -> BasicResult<CompiledFill> {
    if source.trim().is_empty() {
        return Ok(CompiledFill::Current { color: None });
    }
    let args = split_arguments(source);
    if args.iter().any(|arg| arg.trim().is_empty()) {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    match args.as_slice() {
        [] => Ok(CompiledFill::Current { color: None }),
        [color] => Ok(CompiledFill::Current {
            color: Some(compile_color_expression(color.trim())?),
        }),
        [x, y] => Ok(CompiledFill::Position {
            x: compile_number_expression(x.trim())?,
            y: compile_number_expression(y.trim())?,
            color: None,
        }),
        [x, y, color] => Ok(CompiledFill::Position {
            x: compile_number_expression(x.trim())?,
            y: compile_number_expression(y.trim())?,
            color: Some(compile_color_expression(color.trim())?),
        }),
        _ => Err(BasicError::new(ErrorCode::ArgumentMismatch)),
    }
}

fn compile_texture_source(source: &str) -> BasicResult<CompiledTextureSource> {
    let expr = compile_expression(source.trim())?;
    let var_name = crate::expr::direct_string_variable_name(&expr).map(str::to_owned);
    Ok(CompiledTextureSource { expr, var_name })
}

fn compile_textured_rect_statement(source: &str) -> BasicResult<CompiledTexturedRect> {
    let (source, alpha) = compile_alpha_clause(source)?;
    let args = split_arguments(source);
    if !matches!(args.len(), 5 | 6 | 9 | 10) || args.iter().any(|arg| arg.trim().is_empty()) {
        return Err(BasicError::new(ErrorCode::ArgumentMismatch));
    }
    let uv = if args.len() >= 9 {
        Some((
            compile_number_expression(args[5].trim())?,
            compile_number_expression(args[6].trim())?,
            compile_number_expression(args[7].trim())?,
            compile_number_expression(args[8].trim())?,
        ))
    } else {
        None
    };
    Ok(CompiledTexturedRect {
        texture: compile_texture_source(&args[0])?,
        x0: compile_number_expression(args[1].trim())?,
        y0: compile_number_expression(args[2].trim())?,
        x1: compile_number_expression(args[3].trim())?,
        y1: compile_number_expression(args[4].trim())?,
        uv,
        transparent: if matches!(args.len(), 6 | 10) {
            Some(compile_color_expression(args.last().unwrap().trim())?)
        } else {
            None
        },
        alpha,
    })
}

fn compiled_string_char_assignment(
    compiled: &CompiledAssignment,
) -> Option<(String, String, Expr)> {
    if compiled.targets.len() != 1 || !compiled.rhs_is_string {
        return None;
    }
    let CompiledLValue::Scalar {
        name: target,
        is_string: true,
        ..
    } = &compiled.targets[0]
    else {
        return None;
    };
    let Expr::ArrayOrCall { name, args, .. } = &compiled.rhs else {
        return None;
    };
    if !name.eq_ignore_ascii_case("MID$") || args.len() != 3 {
        return None;
    }
    let source = expr_simple_string_variable_name(&args[0])?;
    let Expr::Number(count) = &args[2] else {
        return None;
    };
    if *count != 1.0 {
        return None;
    }
    Some((target.clone(), source, args[1].clone()))
}

fn expr_simple_string_variable_name(expr: &Expr) -> Option<String> {
    let Expr::Var(name) = expr else {
        return None;
    };
    simple_string_variable_name(name).map(Cow::into_owned)
}

fn compile_assignment_statement(source: &str) -> BasicResult<CompiledAssignment> {
    let (targets, rhs) = if let Some((targets, rhs)) = split_assignment_targets_and_rhs(source) {
        (targets, rhs)
    } else {
        let pos =
            find_assignment_equal(source).ok_or_else(|| BasicError::new(ErrorCode::Syntax))?;
        (vec![source[..pos].trim()], source[pos + 1..].trim())
    };
    if targets
        .iter()
        .any(|target| assignment_target_is_reserved_function(target))
    {
        return Err(BasicError::new(ErrorCode::Syntax));
    }
    let rhs_is_string = targets
        .iter()
        .any(|target| assignment_target_is_string(target));
    let compiled_targets = targets
        .into_iter()
        .map(|target| compile_assignment_lvalue(target, ErrorCode::Syntax))
        .collect::<BasicResult<Vec<_>>>()?;
    let rhs = compile_expression(rhs)?;
    let fast_numeric_rhs = compile_fast_assignment_rhs(&compiled_targets, rhs_is_string, &rhs);
    Ok(CompiledAssignment {
        targets: compiled_targets,
        rhs,
        rhs_is_string,
        fast_numeric_rhs,
    })
}

fn compile_cached_numeric_assignment(
    fallback: Rc<CompiledAssignment>,
) -> Option<CompiledNumericAssignment> {
    if fallback.rhs_is_string || fallback.targets.len() != 1 {
        return None;
    }
    let fast_rhs = fallback.fast_numeric_rhs.as_ref()?.clone();
    match &fallback.targets[0] {
        CompiledLValue::Scalar {
            name: target_name,
            is_string: false,
            numeric_slot,
        } => {
            let rhs = compile_fast_numeric_self_update(target_name, &fallback.rhs)
                .map(FastNumericScalarRhs::SelfUpdate)
                .unwrap_or(FastNumericScalarRhs::Expr(fast_rhs));
            let target = target_name.clone();
            let target_slot = numeric_slot.clone();
            Some(CompiledNumericAssignment::Scalar {
                target,
                target_slot,
                rhs,
                fallback,
            })
        }
        CompiledLValue::Array {
            name: target_name,
            indexes,
            is_string: false,
            array_slot,
        } => {
            let target = target_name.clone();
            let indexes = indexes.clone();
            let array_slot = array_slot.clone();
            let pure_rhs = array_expr::CompiledArrayExpr::compile(&fallback.rhs);
            Some(CompiledNumericAssignment::Array {
                target,
                indexes,
                array_slot,
                rhs: fast_rhs,
                pure_rhs,
                fallback,
            })
        }
        _ => None,
    }
}

fn compile_fast_numeric_self_update(
    target_name: &str,
    rhs: &Expr,
) -> Option<FastNumericScalarUpdate> {
    let Expr::Binary { op, left, right } = rhs else {
        return None;
    };
    let Expr::Var(left_name) = left.as_ref() else {
        return None;
    };
    if left_name != target_name {
        return None;
    }
    let FastNumberExpr::Var {
        name: fast_left_name,
        ..
    } = compile_fast_number_expr(left, true)?
    else {
        return None;
    };
    if fast_left_name.as_str() != target_name {
        return None;
    }
    let right = compile_fast_number_expr(right, true)?;
    Some(match right {
        FastNumberExpr::Number(right) => FastNumericScalarUpdate::Constant { op: *op, right },
        right => FastNumericScalarUpdate::Expr {
            op: *op,
            right: Box::new(right),
        },
    })
}

fn compile_fast_assignment_rhs(
    targets: &[CompiledLValue],
    rhs_is_string: bool,
    rhs: &Expr,
) -> Option<FastNumberExpr> {
    if rhs_is_string || targets.len() != 1 {
        return None;
    }
    match &targets[0] {
        CompiledLValue::Scalar {
            is_string: false, ..
        }
        | CompiledLValue::Array {
            is_string: false, ..
        } => {}
        _ => return None,
    }
    compile_fast_number_expr(rhs, true)
}

fn compile_read_targets(source: &str) -> BasicResult<Vec<String>> {
    fn validate_variable(target: &str) -> BasicResult<()> {
        if !is_assignment_target(target) {
            return Err(BasicError::new(ErrorCode::Syntax));
        }
        compile_assignment_lvalue(target, ErrorCode::Syntax).map(|_| ())
    }

    let targets = split_arguments(source);
    for target in &targets {
        // READ has historically supported substring assignments through MID$.
        let target = target.trim();
        if target
            .get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("MID$("))
        {
            let body = target[5..]
                .strip_suffix(')')
                .ok_or_else(|| BasicError::new(ErrorCode::Syntax))?;
            let args = split_arguments(body);
            if !(2..=3).contains(&args.len()) {
                return Err(BasicError::new(ErrorCode::ArgumentMismatch));
            }
            validate_variable(&args[0])?;
            for arg in &args[1..] {
                compile_expression(arg)?;
            }
        } else {
            validate_variable(target)?;
        }
    }
    Ok(targets)
}

fn compile_assignment_lvalue(
    source: &str,
    invalid_name_error: ErrorCode,
) -> BasicResult<CompiledLValue> {
    let lhs = source.trim().to_ascii_uppercase();
    if lhs.starts_with("MID$(") {
        return Err(BasicError::new(ErrorCode::Syntax));
    }
    if let Some(open) = lhs.find('(') {
        let close = lhs
            .rfind(')')
            .ok_or_else(|| BasicError::new(ErrorCode::Syntax))?;
        if close != lhs.len() - 1 {
            return Err(BasicError::new(ErrorCode::Syntax));
        }
        let name = lhs[..open].trim().to_string();
        if is_reserved_identifier_name(&name) {
            return Err(BasicError::new(ErrorCode::Undefined));
        }
        if !is_basic_identifier(&name) {
            return Err(BasicError::new(invalid_name_error));
        }
        let indexes = split_arguments(&lhs[open + 1..close])
            .into_iter()
            .map(|arg| compile_number_expression(&arg))
            .collect::<BasicResult<Vec<_>>>()?;
        return Ok(CompiledLValue::Array {
            is_string: name.ends_with('$'),
            name,
            indexes,
            array_slot: CachedArraySlot::default(),
        });
    }
    if is_reserved_identifier_name(&lhs) {
        return Err(BasicError::new(ErrorCode::Undefined));
    }
    if !is_basic_identifier(&lhs) {
        return Err(BasicError::new(invalid_name_error));
    }
    Ok(CompiledLValue::Scalar {
        is_string: lhs.ends_with('$'),
        name: lhs,
        numeric_slot: CachedNumericSlot::default(),
    })
}

fn find_assignment_equal_from(source: &str, start_offset: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_string = false;
    for (i, ch) in source[start_offset..].char_indices() {
        let i = start_offset + i;
        if ch == '"' {
            in_string = !in_string;
            continue;
        }
        if in_string {
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            '=' if depth == 0 => {
                let prev = source[..i].chars().rev().find(|c| !c.is_whitespace());
                let next = source[i + 1..].chars().find(|c| !c.is_whitespace());
                if !matches!(prev, Some('<' | '>')) && !matches!(next, Some('=' | '<' | '>')) {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn is_assignment_target(source: &str) -> bool {
    let trimmed = source.trim();
    if let Some(open) = trimmed.find('(') {
        if !trimmed.ends_with(')') {
            return false;
        }
        return is_basic_identifier(trimmed[..open].trim());
    }
    is_basic_identifier(trimmed)
}

fn split_mat_print_items(source: &str) -> (Vec<(&str, Option<char>)>, bool) {
    let mut out = Vec::new();
    let mut has_join = false;
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut in_string = false;
    for (i, ch) in source.char_indices() {
        if ch == '"' {
            in_string = !in_string;
            continue;
        }
        if in_string {
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ';' | ',' | '|' if depth == 0 => {
                has_join |= ch == '|';
                out.push((&source[start..i], Some(ch)));
                start = i + ch.len_utf8();
            }
            _ => {}
        }
    }
    if start < source.len() {
        out.push((&source[start..], None));
    }
    (out, has_join)
}

fn starts_terminal_escape(ch: char) -> bool {
    matches!(ch, '\x1b' | '\u{008e}'..='\u{0090}' | '\u{0098}' | '\u{009b}' | '\u{009d}'..='\u{009f}')
}

fn write_colored_print(
    output: &mut impl Write,
    text: &str,
    style: PrintStyle<'_>,
) -> io::Result<()> {
    if !style.has_background {
        return write!(
            output,
            "{}{text}{}",
            style.sequence,
            console::RESET_PRINT_COLOR
        );
    }
    // A terminal can fill newly scrolled rows with its current background.
    // Emit explicit line controls only after restoring the default colors.
    for fragment in text.split_inclusive(['\r', '\n']) {
        let content = fragment.trim_end_matches(['\r', '\n']);
        if !content.is_empty() {
            write!(
                output,
                "{}{}{}",
                style.sequence,
                content,
                console::RESET_PRINT_COLORS
            )?;
        }
        output.write_all(fragment[content.len()..].as_bytes())?;
    }
    Ok(())
}

fn print_using_format_expr(item: &str) -> Result<Option<&str>, ()> {
    let Some(keyword) = item.get(..5) else {
        return Ok(None);
    };
    if !keyword.eq_ignore_ascii_case("USING") {
        return Ok(None);
    }
    let rest = &item[5..];
    match rest.chars().next() {
        None => Err(()),
        Some(ch) if ch.is_whitespace() => {
            let expr = rest.trim();
            if expr.is_empty() {
                Err(())
            } else {
                Ok(Some(expr))
            }
        }
        Some('"') | Some('(') => Err(()),
        _ => Ok(None),
    }
}

fn renumber_line_references(code: &str, mapping: &HashMap<i32, i32>) -> String {
    let mut result = code.to_string();
    for range in crate::labels::renumber_target_ranges(code)
        .into_iter()
        .rev()
    {
        if let Some(old) = parse_line_number_literal(&code[range.clone()]) {
            if let Some(new) = mapping.get(&old) {
                result.replace_range(range, &new.to_string());
            }
        }
    }
    result
}

fn wildcard_matches(pattern: &str, text: &str) -> bool {
    fn inner(pattern: &[u8], text: &[u8]) -> bool {
        if pattern.is_empty() {
            return text.is_empty();
        }
        match pattern[0] {
            b'*' => inner(&pattern[1..], text) || (!text.is_empty() && inner(pattern, &text[1..])),
            b'?' => !text.is_empty() && inner(&pattern[1..], &text[1..]),
            ch => {
                !text.is_empty()
                    && ch.eq_ignore_ascii_case(&text[0])
                    && inner(&pattern[1..], &text[1..])
            }
        }
    }
    inner(pattern.as_bytes(), text.as_bytes())
}

fn split_else(rest: &str) -> (&str, Option<&str>) {
    let mut depth = 0i32;
    let mut if_depth = 0i32;
    let mut in_string = false;
    for (idx, ch) in rest.char_indices() {
        if ch == '"' {
            in_string = !in_string;
            continue;
        }
        if in_string {
            continue;
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            'I' | 'i' if depth == 0 && keyword_at(rest, idx, "IF") => {
                if_depth += 1;
            }
            'E' | 'e' if depth == 0 && keyword_at(rest, idx, "ELSE") => {
                if if_depth > 0 {
                    if_depth -= 1;
                } else {
                    let after_idx = idx + 4;
                    return (&rest[..idx], Some(rest[after_idx..].trim_start()));
                }
            }
            _ => {}
        }
    }
    (rest, None)
}

fn reject_conditional_routine_definitions(command: &str, error: ErrorCode) -> BasicResult<()> {
    let trimmed = command.trim();
    let upper = trimmed.to_ascii_uppercase();
    if !upper.starts_with("IF ") {
        return Ok(());
    }
    let Some((_, rest)) = split_if_condition_and_rest(trimmed, &upper) else {
        return Ok(());
    };
    let (then_part, else_part) = split_else(rest);
    for branch in std::iter::once(then_part).chain(else_part) {
        for nested in split_commands(branch) {
            if first_word_is(&nested, "DEF") {
                return Err(BasicError::new(error));
            }
            reject_conditional_routine_definitions(&nested, error)?;
        }
    }
    Ok(())
}

fn keyword_at(source: &str, idx: usize, keyword: &str) -> bool {
    let Some(tail) = source.get(idx..) else {
        return false;
    };
    if !tail
        .get(..keyword.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(keyword))
    {
        return false;
    }
    let before_ok = idx == 0
        || source[..idx]
            .chars()
            .last()
            .is_some_and(|c| c.is_whitespace() || c == ':');
    let after_idx = idx + keyword.len();
    let after_ok = after_idx >= source.len()
        || source[after_idx..]
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace() || c == ':');
    before_ok && after_ok
}

fn parse_data_items(source: &str) -> Vec<Value> {
    split_top_level(&strip_comment(source), &[','])
        .into_iter()
        .map(|item| {
            let item = item.trim();
            if item.starts_with('"') && item.ends_with('"') && item.len() >= 2 {
                Value::string(item[1..item.len() - 1].to_string())
            } else if item.is_empty() {
                Value::string("")
            } else if let Some(n) = parse_data_number(item) {
                Value::number(n)
            } else if let Ok(n) = item.parse::<f64>() {
                Value::number(n)
            } else {
                Value::string(item.to_string())
            }
        })
        .collect()
}

fn parse_data_number(item: &str) -> Option<f64> {
    let lower = item.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("&h") {
        if !hex.is_empty() && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return i64::from_str_radix(hex, 16).ok().map(|v| v as f64);
        }
    }
    if let Some(bin) = lower.strip_prefix("&x") {
        if !bin.is_empty() && bin.chars().all(|ch| matches!(ch, '0' | '1')) {
            return i64::from_str_radix(bin, 2).ok().map(|v| v as f64);
        }
    }
    None
}

#[cfg(test)]
mod debugger_runtime_tests {
    use super::*;
    use std::cell::RefCell;

    fn debugger_with_breakpoints(
        lines: impl IntoIterator<Item = i32>,
        actions: impl IntoIterator<Item = DebugAction>,
    ) -> Debugger {
        let mut debugger = Debugger::scripted(actions);
        debugger.replace_breakpoints(lines);
        debugger
    }

    fn run_debugged(source: &str, debugger: Debugger) -> Interpreter {
        let mut interpreter = Interpreter::new();
        interpreter.program.load_text(source).unwrap();
        interpreter.set_debugger(debugger);
        assert_eq!(interpreter.run_loaded().unwrap(), RunOutcome::End);
        interpreter
    }

    #[test]
    fn execution_metadata_remains_compact_when_source_locations_are_enabled() {
        assert!(std::mem::size_of::<ExecutionMetadata>() <= 16);
    }

    #[test]
    fn debugger_terminal_hooks_distinguish_silent_work_from_observable_io() {
        let terminal = console::DebugTerminalSession::recording_for_test();
        terminal.resume_action_for_test(DebugAction::StepInto);
        let mut interpreter = Interpreter::new();
        interpreter.set_debugger_with_terminal(
            Debugger::scripted([DebugAction::Abort]),
            Some(terminal.clone()),
        );

        interpreter.assign("A", Value::number(1.0)).unwrap();
        assert!(terminal.alternate_screen_active_for_test());

        interpreter.stream_output = true;
        interpreter.write("X");
        assert!(terminal.primary_screen_restored_for_test());

        terminal.resume_action_for_test(DebugAction::StepInto);
        let _ = interpreter.read_inkey();
        assert!(terminal.primary_screen_restored_for_test());

        terminal.resume_action_for_test(DebugAction::StepInto);
        let _ = interpreter.key_down(133);
        assert!(terminal.primary_screen_restored_for_test());

        terminal.resume_action_for_test(DebugAction::StepInto);
        let mut cursor = Cursor {
            line_idx: 0,
            cmd_idx: 0,
        };
        interpreter.execute_pause("0", &mut cursor).unwrap();
        assert!(terminal.primary_screen_restored_for_test());

        terminal.resume_action_for_test(DebugAction::StepInto);
        let _ = interpreter.clear_debugger();
        assert!(terminal.primary_screen_restored_for_test());
    }

    #[test]
    fn debugger_graphics_preparation_and_buffer_reads_keep_the_debugger_visible() {
        let terminal = console::DebugTerminalSession::recording_for_test();
        terminal.resume_action_for_test(DebugAction::StepInto);
        let mut interpreter = Interpreter::new();
        interpreter.set_debugger_with_terminal(
            Debugger::scripted([DebugAction::Abort]),
            Some(terminal.clone()),
        );
        interpreter.current_line = Some(10);
        let state = interpreter.debugger_state.as_mut().unwrap();
        state.refocus_graphics_on_use = true;
        state.graphics_focus_on_input_only = true;

        // Exercise the shared SCALE/CLG/FRAME preparation hook without a native window.
        interpreter
            .prepare_graphics_window_use_by_current_run()
            .unwrap();
        assert!(terminal.alternate_screen_active_for_test());
        assert!(interpreter.current_run_uses_graphics_window());
        assert!(!interpreter.graphics_drawing_may_focus());
        assert!(
            interpreter
                .debugger_state
                .as_ref()
                .unwrap()
                .refocus_graphics_on_use
        );

        for (name, coordinates) in [
            ("SCREEN$", vec![]),
            ("SPRITE$", vec![0.0, 0.0, 0.0, 0.0]),
            ("TESTCHR$", vec![]),
            ("TESTCHR$", vec![0.0, 0.0]),
            ("TEST", vec![0.0, 0.0]),
        ] {
            let args = coordinates.into_iter().map(Value::number).collect();
            interpreter.call_runtime_function(name, args).unwrap();
            assert!(terminal.alternate_screen_active_for_test(), "{name}");
        }

        // A routine stepped over may not create its window until later. An
        // input check without a window must not discard the pending focus.
        interpreter.refocus_graphics_after_debug_if_needed();
        assert!(interpreter.take_graphics_refocus_after_debug());

        // Real console output must still reveal it after graphics activity.
        interpreter.stream_output = true;
        interpreter.write_line("Graphics inspected");
        assert!(terminal.primary_screen_restored_for_test());
    }

    #[test]
    fn debugger_graphics_focus_policy_follows_step_continue_and_abort_actions() {
        for action in [
            DebugAction::StepInto,
            DebugAction::StepOver,
            DebugAction::StepOut,
            DebugAction::Continue,
            DebugAction::Abort,
        ] {
            let mut interpreter = Interpreter::new();
            interpreter.program.load_text("10 A=1\n20 END").unwrap();
            let mut debugger = Debugger::scripted([action]);
            debugger.request_pause();
            interpreter.set_debugger(debugger);
            interpreter.current_line = Some(10);
            let cursor = Cursor {
                line_idx: 0,
                cmd_idx: 0,
            };
            let control = interpreter
                .debug_before_cached_command(&cursor, 10, None, Some("A=1"))
                .unwrap();
            assert_eq!(
                matches!(control, DebugHookControl::Abort),
                action == DebugAction::Abort
            );
            let stepping = matches!(
                action,
                DebugAction::StepInto | DebugAction::StepOver | DebugAction::StepOut
            );
            assert_eq!(interpreter.graphics_drawing_may_focus(), !stepping);
            assert_eq!(
                interpreter
                    .debugger_state
                    .as_ref()
                    .unwrap()
                    .refocus_graphics_on_use,
                action != DebugAction::Abort
            );

            interpreter
                .prepare_graphics_window_use_by_current_run()
                .unwrap();
            // F5 restores the normal drawing path; steps leave the request for
            // an input operation, even if the graphics window is not open yet.
            assert_eq!(interpreter.take_graphics_refocus_after_debug(), stepping);
        }
    }

    #[test]
    fn debugger_console_reveal_rearms_graphics_input_focus_only_once() {
        let terminal = console::DebugTerminalSession::recording_for_test();
        terminal.resume_action_for_test(DebugAction::StepOver);
        let mut interpreter = Interpreter::new();
        interpreter.set_debugger_with_terminal(Debugger::scripted([]), Some(terminal.clone()));
        interpreter.current_line = Some(10);
        interpreter.graphics_window_used_this_run = true;
        interpreter.stream_output = true;
        let state = interpreter.debugger_state.as_mut().unwrap();
        state.graphics_focus_on_input_only = true;
        state.refocus_graphics_on_use = true;

        // Model an input operation taking the pending request inside an F7/F8
        // step, followed by PRINT returning focus to the output console.
        assert!(interpreter.take_graphics_refocus_after_debug());
        interpreter.write("X");
        assert!(terminal.primary_screen_restored_for_test());
        assert!(interpreter.take_graphics_refocus_after_debug());
        assert!(!interpreter.take_graphics_refocus_after_debug());

        // Already-visible console output neither refocuses nor rearms input.
        interpreter.write("Y");
        assert!(!interpreter.take_graphics_refocus_after_debug());
        assert!(!interpreter.graphics_drawing_may_focus());
    }

    #[test]
    fn debugger_graphics_focus_policy_does_not_leak_into_normal_runs() {
        let mut interpreter = Interpreter::new();
        assert!(interpreter.graphics_drawing_may_focus());
        interpreter.set_debugger(Debugger::scripted([]));
        assert!(interpreter.graphics_drawing_may_focus());

        let state = interpreter.debugger_state.as_mut().unwrap();
        state.graphics_focus_on_input_only = true;
        state.refocus_graphics_on_use = true;
        interpreter.prepare_run().unwrap();
        assert!(interpreter.graphics_drawing_may_focus());
        assert!(!interpreter.take_graphics_refocus_after_debug());

        // Editor breakpoints keep the boxed state alive after DEBUG ends.
        let state = interpreter.debugger_state.as_mut().unwrap();
        state.editor_breakpoints.insert(10);
        state.graphics_focus_on_input_only = true;
        state.refocus_graphics_on_use = true;
        interpreter.clear_debugger();
        assert!(interpreter.debugger_state.is_some());
        assert!(interpreter.graphics_drawing_may_focus());
        assert!(!interpreter.take_graphics_refocus_after_debug());
    }

    #[test]
    fn debug_session_pauses_before_the_first_statement_and_persists_breakpoints() {
        let pauses = Rc::new(RefCell::new(Vec::new()));
        let recorded_pauses = Rc::clone(&pauses);
        let debugger = Debugger::interactive(move |snapshot, breakpoints, _| {
            recorded_pauses.borrow_mut().push(snapshot.clone());
            breakpoints.insert(20);
            Ok(DebugAction::Abort)
        });
        let mut interpreter = Interpreter::new();
        interpreter
            .program
            .load_text("10 A=1:PRINT \"RUN\"\n20 END")
            .unwrap();

        let (outcome, stopped_line) = interpreter.run_debug_session(debugger).unwrap();

        assert_eq!(outcome, RunOutcome::End);
        assert_eq!(stopped_line, Some(10));
        assert_eq!(interpreter.current_line, None);
        assert!(interpreter.debugger().is_none());
        assert!(interpreter.numeric_variables.get("A").is_none());
        assert!(interpreter.take_output().is_empty());
        assert_eq!(
            interpreter
                .debugger_state
                .as_ref()
                .unwrap()
                .editor_breakpoints,
            HashSet::from([20])
        );

        let pauses = pauses.borrow();
        assert_eq!(pauses.len(), 1);
        assert_eq!(pauses[0].reason, DebugPauseReason::PauseRequested);
        assert_eq!(
            (pauses[0].location.line, pauses[0].location.statement),
            (10, 0)
        );
        assert_eq!(pauses[0].source_lines, ["10 A=1:PRINT \"RUN\"", "20 END"]);
    }

    #[test]
    fn debug_session_cleans_up_after_runtime_error() {
        let debugger = Debugger::interactive(|_, breakpoints, _| {
            breakpoints.insert(20);
            Ok(DebugAction::Continue)
        });
        let mut interpreter = Interpreter::new();
        interpreter.program.load_text("10 A=1/0\n20 END").unwrap();

        let error = interpreter.run_debug_session(debugger).unwrap_err();

        assert_eq!(error.code, ErrorCode::DivisionByZero);
        assert_eq!(interpreter.current_line, None);
        assert!(interpreter.debugger().is_none());
        assert_eq!(
            interpreter
                .debugger_state
                .as_ref()
                .unwrap()
                .editor_breakpoints,
            HashSet::from([20])
        );
    }

    #[test]
    fn debug_session_detaches_at_stop_and_continues_without_the_debugger() {
        let pause_count = Rc::new(Cell::new(0));
        let recorded_pause_count = Rc::clone(&pause_count);
        let debugger = Debugger::interactive(move |_, breakpoints, _| {
            recorded_pause_count.set(recorded_pause_count.get() + 1);
            breakpoints.insert(30);
            Ok(DebugAction::Continue)
        });
        let mut interpreter = Interpreter::new();
        interpreter
            .program
            .load_text("10 A=1\n20 STOP\n30 B=2\n40 END")
            .unwrap();

        let (outcome, stopped_line) = interpreter.run_debug_session(debugger).unwrap();

        assert_eq!(outcome, RunOutcome::Stop);
        assert_eq!(stopped_line, Some(20));
        assert_eq!(pause_count.get(), 1);
        assert!(interpreter.debugger().is_none());
        assert_eq!(interpreter.numeric_variables.get("A"), Some(&1.0));
        assert_eq!(interpreter.numeric_variables.get("B"), None);

        interpreter.process_immediate("CONT").unwrap();

        assert_eq!(pause_count.get(), 1);
        assert_eq!(interpreter.numeric_variables.get("B"), Some(&2.0));
        assert!(interpreter.debugger().is_none());
        assert_eq!(
            interpreter
                .debugger_state
                .as_ref()
                .unwrap()
                .editor_breakpoints,
            HashSet::from([30])
        );
    }

    #[test]
    fn debug_command_rejects_the_removed_graphics_argument() {
        let mut interpreter = Interpreter::new();

        let error = interpreter.process_immediate("DEBUG 32").unwrap_err();

        assert_eq!(error.code, ErrorCode::Syntax);
        assert!(!interpreter.take_output().contains("Graphics debugging"));

        interpreter.process_immediate("10 DEBUG").unwrap();
        let error = interpreter.run_loaded().unwrap_err();
        assert_eq!(error.code, ErrorCode::ImmediateCommand);
        assert_eq!(error.line, Some(10));
    }

    #[test]
    fn line_breakpoint_pauses_once_and_snapshot_contains_current_state() {
        let interpreter = run_debugged(
            "10 A=1:S$=\"ready\":DIM N(2),T$(1)\n20 A=A+1:B=2\n30 END",
            debugger_with_breakpoints([20], [DebugAction::Continue]),
        );
        let snapshots = interpreter.debugger().unwrap().snapshots();
        assert_eq!(snapshots.len(), 1, "a line breakpoint is not per colon");
        let snapshot = &snapshots[0];
        assert_eq!(snapshot.reason, DebugPauseReason::Breakpoint);
        assert_eq!(snapshot.location.line, 20);
        assert_eq!(snapshot.location.statement, 0);
        assert_eq!(snapshot.location.command, "A=A+1");
        assert!(snapshot.variables.contains(&DebugVariable {
            name: "A".to_string(),
            value: DebugValue::Number(1.0),
        }));
        assert!(snapshot.variables.contains(&DebugVariable {
            name: "S$".to_string(),
            value: DebugValue::String("ready".to_string()),
        }));
        assert!(snapshot
            .arrays
            .iter()
            .any(|array| array.name == "N" && array.dimensions == [2] && array.elements == 3));
        assert!(snapshot.arrays.iter().any(|array| {
            array.name == "T$" && array.kind == DebugArrayKind::String && array.dimensions == [1]
        }));
        assert_eq!(interpreter.numeric_variables.get("A"), Some(&2.0));
        assert_eq!(interpreter.numeric_variables.get("B"), Some(&2.0));
    }

    #[test]
    fn step_into_over_and_out_keep_multiline_call_frames_alive() {
        let source = "10 DEF SUB WORK(P)\n20 LOCAL L\n30 L=P+1\n40 SUBEND\n50 A=4\n60 CALL WORK(A)\n70 B=9\n80 END";

        let into = run_debugged(
            source,
            debugger_with_breakpoints([60], [DebugAction::StepInto, DebugAction::Continue]),
        );
        let into_snapshots = into.debugger().unwrap().snapshots();
        assert_eq!(
            into_snapshots
                .iter()
                .map(|snapshot| snapshot.location.line)
                .collect::<Vec<_>>(),
            [60, 20]
        );
        assert!(into_snapshots[1].stack.iter().any(
            |frame| frame.kind == DebugFrameKind::Sub && frame.name.as_deref() == Some("WORK")
        ));

        let over = run_debugged(
            source,
            debugger_with_breakpoints([60], [DebugAction::StepOver, DebugAction::Continue]),
        );
        assert_eq!(
            over.debugger()
                .unwrap()
                .snapshots()
                .iter()
                .map(|snapshot| snapshot.location.line)
                .collect::<Vec<_>>(),
            [60, 70]
        );

        let out = run_debugged(
            source,
            debugger_with_breakpoints([30], [DebugAction::StepOut, DebugAction::Continue]),
        );
        assert_eq!(
            out.debugger()
                .unwrap()
                .snapshots()
                .iter()
                .map(|snapshot| snapshot.location.line)
                .collect::<Vec<_>>(),
            [30, 70]
        );
    }

    #[test]
    fn inline_if_branches_and_top_level_colon_statements_are_steppable() {
        let mut debugger = Debugger::scripted([
            DebugAction::StepInto,
            DebugAction::StepInto,
            DebugAction::StepInto,
            DebugAction::StepInto,
            DebugAction::Continue,
        ]);
        debugger.request_pause();
        let interpreter = run_debugged("10 IF 1 THEN A=1:B=2\n20 C=3:D=4\n30 END", debugger);
        let snapshots = interpreter.debugger().unwrap().snapshots();
        let locations = snapshots
            .iter()
            .map(|snapshot| (snapshot.location.line, snapshot.location.statement))
            .collect::<Vec<_>>();
        assert_eq!(locations, [(10, 0), (10, 1), (10, 2), (20, 0), (20, 1)]);
        assert_eq!(
            snapshots
                .iter()
                .map(|snapshot| snapshot.location.command.as_str())
                .collect::<Vec<_>>(),
            ["IF 1 THEN A=1:B=2", "A=1", "B=2", "C=3", "D=4"]
        );
    }

    #[test]
    fn single_line_function_evaluation_is_atomic_for_stepping() {
        let interpreter = run_debugged(
            "10 DEF FNF(X)=X+1\n20 A=FNF(2)\n30 B=4\n40 END",
            debugger_with_breakpoints([20], [DebugAction::StepInto, DebugAction::Continue]),
        );
        assert_eq!(
            interpreter
                .debugger()
                .unwrap()
                .snapshots()
                .iter()
                .map(|snapshot| snapshot.location.line)
                .collect::<Vec<_>>(),
            [20, 30]
        );
    }

    #[test]
    fn continuing_self_goto_rearms_its_line_breakpoint() {
        let interpreter = run_debugged(
            "10 GOTO 10",
            debugger_with_breakpoints([10], [DebugAction::Continue, DebugAction::Abort]),
        );
        let snapshots = interpreter.debugger().unwrap().snapshots();
        assert_eq!(snapshots.len(), 2);
        assert!(snapshots
            .iter()
            .all(|snapshot| snapshot.location.line == 10));
    }

    #[test]
    fn same_cursor_at_a_deeper_gosub_depth_is_a_new_breakpoint_hit() {
        let interpreter = run_debugged(
            "10 IF A=0 THEN A=1:GOSUB 10\n20 END",
            debugger_with_breakpoints([10], [DebugAction::Continue, DebugAction::Abort]),
        );
        let snapshots = interpreter.debugger().unwrap().snapshots();
        assert_eq!(snapshots.len(), 2);
        assert!(snapshots
            .iter()
            .all(|snapshot| snapshot.location.line == 10));
    }

    #[test]
    fn sub_array_alias_and_error_state_are_visible() {
        let source = "10 DIM A(2)\n20 DEF SUB SHOW(P)\n30 LOCAL L$\n40 L$=\"local\"\n50 P(0)=1\n60 SUBEND\n70 CALL SHOW(A)\n80 END";
        let interpreter = run_debugged(
            source,
            debugger_with_breakpoints([50], [DebugAction::Continue]),
        );
        let snapshot = &interpreter.debugger().unwrap().snapshots()[0];
        assert_eq!((snapshot.err, snapshot.erl), (0, 0));
        assert!(snapshot
            .arrays
            .iter()
            .any(|array| { array.name == "P" && array.alias_of.as_deref() == Some("A") }));
        assert!(snapshot.variables.contains(&DebugVariable {
            name: "L$".to_string(),
            value: DebugValue::String("local".to_string()),
        }));

        let mut with_error = Interpreter::new();
        with_error.program.load_text("10 A=1").unwrap();
        with_error.rebuild_command_cache();
        with_error.last_error = Some(RuntimeErrorState {
            plan: None,
            number: 11,
            line: 80,
            retry: Cursor {
                line_idx: 0,
                cmd_idx: 0,
            },
            next: Cursor {
                line_idx: 1,
                cmd_idx: 0,
            },
        });
        let error_snapshot = with_error.build_debug_snapshot(
            &Cursor {
                line_idx: 0,
                cmd_idx: 0,
            },
            DebugPauseReason::Breakpoint,
        );
        assert_eq!((error_snapshot.err, error_snapshot.erl), (11, 80));
    }

    #[test]
    fn debugger_pauses_do_not_enter_or_contaminate_on_error() {
        let interpreter = run_debugged(
            "10 ON ERROR GOTO 100\n20 A=1\n30 X=1/0\n40 AFTERERR=1\n50 END\n100 SEEN=ERR\n110 RESUME NEXT",
            debugger_with_breakpoints(
                [20, 100],
                [DebugAction::Continue, DebugAction::Continue],
            ),
        );
        let snapshots = interpreter.debugger().unwrap().snapshots();
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots[0].location.line, 20);
        assert_eq!((snapshots[0].err, snapshots[0].erl), (0, 0));
        assert_eq!(snapshots[1].location.line, 100);
        assert_eq!((snapshots[1].err, snapshots[1].erl), (6, 30));
        assert_eq!(interpreter.numeric_variables.get("SEEN"), Some(&6.0));
        assert_eq!(interpreter.numeric_variables.get("AFTERERR"), Some(&1.0));
    }

    #[test]
    fn modal_pause_time_does_not_advance_basic_timers() {
        let mut debugger = Debugger::interactive(|_, _, _| {
            std::thread::sleep(Duration::from_millis(80));
            Ok(DebugAction::Continue)
        });
        debugger.set_breakpoint(20, true);
        let interpreter = run_debugged(
            "10 AFTER 2 GOSUB 100\n20 A=1\n30 A=A+1\n40 END\n100 FIRED=1\n110 RETURN",
            debugger,
        );
        assert_eq!(interpreter.numeric_variables.get("A"), Some(&2.0));
        assert_eq!(interpreter.numeric_variables.get("FIRED"), None);
    }

    #[test]
    fn debugger_value_edits_keep_timer_snapshots_frozen_and_shift_all_deadlines_once() {
        let mut interpreter = Interpreter::new();
        interpreter.program.load_text("10 A=A+1\n20 END").unwrap();
        interpreter.rebuild_command_cache();
        interpreter.numeric_variables.insert("A".into(), 1.0);
        let mut debugger = Debugger::interactive_editable(|snapshot, _, access| {
            std::thread::sleep(Duration::from_millis(15));
            for value in [2.0, 3.0, 4.0] {
                let fresh = access.set_scalar("A", DebugValue::Number(value)).unwrap();
                assert_eq!(fresh.timers, snapshot.timers);
                assert_eq!(fresh.location, snapshot.location);
                assert!(fresh.variables.iter().any(|variable| {
                    variable.name == "A" && variable.value == DebugValue::Number(value)
                }));
                access.idle().unwrap();
            }
            std::thread::sleep(Duration::from_millis(15));
            Ok(DebugAction::Continue)
        });
        debugger.request_pause();
        interpreter.set_debugger(debugger);
        let cursor = Cursor {
            line_idx: 0,
            cmd_idx: 0,
        };
        let base = Instant::now();
        let deadline = base + Duration::from_secs(1);
        interpreter.timers.push(BasicTimer {
            number: 1,
            interval: Duration::from_secs(1),
            next_fire: deadline,
            target: 20,
            repeat: true,
            active: true,
        });
        interpreter.pause_deadline = Some((cursor, deadline));
        interpreter.last_frame_command_present = Some(base);
        let started = Instant::now();
        assert!(matches!(
            interpreter
                .debug_before_cached_command(&cursor, 10, None, None)
                .unwrap(),
            DebugHookControl::Run
        ));
        let whole_call = started.elapsed();
        let shifted_by = interpreter.timers[0].next_fire.duration_since(deadline);
        assert!(shifted_by >= Duration::from_millis(30));
        assert!(
            shifted_by <= whole_call,
            "Deadlines were shifted more than once"
        );
        assert_eq!(
            interpreter.pause_deadline,
            Some((cursor, deadline + shifted_by))
        );
        assert_eq!(
            interpreter.last_frame_command_present,
            Some(base + shifted_by)
        );
        assert_eq!(interpreter.numeric_variables.get("A"), Some(&4.0));
    }

    #[test]
    fn timer_interrupt_during_pause_does_not_retrigger_its_breakpoint() {
        let interpreter = run_debugged(
            "10 AFTER 1,1 GOSUB 100\n20 PAUSE 80\n30 END\n100 FIRED=FIRED+1\n110 RETURN",
            debugger_with_breakpoints([20], [DebugAction::Continue]),
        );
        assert_eq!(interpreter.debugger().unwrap().snapshots().len(), 1);
        assert_eq!(interpreter.numeric_variables.get("FIRED"), Some(&1.0));
    }

    #[test]
    fn abort_terminates_without_executing_the_paused_command() {
        let interpreter = run_debugged(
            "10 A=1\n20 A=2\n30 END",
            debugger_with_breakpoints([20], [DebugAction::Abort]),
        );
        assert_eq!(interpreter.numeric_variables.get("A"), Some(&1.0));
    }

    #[test]
    fn abort_inside_sub_and_multiline_function_stops_the_outer_command() {
        let sub = run_debugged(
            "10 DEF SUB WORK\n20 LOCAL L\n30 L=1\n40 SUBEND\n50 A=1\n60 CALL WORK\n70 AFTERCALL=1\n80 END",
            debugger_with_breakpoints([30], [DebugAction::Abort]),
        );
        assert_eq!(sub.numeric_variables.get("A"), Some(&1.0));
        assert_eq!(sub.numeric_variables.get("L"), None);
        assert_eq!(sub.numeric_variables.get("AFTERCALL"), None);

        let function = run_debugged(
            "10 DEF FNF(X)\n20 FNF=X+1\n30 FNEND\n40 RESULT=FNF(2)\n50 AFTERFN=1\n60 END",
            debugger_with_breakpoints([20], [DebugAction::Abort]),
        );
        assert_eq!(function.numeric_variables.get("RESULT"), None);
        assert_eq!(function.numeric_variables.get("AFTERFN"), None);
    }

    #[test]
    fn snapshot_stack_interleaves_routines_gosubs_and_nested_timer_priorities() {
        let mut interpreter = Interpreter::new();
        interpreter
            .program
            .load_text("10 A=1\n20 B=2\n30 C=3")
            .unwrap();
        interpreter.rebuild_command_cache();
        interpreter.set_debugger(Debugger::scripted([]));
        interpreter.active_subs.push(ActiveSubFrame {
            name: Rc::from("OUTER"),
        });
        interpreter.sync_debug_routine_stack();
        interpreter.push_gosub_return(Cursor {
            line_idx: 1,
            cmd_idx: 0,
        });
        interpreter.active_functions.push(ActiveFunctionFrame {
            name: Rc::from("FNNESTED"),
            return_value: None,
        });
        interpreter.sync_debug_routine_stack();
        let ordered = interpreter.build_debug_snapshot(
            &Cursor {
                line_idx: 2,
                cmd_idx: 0,
            },
            DebugPauseReason::Step,
        );
        assert_eq!(
            ordered
                .stack
                .iter()
                .map(|frame| frame.kind)
                .collect::<Vec<_>>(),
            [
                DebugFrameKind::Program,
                DebugFrameKind::Sub,
                DebugFrameKind::Gosub,
                DebugFrameKind::Function,
            ]
        );

        interpreter.active_subs.clear();
        interpreter.active_functions.clear();
        interpreter.sync_debug_routine_stack();
        interpreter.timer_isr_markers = vec![0, 1];
        interpreter.timer_isr_stack = vec![
            TimerInterruptState {
                priority: -1,
                interrupts_enabled: true,
            },
            TimerInterruptState {
                priority: 1,
                interrupts_enabled: true,
            },
        ];
        interpreter.current_interrupt_priority = 3;
        interpreter.push_gosub_return(Cursor {
            line_idx: 2,
            cmd_idx: 0,
        });
        let timers = interpreter.build_debug_snapshot(
            &Cursor {
                line_idx: 2,
                cmd_idx: 0,
            },
            DebugPauseReason::Breakpoint,
        );
        assert_eq!(
            timers
                .stack
                .iter()
                .filter(|frame| frame.kind == DebugFrameKind::Timer)
                .map(|frame| frame.name.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Timer 1", "Timer 3"]
        );

        interpreter.timer_isr_markers.clear();
        interpreter.timer_isr_stack.clear();
        interpreter.current_interrupt_priority = -1;
        interpreter.gosub_stack.clear();
        interpreter.push_gosub_return(Cursor {
            line_idx: usize::MAX,
            cmd_idx: 0,
        });
        let ordinary_inline = interpreter.build_debug_snapshot(
            &Cursor {
                line_idx: 2,
                cmd_idx: 0,
            },
            DebugPauseReason::Step,
        );
        assert_eq!(ordinary_inline.stack[1].kind, DebugFrameKind::Gosub);
        interpreter
            .debugger_state
            .as_mut()
            .unwrap()
            .mouse_isr_markers
            .push(0);
        let mouse = interpreter.build_debug_snapshot(
            &Cursor {
                line_idx: 2,
                cmd_idx: 0,
            },
            DebugPauseReason::Step,
        );
        assert_eq!(mouse.stack[1].kind, DebugFrameKind::Mouse);
    }

    #[test]
    fn snapshot_stack_preserves_routine_order_at_equal_gosub_depth() {
        let mut interpreter = Interpreter::new();
        interpreter.program.load_text("10 END").unwrap();
        interpreter.rebuild_command_cache();
        interpreter.set_debugger(Debugger::scripted([]));
        interpreter.active_functions.push(ActiveFunctionFrame {
            name: Rc::from("FNOUTER"),
            return_value: None,
        });
        interpreter.sync_debug_routine_stack();
        interpreter.active_subs.push(ActiveSubFrame {
            name: Rc::from("INNER"),
        });
        interpreter.sync_debug_routine_stack();
        let function_then_sub = interpreter.build_debug_snapshot(
            &Cursor {
                line_idx: 0,
                cmd_idx: 0,
            },
            DebugPauseReason::Step,
        );
        assert_eq!(
            function_then_sub
                .stack
                .iter()
                .map(|frame| frame.kind)
                .collect::<Vec<_>>(),
            [
                DebugFrameKind::Program,
                DebugFrameKind::Function,
                DebugFrameKind::Sub,
            ]
        );

        interpreter.active_functions.clear();
        interpreter.active_subs.clear();
        interpreter.sync_debug_routine_stack();
        interpreter.active_subs.push(ActiveSubFrame {
            name: Rc::from("OUTER"),
        });
        interpreter.sync_debug_routine_stack();
        interpreter.active_functions.push(ActiveFunctionFrame {
            name: Rc::from("FNINNER"),
            return_value: None,
        });
        interpreter.sync_debug_routine_stack();
        let sub_then_function = interpreter.build_debug_snapshot(
            &Cursor {
                line_idx: 0,
                cmd_idx: 0,
            },
            DebugPauseReason::Step,
        );
        assert_eq!(
            sub_then_function
                .stack
                .iter()
                .map(|frame| frame.kind)
                .collect::<Vec<_>>(),
            [
                DebugFrameKind::Program,
                DebugFrameKind::Sub,
                DebugFrameKind::Function,
            ]
        );
    }

    #[test]
    fn program_edits_remap_remove_and_clear_persistent_breakpoints() {
        let editor_breakpoints = |interpreter: &Interpreter| {
            interpreter
                .debugger_state
                .as_ref()
                .map(|state| state.editor_breakpoints.clone())
                .unwrap_or_default()
        };
        let mut interpreter = Interpreter::new();
        interpreter
            .program
            .load_text("10 A=1\n20 B=2\n30 C=3\n40 D=4")
            .unwrap();
        interpreter.replace_editor_breakpoints([20, 40].into_iter().collect());
        interpreter.set_debugger(debugger_with_breakpoints([20], [DebugAction::Continue]));

        interpreter.execute_renum("100,10,20,30").unwrap();
        assert_eq!(
            editor_breakpoints(&interpreter),
            [100, 40].into_iter().collect()
        );
        assert_eq!(
            interpreter
                .debugger()
                .unwrap()
                .breakpoints()
                .collect::<HashSet<_>>(),
            [100].into_iter().collect()
        );

        interpreter.execute_delete_lines("40").unwrap();
        assert_eq!(
            editor_breakpoints(&interpreter),
            [100].into_iter().collect()
        );
        interpreter.process_immediate("100").unwrap();
        assert!(editor_breakpoints(&interpreter).is_empty());
        assert_eq!(interpreter.debugger().unwrap().breakpoints().count(), 0);

        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("replacement.bas");
        std::fs::write(&path, "10 END\n").unwrap();
        interpreter.load_file(&path).unwrap();
        assert!(editor_breakpoints(&interpreter).is_empty());
        assert_eq!(interpreter.debugger().unwrap().breakpoints().count(), 0);

        interpreter.replace_editor_breakpoints([10].into_iter().collect());
        interpreter.debugger_mut().unwrap().set_breakpoint(10, true);
        interpreter.process_immediate("NEW").unwrap();
        assert!(editor_breakpoints(&interpreter).is_empty());
        assert_eq!(interpreter.debugger().unwrap().breakpoints().count(), 0);
    }

    #[test]
    fn snapshot_source_lines_follow_a_program_merged_during_run() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("added.bas"), "100 ADDED=1\n110 END\n").unwrap();
        let mut interpreter = Interpreter::new();
        interpreter.root_dir = temp.path().to_path_buf();
        interpreter.current_dir = temp.path().to_path_buf();
        interpreter
            .program
            .load_text("10 MERGE \"added.bas\"\n20 GOTO 100\n30 END")
            .unwrap();
        interpreter.set_debugger(debugger_with_breakpoints([100], [DebugAction::Continue]));
        assert_eq!(interpreter.run_loaded().unwrap(), RunOutcome::End);

        let snapshot = &interpreter.debugger().unwrap().snapshots()[0];
        assert_eq!(snapshot.location.line, 100);
        assert!(snapshot
            .source_lines
            .iter()
            .any(|line| line == "100 ADDED=1"));
    }

    #[test]
    fn chain_merge_delete_does_not_reuse_a_deleted_line_breakpoint() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("replacement.bas"),
            "20 NEWVALUE=1\n30 END\n",
        )
        .unwrap();
        let mut interpreter = Interpreter::new();
        interpreter.root_dir = temp.path().to_path_buf();
        interpreter.current_dir = temp.path().to_path_buf();
        interpreter
            .program
            .load_text("10 CHAIN MERGE \"replacement.bas\",20,DELETE 20-20\n20 OLDVALUE=1\n30 END")
            .unwrap();
        interpreter.replace_editor_breakpoints([20].into_iter().collect());
        interpreter.set_debugger(debugger_with_breakpoints([20], []));

        assert_eq!(interpreter.run_loaded().unwrap(), RunOutcome::End);
        assert_eq!(
            interpreter.numeric_variables.get("NEWVALUE").copied(),
            Some(1.0)
        );
        assert!(interpreter
            .debugger()
            .unwrap()
            .breakpoints()
            .next()
            .is_none());
        assert!(interpreter
            .debugger_state
            .as_ref()
            .unwrap()
            .editor_breakpoints
            .is_empty());
    }

    #[test]
    fn graphics_refocus_after_a_debug_pause_is_one_shot_and_run_scoped() {
        let mut interpreter = Interpreter::new();
        interpreter.set_debugger(Debugger::scripted([]));
        interpreter
            .debugger_state
            .as_mut()
            .unwrap()
            .refocus_graphics_on_use = true;

        assert!(interpreter.take_graphics_refocus_after_debug());
        assert!(!interpreter.take_graphics_refocus_after_debug());

        interpreter
            .debugger_state
            .as_mut()
            .unwrap()
            .refocus_graphics_on_use = true;
        interpreter.prepare_run().unwrap();
        assert!(!interpreter.take_graphics_refocus_after_debug());
    }
}

#[cfg(test)]
mod symbolic_callback_tests {
    use super::*;

    fn driver() -> Interpreter {
        let mut i = Interpreter::new();
        i.program.load_text("10 REM driver\n20 END\n100 Handler:\n110 Hits=Hits+1:RETURN\n200 DEF SUB LocalWork\n210 Handler:\n220 LocalOnly:\n230 RETURN\n240 SUBEND").unwrap();
        i.rebuild_command_cache();
        i.ensure_routine_catalog().unwrap();
        i.current_line = Some(10);
        i
    }

    fn move_handler(i: &mut Interpreter) {
        i.program
            .merge_text("100 REM moved\n110 REM old body\n300 Handler:\n310 Hits=Hits+1:RETURN")
            .unwrap();
        i.clear_command_caches();
        i.rebuild_command_cache();
        i.ensure_routine_catalog().unwrap();
    }

    #[test]
    fn symbolic_mouse_handler_uses_root_scope_rebinds_and_clears_on_numeric_registration() {
        let mut i = driver();
        i.current_line = Some(230); // Register from a SUB with a same-named local label.
        i.execute_on_mouse("ON MOUSE LEFTDOWN GOSUB Handler")
            .unwrap();
        assert_eq!(i.mouse_handlers["LEFTDOWN"], 100);
        assert!(i
            .execute_on_mouse("ON MOUSE LEFTDOWN GOSUB LocalOnly")
            .is_err());
        // Numeric registrations retain their historical validation timing.
        i.execute_on_mouse("ON MOUSE LEFTDOWN GOSUB 210").unwrap();
        i.execute_on_mouse("ON MOUSE LEFTDOWN GOSUB Handler")
            .unwrap();
        move_handler(&mut i);
        i.current_line = Some(10);
        i.run_depth = 1;
        i.graphics_window_used_this_run = true;
        i.mouse_state.event = "LEFTDOWN".to_string();
        i.process_mouse_event().unwrap();
        assert_eq!(i.numeric_variables.get("HITS"), Some(&1.0));
        let key = CallbackId::Mouse("LEFTDOWN".to_string());
        assert_eq!(i.symbolic_callbacks[&key].line, 300);
        i.execute_on_mouse("ON MOUSE LEFTDOWN GOSUB Handler")
            .unwrap();
        i.mouse_event_consumed = false;
        i.process_mouse_event().unwrap();
        assert_eq!(i.numeric_variables.get("HITS"), Some(&2.0));
        i.execute_on_mouse("ON MOUSE LEFTDOWN GOSUB 0").unwrap();
        assert!(!i.symbolic_callbacks.contains_key(&key));
        assert!(!i.mouse_handlers.contains_key("LEFTDOWN"));
        i.execute_on_mouse("ON MOUSE LEFTDOWN GOSUB Handler")
            .unwrap();
        i.execute_on_mouse("ON MOUSE LEFTDOWN GOSUB 300").unwrap();
        assert!(!i.symbolic_callbacks.contains_key(&key));
    }

    #[test]
    fn armed_symbolic_timer_rebinds_once_and_cancel_removes_its_name() {
        let mut i = driver();
        i.execute_timer("0 GOSUB Handler", false).unwrap();
        move_handler(&mut i);
        i.current_line = Some(10);
        i.run_depth = 1;
        let mut cursor = i.cursor_for_line(20).unwrap();
        assert!(i.process_timers(&mut cursor).unwrap());
        assert_eq!(i.line_numbers_cache[cursor.line_idx], 300);
        i.run_from(cursor).unwrap();
        assert_eq!(i.numeric_variables.get("HITS"), Some(&1.0));
        let key = CallbackId::Timer(0);
        assert_eq!(i.symbolic_callbacks[&key].generation, i.label_generation);
        i.execute_timer("1 GOSUB Handler", true).unwrap();
        assert_eq!(i.symbolic_callbacks[&key].line, 300);
        i.execute_cancel("0").unwrap();
        assert!(!i.symbolic_callbacks.contains_key(&key));
        i.execute_timer("1 GOSUB Handler", false).unwrap();
        i.execute_timer("1 GOSUB 300", false).unwrap();
        assert!(!i.symbolic_callbacks.contains_key(&key));
        assert_eq!(
            i.execute_timer("1 GOSUB 0", false).unwrap_err().code,
            ErrorCode::TargetLineNotFound
        );
    }

    #[test]
    fn symbolic_sound_rebinds_rearms_and_zero_removes_the_binding() {
        let mut i = driver();
        i.execute_on_sq("ON SQ(1) GOSUB Handler").unwrap();
        move_handler(&mut i);
        i.current_line = Some(10);
        i.run_depth = 1;
        let mut cursor = i.cursor_for_line(20).unwrap();
        assert!(i.process_sound_events(&mut cursor).unwrap());
        assert_eq!(i.line_numbers_cache[cursor.line_idx], 300);
        i.run_from(cursor).unwrap();
        assert_eq!(i.numeric_variables.get("HITS"), Some(&1.0));
        let key = CallbackId::Sound(0);
        i.current_line = Some(10);
        i.execute_on_sq("ON SQ(1) GOSUB Handler").unwrap();
        assert_eq!(i.symbolic_callbacks[&key].line, 300);
        i.execute_on_sq("ON SQ(1) GOSUB 0").unwrap();
        assert!(!i.symbolic_callbacks.contains_key(&key));
        assert_eq!(i.sound_handlers[0], None);
        i.execute_on_sq("ON SQ(1) GOSUB Handler").unwrap();
        i.execute_on_sq("ON SQ(1) GOSUB 300").unwrap();
        assert!(!i.symbolic_callbacks.contains_key(&key));
    }

    #[test]
    fn missing_armed_names_never_fall_back_to_old_callback_numbers() {
        for family in 0..3 {
            let mut i = driver();
            let key = match family {
                0 => {
                    i.execute_timer("1 GOSUB Handler", false).unwrap();
                    CallbackId::Timer(0)
                }
                1 => {
                    i.execute_on_mouse("ON MOUSE LEFTDOWN GOSUB Handler")
                        .unwrap();
                    CallbackId::Mouse("LEFTDOWN".into())
                }
                _ => {
                    i.execute_on_sq("ON SQ(1) GOSUB Handler").unwrap();
                    CallbackId::Sound(0)
                }
            };
            i.program
                .add_source_line("100 REM deleted declaration")
                .unwrap();
            i.clear_command_caches();
            i.rebuild_command_cache();
            i.ensure_routine_catalog().unwrap();
            let error = i.callback_target(&key, 100).unwrap_err();
            assert_eq!(error.code, ErrorCode::TargetLineNotFound);
            assert!(error
                .detail
                .unwrap()
                .contains("Undefined label 'Handler' in scope root"));
        }
    }
}
