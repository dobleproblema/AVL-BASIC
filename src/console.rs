use crate::error::BasicError;
use crate::help;
#[cfg(unix)]
use crate::keyboard::TerminalInputDecoder;
use crate::language;
use crate::lexer::split_command_ranges;
use crossterm::cursor::{Hide, MoveDown, MoveTo, MoveToColumn, MoveUp, Show};
use crossterm::event::{
    poll, read, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind,
};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, is_raw_mode_enabled, size, Clear, ClearType,
    EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::{execute, queue};
use std::cell::Cell;
#[cfg(test)]
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
#[cfg(windows)]
use std::ffi::c_void;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::rc::Rc;

mod array_view;
mod inspector;
mod navigation;
mod print_color;
pub(crate) mod profile;
use array_view::{ArrayView, ArrayViewAction};
use inspector::InspectorState;
use navigation::DebugCodeSelection;
#[cfg(target_os = "macos")]
use print_color::color_depth_from_environment;
pub(crate) use print_color::{
    print_color_depth, PrintColorDepth, RESET_PRINT_BACKGROUND, RESET_PRINT_COLOR,
    RESET_PRINT_COLORS,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const RESET: &str = "\x1b[0m";
const GREEN: &str = "\x1b[32m";
const GRAY: &str = "\x1b[90m";
const TAN: &str = "\x1b[38;5;214m";
const ORCHID: &str = "\x1b[38;5;165m";
const WHEAT: &str = "\x1b[38;5;229m";
const SILVER: &str = "\x1b[38;5;248m";
const VIVID_GREEN: &str = "\x1b[38;5;34m";
const VIVID_ORANGE: &str = "\x1b[38;5;166m";
const VIVID_GOLD: &str = "\x1b[38;5;172m";
const DARK_HEADER: &str = "\x1b[38;5;238m";

const KEYWORD_STYLE: &str = "\x1b[1m\x1b[3m\x1b[97m";
const ERROR_STYLE: &str = "\x1b[3m\x1b[31m";
const PROMPT_STYLE: &str = GREEN;
const COMMENT_STYLE: &str = GREEN;
const LINE_NUMBER_STYLE: &str = TAN;
const VARIABLE_STYLE: &str = "\x1b[1m\x1b[38;5;39m";
const LABEL_STYLE: &str = "\x1b[1m\x1b[38;5;220m";
const IMPORT_ALIAS_STYLE: &str = "\x1b[1m\x1b[38;5;80m";
const NUMBER_STYLE: &str = TAN;
const CURSOR_MARKER: char = '\u{E000}';

static INPUT_HISTORY: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static CTRL_C_HANDLER: OnceLock<Result<(), String>> = OnceLock::new();
static INTERRUPT_REQUESTED: AtomicBool = AtomicBool::new(false);
const STRING_STYLE: &str = ORCHID;
const HEX_STYLE: &str = WHEAT;
const BIN_STYLE: &str = WHEAT;
const OTHER_STYLE: &str = SILVER;
const HEADER_STYLE: &str = GRAY;

const LIGHT_KEYWORD_STYLE: &str = "\x1b[1m\x1b[3m\x1b[30m";
const LIGHT_PROMPT_STYLE: &str = VIVID_GREEN;
const LIGHT_COMMENT_STYLE: &str = VIVID_GREEN;
const LIGHT_LINE_NUMBER_STYLE: &str = VIVID_ORANGE;
const LIGHT_VARIABLE_STYLE: &str = "\x1b[1m\x1b[38;5;33m";
const LIGHT_LABEL_STYLE: &str = "\x1b[1m\x1b[38;5;178m";
const LIGHT_IMPORT_ALIAS_STYLE: &str = "\x1b[1m\x1b[38;5;23m";
const LIGHT_NUMBER_STYLE: &str = VIVID_ORANGE;
const LIGHT_STRING_STYLE: &str = ORCHID;
const LIGHT_HEX_STYLE: &str = VIVID_GOLD;
const LIGHT_BIN_STYLE: &str = VIVID_GOLD;
const LIGHT_OTHER_STYLE: &str = SILVER;
const LIGHT_HEADER_STYLE: &str = DARK_HEADER;
const LIGHT_ERROR_STYLE: &str = "\x1b[3m\x1b[38;5;160m";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SyntaxTheme {
    Dark,
    Light,
}

#[derive(Clone, Copy)]
struct SyntaxPalette {
    keyword: &'static str,
    prompt: &'static str,
    comment: &'static str,
    line_number: &'static str,
    variable: &'static str,
    label: &'static str,
    import_alias: &'static str,
    number: &'static str,
    string: &'static str,
    hex: &'static str,
    bin: &'static str,
    other: &'static str,
    header: &'static str,
    error: &'static str,
}

const DARK_SYNTAX_PALETTE: SyntaxPalette = SyntaxPalette {
    keyword: KEYWORD_STYLE,
    prompt: PROMPT_STYLE,
    comment: COMMENT_STYLE,
    line_number: LINE_NUMBER_STYLE,
    variable: VARIABLE_STYLE,
    label: LABEL_STYLE,
    import_alias: IMPORT_ALIAS_STYLE,
    number: NUMBER_STYLE,
    string: STRING_STYLE,
    hex: HEX_STYLE,
    bin: BIN_STYLE,
    other: OTHER_STYLE,
    header: HEADER_STYLE,
    error: ERROR_STYLE,
};

// Nearest xterm colors for terminals that cannot display the RGB palette.
#[cfg(target_os = "macos")]
const MACOS_DARK_INDEXED_PALETTE: SyntaxPalette = SyntaxPalette {
    keyword: "\x1b[1m\x1b[3m\x1b[38;5;255m",
    prompt: "\x1b[38;5;46m",
    comment: "\x1b[38;5;46m",
    import_alias: "\x1b[1m\x1b[38;5;116m",
    string: "\x1b[38;5;213m",
    hex: "\x1b[38;5;227m",
    bin: "\x1b[38;5;227m",
    header: "\x1b[38;5;247m",
    error: "\x1b[3m\x1b[38;5;203m",
    ..DARK_SYNTAX_PALETTE
};

#[cfg(target_os = "macos")]
const MACOS_DARK_RGB_PALETTE: SyntaxPalette = SyntaxPalette {
    keyword: "\x1b[1m\x1b[3m\x1b[38;2;242;242;242m",
    prompt: "\x1b[38;2;0;242;0m",
    comment: "\x1b[38;2;0;242;0m",
    line_number: "\x1b[38;2;242;166;0m",
    variable: "\x1b[1m\x1b[38;2;0;187;255m",
    label: "\x1b[1m\x1b[38;2;255;221;38m",
    import_alias: "\x1b[1m\x1b[38;2;126;223;223m",
    number: "\x1b[38;2;242;166;0m",
    string: "\x1b[38;2;255;147;255m",
    hex: "\x1b[38;2;255;255;98m",
    bin: "\x1b[38;2;255;255;98m",
    other: "\x1b[38;2;168;168;168m",
    header: "\x1b[38;2;148;162;172m",
    error: "\x1b[3m\x1b[38;2;255;77;77m",
};

const LIGHT_SYNTAX_PALETTE: SyntaxPalette = SyntaxPalette {
    keyword: LIGHT_KEYWORD_STYLE,
    prompt: LIGHT_PROMPT_STYLE,
    comment: LIGHT_COMMENT_STYLE,
    line_number: LIGHT_LINE_NUMBER_STYLE,
    variable: LIGHT_VARIABLE_STYLE,
    label: LIGHT_LABEL_STYLE,
    import_alias: LIGHT_IMPORT_ALIAS_STYLE,
    number: LIGHT_NUMBER_STYLE,
    string: LIGHT_STRING_STYLE,
    hex: LIGHT_HEX_STYLE,
    bin: LIGHT_BIN_STYLE,
    other: LIGHT_OTHER_STYLE,
    header: LIGHT_HEADER_STYLE,
    error: LIGHT_ERROR_STYLE,
};

pub fn ansi_enabled() -> bool {
    if std::env::var_os("NO_COLOR").is_some() {
        return false;
    }
    match std::env::var("AVL_BASIC_COLOR") {
        Ok(value)
            if matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on" | "always"
            ) =>
        {
            true
        }
        Ok(value)
            if matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off" | "never"
            ) =>
        {
            false
        }
        _ => io::stdout().is_terminal(),
    }
}

fn current_syntax_palette() -> SyntaxPalette {
    syntax_palette_for(current_syntax_theme())
}

fn current_syntax_theme() -> SyntaxTheme {
    syntax_theme_from_env_value(std::env::var("AVL_BASIC_THEME").ok().as_deref())
}

fn syntax_palette_for(theme: SyntaxTheme) -> SyntaxPalette {
    match theme {
        #[cfg(target_os = "macos")]
        SyntaxTheme::Dark => macos_dark_syntax_palette(),
        #[cfg(not(target_os = "macos"))]
        SyntaxTheme::Dark => DARK_SYNTAX_PALETTE,
        SyntaxTheme::Light => LIGHT_SYNTAX_PALETTE,
    }
}

#[cfg(target_os = "macos")]
fn macos_dark_syntax_palette() -> SyntaxPalette {
    static PALETTE: OnceLock<SyntaxPalette> = OnceLock::new();
    *PALETTE.get_or_init(|| {
        let term = std::env::var("TERM").unwrap_or_default();
        let colorterm = std::env::var("COLORTERM").unwrap_or_default();
        if color_depth_from_environment(&term, &colorterm, false) == Some(PrintColorDepth::TrueColor)
        {
            MACOS_DARK_RGB_PALETTE
        } else {
            MACOS_DARK_INDEXED_PALETTE
        }
    })
}

fn syntax_theme_from_env_value(value: Option<&str>) -> SyntaxTheme {
    match value.map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("light") => SyntaxTheme::Light,
        _ => SyntaxTheme::Dark,
    }
}

pub fn install_ctrl_c_handler() -> io::Result<()> {
    let result = CTRL_C_HANDLER.get_or_init(|| {
        ctrlc::set_handler(|| {
            INTERRUPT_REQUESTED.store(true, Ordering::Relaxed);
        })
        .map_err(|err| err.to_string())
    });
    match result {
        Ok(()) => Ok(()),
        Err(message) => Err(io::Error::new(io::ErrorKind::Other, message.clone())),
    }
}

pub fn take_interrupt_requested() -> bool {
    INTERRUPT_REQUESTED.load(Ordering::Relaxed)
        && INTERRUPT_REQUESTED.swap(false, Ordering::Relaxed)
}

pub fn interrupt_requested() -> bool {
    INTERRUPT_REQUESTED.load(Ordering::Relaxed)
}

pub fn clear_interrupt_requested() {
    INTERRUPT_REQUESTED.store(false, Ordering::Relaxed);
}

pub fn flush_pending_input() {
    clear_interrupt_requested();
    runtime_raw::clear_pending_input();
    flush_platform_input();
}

pub fn request_interrupt() {
    INTERRUPT_REQUESTED.store(true, Ordering::Relaxed);
}

#[cfg(windows)]
fn flush_platform_input() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(n_std_handle: i32) -> *mut c_void;
        fn FlushConsoleInputBuffer(h_console_input: *mut c_void) -> i32;
    }

    const STD_INPUT_HANDLE: i32 = -10;
    unsafe {
        let handle = GetStdHandle(STD_INPUT_HANDLE);
        if handle.is_null() || handle == (-1isize as *mut c_void) {
            return;
        }
        let _ = FlushConsoleInputBuffer(handle);
    }
}

#[cfg(not(windows))]
fn flush_platform_input() {}

pub fn request_interrupt_for_test() {
    request_interrupt();
}

pub fn interactive_terminal() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

pub struct RuntimeRawModeGuard {
    active: bool,
}

impl RuntimeRawModeGuard {
    fn inactive() -> Self {
        Self { active: false }
    }
}

impl Drop for RuntimeRawModeGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = runtime_raw::leave();
        }
    }
}

pub struct RuntimeRawModeSuspendGuard {
    active: bool,
}

impl RuntimeRawModeSuspendGuard {
    fn inactive() -> Self {
        Self { active: false }
    }
}

impl Drop for RuntimeRawModeSuspendGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = runtime_raw::resume();
        }
    }
}

pub fn enter_runtime_raw_mode() -> io::Result<RuntimeRawModeGuard> {
    runtime_raw::enter()
}

pub fn suspend_runtime_raw_mode() -> io::Result<RuntimeRawModeSuspendGuard> {
    runtime_raw::suspend()
}

pub fn read_runtime_key_code() -> Option<u8> {
    runtime_raw::read_key_code()
}

pub fn prompt_text(ansi: bool, plain: &str) -> String {
    if ansi {
        let palette = current_syntax_palette();
        format!("{}{plain}{RESET}", palette.prompt)
    } else {
        plain.to_string()
    }
}

pub fn error_text(ansi: bool, text: &str) -> String {
    if ansi {
        let palette = current_syntax_palette();
        format!("{}{text}{RESET}", palette.error)
    } else {
        text.to_string()
    }
}

pub(crate) fn error_diagnostic_text(ansi: bool, error: &BasicError) -> String {
    if !ansi {
        return error.display_diagnostic();
    }
    let header = error_text(true, &error.display_for_basic());
    match error.diagnostic_context() {
        Some((source, underline)) => {
            let source = syntax_highlight_raw_with_cases(&source, true, None);
            let underline = error_text(true, &underline);
            format!("{header}\n{source}\n{underline}")
        }
        None => header,
    }
}

pub fn trace_text(ansi: bool, line: i32) -> String {
    let text = format!("[{line}]");
    if ansi {
        let palette = current_syntax_palette();
        format!("{}{text}{RESET}", palette.line_number)
    } else {
        text
    }
}

pub fn trace_label_text(ansi: bool, line: i32, label: &str) -> String {
    if ansi {
        let palette = current_syntax_palette();
        format!(
            "{}[{line} {}{label}:{}]{RESET}",
            palette.line_number, palette.label, palette.line_number
        )
    } else {
        format!("[{line} {label}:]")
    }
}

pub fn normalize_code(code: &str) -> String {
    if is_label_declaration(code) {
        return if code.contains('\'') {
            code.to_string()
        } else {
            code.trim_end().to_string()
        };
    }
    let contextual_help = is_help_immediate_line(code);
    let (main, comment) = split_single_quote_comment(code);
    let mut result = normalize_main_code(main.trim_end());
    result = add_bas_extension_to_leading_file_command(&result);
    result = format_colon_separators(&result);
    if let Some((spaces, comment)) = comment {
        let spaces = if result.trim().is_empty() {
            spaces
        } else {
            spaces.max(1)
        };
        result.push_str(&" ".repeat(spaces));
        result.push('\'');
        result.push_str(comment);
    }
    if contextual_help {
        uppercase_leading_help(&mut result);
    }
    result
}

pub fn syntax_highlight(line: &str, ansi: bool) -> String {
    syntax_highlight_with_cases(line, ansi, None)
}

pub fn syntax_highlight_with_cases(
    line: &str,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
) -> String {
    highlight_normalized_code(normalize_code(line), ansi, cases, current_syntax_palette())
}

#[cfg(test)]
fn syntax_highlight_with_theme_for_test(line: &str, theme: SyntaxTheme) -> String {
    highlight_normalized_code(normalize_code(line), true, None, syntax_palette_for(theme))
}

#[cfg(test)]
fn syntax_highlight_editing_with_cases(
    line: &str,
    cursor: usize,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
) -> String {
    highlight_normalized_code(
        normalize_code_for_editing(line, cursor),
        ansi,
        cases,
        current_syntax_palette(),
    )
}

fn highlight_normalized_code(
    mut line: String,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    palette: SyntaxPalette,
) -> String {
    if let Some(cases) = cases {
        line = apply_identifier_case_for_display(&line, cases);
    }
    if is_help_immediate_line(&line) {
        uppercase_leading_help(&mut line);
    }
    if !ansi {
        return line;
    }
    highlight_ansi_line(&line, palette)
}

fn highlight_ansi_line(line: &str, palette: SyntaxPalette) -> String {
    let contextual_immediate = contextual_immediate_command(line);
    if contextual_immediate == Some(ContextualImmediateCommand::Help) {
        if let Some(highlighted) = highlight_help_topic(line, palette) {
            return highlighted;
        }
    }
    let (main, comment) = split_single_quote_comment(line);
    let (number, body) = split_line_number(main).unwrap_or(("", main));
    let mut out = String::new();
    if !number.is_empty() {
        push_styled(&mut out, palette.line_number, number);
    }
    highlight_line_body(
        &mut out,
        body,
        comment,
        is_label_declaration(line),
        contextual_immediate,
        palette,
    );
    out
}

fn highlight_line_body(
    out: &mut String,
    body: &str,
    comment: Option<(usize, &str)>,
    label: bool,
    immediate: Option<ContextualImmediateCommand>,
    palette: SyntaxPalette,
) {
    if label {
        push_styled(out, palette.label, body);
    } else {
        out.push_str(&highlight_main(body, palette, immediate));
    }
    if let Some((spaces, comment)) = comment {
        out.push_str(&" ".repeat(spaces));
        out.push('\'');
        out.push_str(palette.comment);
        out.push_str(comment);
        out.push_str(RESET);
    }
}

#[cfg(test)]
fn normalize_code_for_editing(code: &str, cursor: usize) -> String {
    normalize_code_for_editing_marked(&mark_cursor(code, cursor))
        .chars()
        .filter(|ch| *ch != CURSOR_MARKER)
        .collect()
}

#[cfg(test)]
fn normalize_code_for_editing_marked(code: &str) -> String {
    normalize_editing_assistance(code, true)
}

fn normalize_editing_assistance(code: &str, complete_extension: bool) -> String {
    if is_label_declaration(code) {
        return code.to_string();
    }
    let (main, comment) = split_single_quote_comment(code);
    let mut result = normalize_main_code_for_editing_marked(main.trim_end());
    if complete_extension {
        result = complete_bas_extension(&result, true);
    }
    result = format_colon_separators(&result);
    if let Some((spaces, comment)) = comment {
        let spaces = if result.trim().is_empty() {
            spaces
        } else {
            spaces.max(1)
        };
        result.push_str(&" ".repeat(spaces));
        result.push('\'');
        result.push_str(comment);
    }
    result
}

pub fn syntax_highlight_raw_with_cases(
    line: &str,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
) -> String {
    let mut line = line.to_string();
    if let Some(cases) = cases {
        line = apply_identifier_case_for_display(&line, cases);
    }
    if !ansi {
        return line;
    }
    highlight_ansi_line(&line, current_syntax_palette())
}

fn syntax_highlight_window_with_cases(
    source: &str,
    left_col: usize,
    width: usize,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
) -> String {
    // Tokenize the complete source before clipping: either viewport edge can
    // fall inside a keyword, identifier, string, DATA field, or comment.
    let rendered = syntax_highlight_raw_with_cases(source, ansi, cases);
    rendered_line_window(&rendered, left_col, width)
}

fn rendered_line_window(rendered: &str, left_col: usize, width: usize) -> String {
    // Preserve the editor's character-column convention and replay all SGR
    // attributes still active at the left edge; close them at the right edge.
    let mut out = String::new();
    let mut style = String::new();
    let mut chars = rendered.chars().peekable();
    let mut column = 0usize;
    let end = left_col.saturating_add(width);
    let mut started = false;
    while column < end {
        let Some(ch) = chars.next() else {
            break;
        };
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            let mut escape = String::from(ch);
            escape.push(chars.next().unwrap());
            for next in chars.by_ref() {
                escape.push(next);
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
            if escape == RESET {
                style.clear();
            } else if escape.ends_with('m') {
                style.push_str(&escape);
            }
            if started {
                out.push_str(&escape);
            }
        } else {
            if column >= left_col {
                if !started {
                    out.push_str(&style);
                    started = true;
                }
                out.push(ch);
            }
            column += 1;
        }
    }
    if started && !style.is_empty() {
        out.push_str(RESET);
    }
    out
}

pub fn read_highlighted_line(
    prompt: &str,
    prefill: &str,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
) -> io::Result<String> {
    read_highlighted_line_with_idle(prompt, prefill, ansi, cases, || Ok(()))
}

pub fn read_highlighted_line_with_idle<F>(
    prompt: &str,
    prefill: &str,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    mut idle: F,
) -> io::Result<String>
where
    F: FnMut() -> io::Result<()>,
{
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        print!("{prompt}{prefill}");
        io::stdout().flush()?;
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "stdin closed"));
        }
        return Ok(if line.trim_end_matches(&['\r', '\n'][..]).is_empty() {
            prefill.to_string()
        } else {
            line.trim_end_matches(&['\r', '\n'][..]).to_string()
        });
    }

    let mut buffer: Vec<char> = prefill.chars().collect();
    let mut cursor = buffer.len();
    let use_history = prefill.is_empty();
    let mut history = HistoryNavigation::default();
    materialize_prompt_assistance(&mut buffer, &mut cursor);
    let mut terminal = InputLineGuard::enter()?;
    let mut display = InputLineDisplay::default();
    redraw_input_line(&mut display, prompt, &buffer, cursor, ansi, cases)?;
    loop {
        if !poll(Duration::from_millis(30))? {
            idle()?;
            continue;
        }
        let previous_buffer = buffer.clone();
        let previous_cursor = cursor;
        let event = read()?;
        let resized = matches!(event, Event::Resize(_, _));
        match event {
            Event::Key(event) => match event.code {
                _ if event.kind == KeyEventKind::Release => continue,
                KeyCode::Enter => {
                    let result: String = buffer.iter().collect();
                    display.finish()?;
                    terminal.restore()?;
                    if use_history {
                        remember_history(&result);
                    }
                    return Ok(result);
                }
                KeyCode::Esc => {
                    if prefill.is_empty() {
                        buffer.clear();
                        cursor = 0;
                        history.reset();
                    } else {
                        buffer = prefill.chars().collect();
                        cursor = buffer.len();
                        redraw_input_line(&mut display, prompt, &buffer, cursor, ansi, cases)?;
                        display.finish()?;
                        terminal.restore()?;
                        return Ok(prefill.to_string());
                    }
                }
                KeyCode::Char(ch) if is_ctrl_c_key(ch, event.modifiers) => {
                    display.finish()?;
                    terminal.restore()?;
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "Ctrl-C"));
                }
                KeyCode::Char(ch) if should_insert_key_char(ch, event.modifiers) => {
                    insert_editing_buffer_char(&mut buffer, &mut cursor, ch);
                    materialize_prompt_assistance(&mut buffer, &mut cursor);
                    history.reset();
                }
                KeyCode::Backspace => {
                    if cursor > 0 {
                        cursor -= 1;
                        buffer.remove(cursor);
                        history.reset();
                    }
                }
                KeyCode::Delete => {
                    if cursor < buffer.len() {
                        buffer.remove(cursor);
                        history.reset();
                    }
                }
                KeyCode::Left => cursor = cursor.saturating_sub(1),
                KeyCode::Right => cursor = (cursor + 1).min(buffer.len()),
                KeyCode::Home => cursor = 0,
                KeyCode::End => cursor = buffer.len(),
                KeyCode::Up if use_history => {
                    if let Some(next) = history.previous(&history_snapshot(), &buffer) {
                        buffer = next;
                        cursor = buffer.len();
                    }
                }
                KeyCode::Down if use_history => {
                    if let Some(next) = history.next(&history_snapshot()) {
                        buffer = next;
                        cursor = buffer.len();
                    }
                }
                KeyCode::Tab => {}
                _ => {}
            },
            Event::Resize(_, _) => {}
            _ => {}
        }
        if resized || cursor != previous_cursor || buffer != previous_buffer {
            redraw_input_line(&mut display, prompt, &buffer, cursor, ansi, cases)?;
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FullscreenEditorSession {
    lines: Vec<String>,
    breakpoints: HashSet<i32>,
    editor_state: FullscreenEditorState,
}

impl FullscreenEditorSession {
    pub fn new(lines: Vec<String>) -> Self {
        Self::with_breakpoints(lines, HashSet::new())
    }

    pub fn with_breakpoints(lines: Vec<String>, breakpoints: HashSet<i32>) -> Self {
        let editor = BasicEditor::with_breakpoints(&lines, breakpoints);
        Self::from_editor(&editor)
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn breakpoints(&self) -> &HashSet<i32> {
        &self.breakpoints
    }

    fn from_editor(editor: &BasicEditor) -> Self {
        let lines = editor.lines_as_strings();
        let breakpoints = valid_editor_breakpoints(&lines, &editor.breakpoints);
        Self {
            lines,
            breakpoints,
            editor_state: FullscreenEditorState::from_editor(editor),
        }
    }

    fn into_editor(self) -> BasicEditor {
        let mut editor = BasicEditor::with_breakpoints(&self.lines, self.breakpoints);
        self.editor_state.restore_into(&mut editor);
        editor
    }
}

impl Default for FullscreenEditorSession {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

pub enum FullscreenEditOutcome {
    Apply(FullscreenEditorSession),
    Cancel,
}

fn valid_editor_breakpoints(lines: &[String], breakpoints: &HashSet<i32>) -> HashSet<i32> {
    let valid_lines = lines
        .iter()
        .filter_map(|line| editor_line_number(&line.chars().collect::<Vec<_>>()))
        .collect::<HashSet<_>>();
    breakpoints.intersection(&valid_lines).copied().collect()
}

pub fn edit_fullscreen<F>(
    initial_lines: &[String],
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    mut validate: F,
) -> io::Result<FullscreenEditOutcome>
where
    F: FnMut(&[String]) -> Result<(), String>,
{
    edit_fullscreen_with_idle(initial_lines, ansi, cases, &mut validate, || Ok(()))
}

pub fn edit_fullscreen_with_idle<F, I>(
    initial_lines: &[String],
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    mut validate: F,
    mut idle: I,
) -> io::Result<FullscreenEditOutcome>
where
    F: FnMut(&[String]) -> Result<(), String>,
    I: FnMut() -> io::Result<()>,
{
    edit_fullscreen_session_with_idle(
        FullscreenEditorSession::new(initial_lines.to_vec()),
        ansi,
        cases,
        &mut validate,
        &mut idle,
    )
}

pub fn edit_fullscreen_session_with_idle<F, I>(
    initial_session: FullscreenEditorSession,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    mut validate: F,
    mut idle: I,
) -> io::Result<FullscreenEditOutcome>
where
    F: FnMut(&[String]) -> Result<(), String>,
    I: FnMut() -> io::Result<()>,
{
    if !interactive_terminal() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "full-screen editor requires an interactive terminal",
        ));
    }

    let _guard = FullscreenEditorGuard::enter()?;
    let mut editor = initial_session.into_editor();
    let mut status = BasicEditor::default_help();
    render_fullscreen_editor(&mut editor, ansi, cases, &status)?;

    loop {
        if !poll(Duration::from_millis(30))? {
            idle()?;
            continue;
        }
        match read()? {
            Event::Key(event) => {
                if event.kind == KeyEventKind::Release {
                    continue;
                }
                match event.code {
                    KeyCode::F(12) => {
                        let session = editor.session();
                        match validate(session.lines()) {
                            Ok(()) => return Ok(FullscreenEditOutcome::Apply(session)),
                            Err(message) => {
                                status = format!("Apply failed: {message}");
                            }
                        }
                    }
                    KeyCode::F(3) => {
                        status = if editor.undo() {
                            String::from("Undone")
                        } else {
                            String::from("Nothing to undo")
                        };
                    }
                    KeyCode::F(4) => {
                        status = if editor.redo() {
                            String::from("Redone")
                        } else {
                            String::from("Nothing to redo")
                        };
                    }
                    KeyCode::F(5) => {
                        status = if editor.copy_selection() {
                            String::from("Copied")
                        } else {
                            String::from("No selection")
                        };
                    }
                    KeyCode::F(6) => {
                        status = if editor.paste_clipboard() {
                            String::from("Pasted")
                        } else {
                            String::from("Clipboard empty")
                        };
                    }
                    KeyCode::F(8) => {
                        status = run_editor_replace(&mut editor, ansi, cases, &mut idle)?;
                    }
                    KeyCode::F(7) => {
                        let initial = editor.last_find.clone();
                        let Some(query) = read_editor_prompt(
                            &mut editor,
                            ansi,
                            cases,
                            "Find: ",
                            &initial,
                            &mut idle,
                        )?
                        else {
                            status = editor.default_status();
                            render_fullscreen_editor(&mut editor, ansi, cases, &status)?;
                            continue;
                        };
                        if query.is_empty() {
                            status = String::from("Find text empty");
                            render_fullscreen_editor(&mut editor, ansi, cases, &status)?;
                            continue;
                        }

                        editor.last_find = query.clone();
                        status = match editor.find_next(&query) {
                            Some(EditorFindResult::Found) => String::from("Found"),
                            Some(EditorFindResult::Wrapped) => String::from("Found (wrapped)"),
                            None => String::from("Not found"),
                        };
                    }
                    KeyCode::F(9) => {
                        status = match editor.renumber_visible_lines() {
                            Ok(()) => String::from("Renumbered"),
                            Err(message) => format!("Renum failed: {message}"),
                        };
                    }
                    KeyCode::Esc => return Ok(FullscreenEditOutcome::Cancel),
                    KeyCode::Char(ch) if should_insert_key_char(ch, event.modifiers) => {
                        editor.insert_char(ch);
                        status = editor.default_status();
                    }
                    KeyCode::Enter => {
                        editor.insert_newline();
                        status = editor.default_status();
                    }
                    KeyCode::Tab => {
                        editor.insert_text("  ");
                        status = editor.default_status();
                    }
                    KeyCode::Backspace => {
                        editor.backspace();
                        status = editor.default_status();
                    }
                    KeyCode::Delete => {
                        editor.delete();
                        status = editor.default_status();
                    }
                    KeyCode::Left if event.modifiers.contains(KeyModifiers::SHIFT) => {
                        editor.select_left();
                        status = editor.default_status();
                    }
                    KeyCode::Right if event.modifiers.contains(KeyModifiers::SHIFT) => {
                        editor.select_right();
                        status = editor.default_status();
                    }
                    KeyCode::Up if event.modifiers.contains(KeyModifiers::SHIFT) => {
                        editor.select_up();
                        status = editor.default_status();
                    }
                    KeyCode::Down if event.modifiers.contains(KeyModifiers::SHIFT) => {
                        editor.select_down();
                        status = editor.default_status();
                    }
                    KeyCode::Left => {
                        editor.move_left();
                        status = editor.default_status();
                    }
                    KeyCode::Right => {
                        editor.move_right();
                        status = editor.default_status();
                    }
                    KeyCode::Up => {
                        editor.move_up();
                        status = editor.default_status();
                    }
                    KeyCode::Down => {
                        editor.move_down();
                        status = editor.default_status();
                    }
                    KeyCode::Home if event.modifiers.contains(KeyModifiers::CONTROL) => {
                        editor.move_document_start();
                        status = editor.default_status();
                    }
                    KeyCode::End if event.modifiers.contains(KeyModifiers::CONTROL) => {
                        editor.move_document_end();
                        status = editor.default_status();
                    }
                    KeyCode::Home => {
                        editor.move_home();
                        status = editor.default_status();
                    }
                    KeyCode::End => {
                        editor.move_end();
                        status = editor.default_status();
                    }
                    KeyCode::PageUp => {
                        editor.page_up();
                        status = editor.default_status();
                    }
                    KeyCode::PageDown => {
                        editor.page_down();
                        status = editor.default_status();
                    }
                    _ => {}
                }
            }
            Event::Mouse(event) if EDITOR_MOUSE_CAPTURE => {
                match event.kind {
                    MouseEventKind::ScrollUp => editor.move_up(),
                    MouseEventKind::ScrollDown => editor.move_down(),
                    _ => continue,
                }
                status = editor.default_status();
            }
            Event::Resize(_, _) => {}
            _ => {}
        }
        render_fullscreen_editor(&mut editor, ansi, cases, &status)?;
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DebugTimerInspection {
    target: i32,
    repeat: bool,
    active: bool,
    interval: Duration,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
enum DebugDataInspection {
    #[default]
    Empty,
    Next {
        position: usize,
        line: i32,
        line_item: usize,
        value: String,
    },
    Exhausted {
        position: usize,
        total: usize,
    },
}

impl From<&crate::debugger::DebugDataSnapshot> for DebugDataInspection {
    fn from(data: &crate::debugger::DebugDataSnapshot) -> Self {
        match data {
            crate::debugger::DebugDataSnapshot::Empty => Self::Empty,
            crate::debugger::DebugDataSnapshot::Next {
                position,
                line,
                line_item,
                value,
            } => Self::Next {
                position: *position,
                line: *line,
                line_item: *line_item,
                value: format_debug_value(value),
            },
            crate::debugger::DebugDataSnapshot::Exhausted { position, total } => Self::Exhausted {
                position: *position,
                total: *total,
            },
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct DebugInspectionState {
    variables: HashMap<String, String>,
    arrays: HashMap<String, crate::debugger::DebugArraySummary>,
    err: i32,
    erl: i32,
    timers: HashMap<i32, DebugTimerInspection>,
    data: DebugDataInspection,
}

impl DebugInspectionState {
    fn from_snapshot(snapshot: &crate::debugger::DebugSnapshot) -> Self {
        Self {
            variables: snapshot
                .variables
                .iter()
                .chain(snapshot.array_elements.iter())
                .map(|variable| {
                    (
                        variable.name.to_ascii_uppercase(),
                        format_debug_value(&variable.value),
                    )
                })
                .collect(),
            arrays: snapshot
                .arrays
                .iter()
                .map(|array| (array.name.to_ascii_uppercase(), array.clone()))
                .collect(),
            err: snapshot.err,
            erl: snapshot.erl,
            timers: snapshot
                .timers
                .iter()
                .map(|timer| {
                    (
                        timer.number,
                        DebugTimerInspection {
                            target: timer.target,
                            repeat: timer.repeat,
                            active: timer.active,
                            interval: timer.interval,
                        },
                    )
                })
                .collect(),
            data: DebugDataInspection::from(&snapshot.data),
        }
    }
}

#[derive(Debug, Default, Eq, PartialEq)]
struct DebugPanelChanges {
    variables: HashSet<String>,
    arrays: HashSet<String>,
    state: bool,
    timers: HashSet<i32>,
    data: bool,
}

#[derive(Debug, Default)]
pub(crate) struct DebugInspectionHistory {
    previous: Option<DebugInspectionState>,
    inspector: InspectorState,
    view_keys: DebugViewKeys,
    array_panel: DebugArrayPanel,
}

#[derive(Debug, Default)]
struct DebugArrayPanel {
    active: Option<(ArrayView, crate::debugger::DebugArrayPin)>,
    previous: Option<(ArrayView, crate::debugger::DebugArrayPin)>,
    follow_disabled: bool,
    follow_after_step: bool,
}

impl DebugArrayPanel {
    fn binding(
        access: &dyn crate::debugger::DebugPauseAccess,
        summary: &crate::debugger::DebugArraySummary,
    ) -> Result<crate::debugger::DebugArrayPin, String> {
        // Zero is a valid stored index even under MAT BASE 1.
        access.pin_array_cell(&summary.name, &vec![0; summary.dimensions.len()])
    }

    fn same_binding(
        left: &crate::debugger::DebugArrayPin,
        right: &crate::debugger::DebugArrayPin,
    ) -> bool {
        left.binding == right.binding && left.scope == right.scope
    }

    fn open(
        &mut self,
        summary: crate::debugger::DebugArraySummary,
        access: &dyn crate::debugger::DebugPauseAccess,
    ) -> Result<(), String> {
        let binding = Self::binding(access, &summary)?;
        let view = match self.previous.take() {
            Some((mut view, previous))
                if view.summary().name.eq_ignore_ascii_case(&summary.name)
                    && Self::same_binding(&previous, &binding) =>
            {
                view.reopen(summary);
                view
            }
            _ => ArrayView::new(summary),
        };
        self.active = Some((view, binding));
        Ok(())
    }

    fn close(&mut self) {
        self.previous = self.active.take();
    }

    fn view(&mut self) -> Option<&mut ArrayView> {
        self.active.as_mut().map(|(view, _)| view)
    }

    fn is_open(&self) -> bool {
        self.active.is_some()
    }

    fn is_jumping(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|(view, _)| view.is_jumping())
    }

    fn refresh(
        &mut self,
        snapshot: &crate::debugger::DebugSnapshot,
        access: &dyn crate::debugger::DebugPauseAccess,
        layout: DebugLayout,
    ) -> Option<String> {
        let follow = std::mem::take(&mut self.follow_after_step) && !self.follow_disabled;
        let (view, binding) = self.active.as_mut()?;
        let name = &view.summary().name;
        let current = snapshot
            .arrays
            .iter()
            .find(|summary| summary.name.eq_ignore_ascii_case(name))
            .filter(|summary| {
                Self::binding(access, summary)
                    .is_ok_and(|current| Self::same_binding(binding, &current))
            });
        if let Some(summary) = current {
            // Keep the selection and scroll origin but discard data cached
            // during the previous pause, even if the window did not move.
            view.reopen(summary.clone());
            if follow {
                if let Some(indexes) = access.last_array_write(&summary.name) {
                    view.follow_write(indexes, layout.panel_cols, layout.panel_rows);
                }
            }
            None
        } else {
            let message = format!("{name}() is out of scope");
            self.active = None;
            Some(message)
        }
    }
}

impl DebugInspectionHistory {
    fn changes(&self, snapshot: &crate::debugger::DebugSnapshot) -> DebugPanelChanges {
        let Some(previous) = &self.previous else {
            return DebugPanelChanges::default();
        };
        let current = DebugInspectionState::from_snapshot(snapshot);
        DebugPanelChanges {
            variables: current
                .variables
                .iter()
                .filter(|(name, value)| previous.variables.get(*name) != Some(*value))
                .map(|(name, _)| name.clone())
                .collect(),
            arrays: current
                .arrays
                .iter()
                .filter(|(name, value)| previous.arrays.get(*name) != Some(*value))
                .map(|(name, _)| name.clone())
                .collect(),
            state: (current.err, current.erl) != (previous.err, previous.erl),
            timers: current
                .timers
                .iter()
                .filter(|(number, value)| previous.timers.get(number) != Some(*value))
                .map(|(number, _)| *number)
                .collect(),
            data: current.data != previous.data,
        }
    }

    fn remember(&mut self, snapshot: &crate::debugger::DebugSnapshot) {
        self.previous = Some(DebugInspectionState::from_snapshot(snapshot));
    }
}

pub fn debug_fullscreen(
    lines: &[String],
    breakpoints: &mut HashSet<i32>,
    snapshot: &crate::debugger::DebugSnapshot,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
) -> io::Result<crate::debugger::DebugAction> {
    debug_fullscreen_with_idle(lines, breakpoints, snapshot, ansi, cases, || Ok(()))
}

pub fn debug_fullscreen_with_idle<I>(
    lines: &[String],
    breakpoints: &mut HashSet<i32>,
    snapshot: &crate::debugger::DebugSnapshot,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    idle: I,
) -> io::Result<crate::debugger::DebugAction>
where
    I: FnMut() -> io::Result<()>,
{
    let terminal = DebugTerminalSession::new();
    let mut inspector = InspectorState::default();
    let mut view_keys = DebugViewKeys::default();
    let mut snapshot = snapshot.clone();
    let mut access = ReadOnlyDebugPauseAccess(idle);
    debug_fullscreen_with_idle_and_changes(
        lines,
        breakpoints,
        &mut snapshot,
        ansi,
        cases,
        &terminal,
        &mut DebugPanelChanges::default(),
        &mut inspector,
        &mut access,
        &mut view_keys,
        &mut DebugArrayPanel::default(),
    )
}

struct ReadOnlyDebugPauseAccess<I>(I);

impl<I: FnMut() -> io::Result<()>> crate::debugger::DebugPauseAccess
    for ReadOnlyDebugPauseAccess<I>
{
    fn idle(&mut self) -> io::Result<()> {
        (self.0)()
    }

    fn set_variable(
        &mut self,
        _: &crate::debugger::DebugEditTarget,
        _: crate::debugger::DebugValue,
    ) -> Result<crate::debugger::DebugSnapshot, String> {
        Err("This debugger session is read-only".into())
    }
}

pub(crate) fn debug_fullscreen_editable_with_history(
    snapshot: &crate::debugger::DebugSnapshot,
    breakpoints: &mut HashSet<i32>,
    ansi: bool,
    terminal: &DebugTerminalSession,
    history: &mut DebugInspectionHistory,
    access: &mut dyn crate::debugger::DebugPauseAccess,
) -> io::Result<crate::debugger::DebugAction> {
    let mut changes = history.changes(snapshot);
    let lines = &snapshot.source_lines;
    let mut snapshot = snapshot.clone();
    history.inspector.set_editable(true);
    let result = debug_fullscreen_with_idle_and_changes(
        lines,
        breakpoints,
        &mut snapshot,
        ansi,
        None,
        terminal,
        &mut changes,
        &mut history.inspector,
        access,
        &mut history.view_keys,
        &mut history.array_panel,
    );
    if matches!(result, Ok(crate::debugger::DebugAction::Restart)) {
        // Keep pins, folding and inspector navigation, but not comparisons
        // against values belonging to the execution we are abandoning.
        history.previous = None;
        history.array_panel = DebugArrayPanel {
            follow_disabled: history.array_panel.follow_disabled,
            ..DebugArrayPanel::default()
        };
    } else if result.is_ok() {
        history.remember(&snapshot);
    }
    result
}

fn debug_fullscreen_with_idle_and_changes(
    lines: &[String],
    breakpoints: &mut HashSet<i32>,
    snapshot: &mut crate::debugger::DebugSnapshot,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    terminal: &DebugTerminalSession,
    changes: &mut DebugPanelChanges,
    inspector: &mut InspectorState,
    access: &mut dyn crate::debugger::DebugPauseAccess,
    view_keys: &mut DebugViewKeys,
    array_panel: &mut DebugArrayPanel,
) -> io::Result<crate::debugger::DebugAction> {
    if !interactive_terminal() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "integrated debugger requires an interactive terminal",
        ));
    }

    let _runtime_raw_suspend = suspend_runtime_raw_mode()?;
    let guard = terminal.enter_pause()?;
    let mut status_message = array_panel.refresh(
        snapshot,
        access,
        terminal_debug_layout(array_panel.is_open()),
    );
    let mut editor = BasicEditor::with_breakpoints(lines, breakpoints.clone());
    if let Some(line_index) = editor
        .lines
        .iter()
        .position(|line| editor_line_number(line) == Some(snapshot.location.line))
    {
        editor.cursor_line = line_index;
        let (cols, rows) = size().unwrap_or((80, 24));
        let layout = debug_layout(cols as usize, rows as usize, array_panel.is_open());
        if let Some(statement_col) = reveal_debug_statement(
            &mut editor,
            line_index,
            snapshot.location.statement,
            snapshot.location.source_span.as_ref(),
            layout.code_cols,
            true,
        ) {
            editor.cursor_col = statement_col;
        } else {
            editor.cursor_col = 0;
        }
        editor.top_line = line_index.saturating_sub(layout.code_rows / 2);
    }

    let mut navigation = DebugCodeSelection::new(&access.statement_targets());
    navigation.sync_line(
        editor.current_line_number(),
        snapshot.location.source_span.as_ref(),
    );
    let mut output_visible = false;
    let mut edit_paste = DebugEditPasteGuard::default();
    inspector.refresh_cell_pins(access);
    render_fullscreen_debugger(
        &mut editor,
        snapshot,
        ansi,
        cases,
        status_message.as_deref(),
        inspector,
        changes,
        &navigation,
        array_panel,
        access,
    )?;

    loop {
        if interrupt_requested() {
            clear_interrupt_requested();
            *breakpoints = editor.breakpoints;
            let action = crate::debugger::DebugAction::Abort;
            guard.finish(action)?;
            return Ok(action);
        }
        if !poll(Duration::from_millis(30))? {
            access.idle()?;
            continue;
        }
        match read()? {
            Event::Key(event) => {
                if !view_keys.accepts_with_edit(event, inspector.is_editing()) {
                    continue;
                }
                let layout = terminal_debug_layout(array_panel.is_open());
                let array_focused =
                    inspector.focused && layout.has_inspector() && array_panel.is_open();
                let array_jumping = array_focused && array_panel.is_jumping();
                let array_receives_key = array_focused
                    && (array_jumping || !matches!(event.code, KeyCode::Tab | KeyCode::BackTab));
                let action = if output_visible
                    || inspector.is_editing()
                    || array_jumping
                    || (array_focused && event.code == KeyCode::Esc)
                {
                    None
                } else {
                    debug_action_for_panel(event.code, event.modifiers, inspector.focused)
                };
                if let Some(action) = action {
                    if is_debugger_ctrl_c(event.code, event.modifiers) {
                        clear_interrupt_requested();
                    }
                    *breakpoints = editor.breakpoints;
                    guard.finish(action)?;
                    array_panel.follow_after_step = matches!(
                        action,
                        crate::debugger::DebugAction::StepInto
                            | crate::debugger::DebugAction::StepOver
                            | crate::debugger::DebugAction::StepOut
                    );
                    return Ok(action);
                } else if let Some(view) = array_panel.view().filter(|_| array_receives_key) {
                    if is_debugger_ctrl_c(event.code, event.modifiers) {
                        clear_interrupt_requested();
                        *breakpoints = editor.breakpoints;
                        let action = crate::debugger::DebugAction::Abort;
                        guard.finish(action)?;
                        return Ok(action);
                    }
                    status_message = None;
                    match view.handle_key(event, layout.panel_cols, layout.panel_rows) {
                        ArrayViewAction::Stay => {}
                        ArrayViewAction::Close => array_panel.close(),
                        ArrayViewAction::ToggleFollow => {
                            array_panel.follow_disabled = !array_panel.follow_disabled;
                        }
                        ArrayViewAction::JumpToWrite => {
                            let indexes = access.last_array_write(&view.summary().name);
                            view.jump_to_write(indexes, layout.panel_cols, layout.panel_rows);
                        }
                        ArrayViewAction::TogglePin(indexes) => {
                            let name = &view.summary().name;
                            match access.pin_array_cell(name, &indexes) {
                                Ok(pin) => {
                                    let pinned = inspector.toggle_cell_pin(pin, access);
                                    view.set_message(if pinned {
                                        "Cell pinned"
                                    } else {
                                        "Cell unpinned"
                                    });
                                }
                                Err(message) => view.set_message(message),
                            }
                        }
                    }
                } else if inspector.is_editing() {
                    // Editing is a subview of this same synchronous pause. No
                    // execution key, panel navigation or output toggle escapes it.
                    if is_debugger_ctrl_c(event.code, event.modifiers) {
                        clear_interrupt_requested();
                        *breakpoints = editor.breakpoints;
                        let action = crate::debugger::DebugAction::Abort;
                        guard.finish(action)?;
                        return Ok(action);
                    }
                    if layout.has_inspector() || event.code == KeyCode::Esc {
                        if let Some((target, value)) = inspector.handle_edit_key(event) {
                            match access.set_variable(&target, value) {
                                Ok(updated) => {
                                    record_debug_edit_changes(changes, snapshot, &updated);
                                    *snapshot = updated;
                                    inspector.edit_committed();
                                    inspector.refresh_cell_pins(access);
                                }
                                Err(message) => inspector.edit_failed(message),
                            }
                        }
                    }
                    status_message = None;
                } else if debug_toggles_output(
                    event.code,
                    event.modifiers,
                    inspector.focused,
                    output_visible,
                ) {
                    output_visible = !output_visible;
                    guard.set_output_visible(output_visible)?;
                    status_message = None;
                } else if output_visible {
                    match debug_output_key(event.code, event.modifiers) {
                        DebugOutputKey::Return => {
                            guard.set_output_visible(false)?;
                            output_visible = false;
                            status_message = None;
                        }
                        DebugOutputKey::Abort => {
                            clear_interrupt_requested();
                            *breakpoints = editor.breakpoints;
                            let action = crate::debugger::DebugAction::Abort;
                            guard.finish(action)?;
                            return Ok(action);
                        }
                        DebugOutputKey::Ignore => {}
                    }
                } else {
                    status_message = None;
                    if matches!(event.code, KeyCode::Tab | KeyCode::BackTab) {
                        inspector.focused = layout.has_inspector() && !inspector.focused;
                        if array_panel.is_open() && !inspector.focused {
                            reveal_debug_selection(&mut editor, &navigation, layout.code_cols);
                        }
                    } else if inspector.focused {
                        if event.code == KeyCode::Enter && event.modifiers.is_empty() {
                            let summary = inspector.open_array(
                                snapshot,
                                changes,
                                layout.panel_cols,
                                layout.panel_rows,
                            );
                            if let Some(summary) = summary {
                                status_message = array_panel.open(summary, access).err();
                                if array_panel.is_open()
                                    && editor.current_line_number() == Some(snapshot.location.line)
                                {
                                    let cursor_line = editor.cursor_line;
                                    reveal_debug_statement(
                                        &mut editor,
                                        cursor_line,
                                        snapshot.location.statement,
                                        snapshot.location.source_span.as_ref(),
                                        terminal_debug_layout(true).code_cols,
                                        false,
                                    );
                                }
                            } else {
                                inspector.begin_edit(
                                    snapshot,
                                    changes,
                                    layout.panel_cols,
                                    layout.panel_rows,
                                );
                            }
                        } else {
                            inspector.handle_key(
                                event.code,
                                snapshot,
                                changes,
                                layout.panel_cols,
                                layout.panel_rows,
                            );
                        }
                    } else {
                        let mut reveal_selection = false;
                        match event.code {
                            KeyCode::F(2) => {
                                let message = match editor.toggle_breakpoint() {
                                    Ok((true, line)) => format!("Breakpoint set at {line}"),
                                    Ok((false, line)) => format!("Breakpoint cleared at {line}"),
                                    Err(message) => format!("Breakpoint failed: {message}"),
                                };
                                status_message = Some(message);
                                *breakpoints = editor.breakpoints.clone();
                            }
                            KeyCode::F(3) if event.modifiers.is_empty() => {
                                let result = navigation.selected().map_or_else(
                                    || Err("Select a complete executable statement".to_string()),
                                    |target| access.set_next(target),
                                );
                                match result {
                                    Ok(updated) => {
                                        *snapshot = updated;
                                        navigation.replace_targets(&access.statement_targets());
                                        status_message = Some("Next statement set".into());
                                        reveal_selection = true;
                                    }
                                    Err(message) => {
                                        status_message =
                                            Some(format!("Cannot set next: {message}"));
                                    }
                                }
                            }
                            KeyCode::Up => {
                                editor.move_up();
                                reveal_selection = true;
                            }
                            KeyCode::Down => {
                                editor.move_down();
                                reveal_selection = true;
                            }
                            KeyCode::Left if event.modifiers.contains(KeyModifiers::CONTROL) => {
                                editor.scroll_debug_left();
                            }
                            KeyCode::Right if event.modifiers.contains(KeyModifiers::CONTROL) => {
                                let view_line_len = debug_viewed_line_len(&editor, snapshot);
                                editor.scroll_debug_right(layout.code_cols, view_line_len);
                            }
                            KeyCode::Left | KeyCode::Right => {
                                navigation.move_on_line(event.code == KeyCode::Right);
                                reveal_selection = true;
                            }
                            KeyCode::Home => {
                                editor.move_document_start();
                                reveal_selection = true;
                            }
                            KeyCode::End => {
                                editor.move_document_end();
                                reveal_selection = true;
                            }
                            KeyCode::PageUp => {
                                editor.page_up();
                                reveal_selection = true;
                            }
                            KeyCode::PageDown => {
                                editor.page_down();
                                reveal_selection = true;
                            }
                            _ => {}
                        }
                        navigation.sync_line(editor.current_line_number(), None);
                        if reveal_selection {
                            reveal_debug_selection(&mut editor, &navigation, layout.code_cols);
                        }
                    }
                }
            }
            Event::Resize(cols, rows) => {
                let layout = debug_layout(cols as usize, rows as usize, array_panel.is_open());
                if editor.current_line_number() == Some(snapshot.location.line) {
                    let cursor_line = editor.cursor_line;
                    reveal_debug_statement(
                        &mut editor,
                        cursor_line,
                        snapshot.location.statement,
                        snapshot.location.source_span.as_ref(),
                        layout.code_cols,
                        false,
                    );
                }
                if !layout.has_inspector() && !inspector.is_editing() {
                    inspector.focused = false;
                }
                if !inspector.focused {
                    reveal_debug_selection(&mut editor, &navigation, layout.code_cols);
                }
                status_message = None;
            }
            Event::Paste(text) => {
                let layout = terminal_debug_layout(array_panel.is_open());
                if !output_visible && layout.has_inspector() {
                    if inspector.focused {
                        if let Some(view) = array_panel.view() {
                            view.handle_paste(&text);
                        }
                    }
                    if inspector.is_editing() {
                        inspector.handle_edit_paste(&text);
                    }
                }
            }
            _ => {}
        }
        edit_paste.set_enabled(
            inspector.is_editing() || (inspector.focused && array_panel.is_jumping()),
        )?;
        if !output_visible {
            render_fullscreen_debugger(
                &mut editor,
                snapshot,
                ansi,
                cases,
                status_message.as_deref(),
                inspector,
                changes,
                &navigation,
                array_panel,
                access,
            )?;
        }
    }
}

/// Bracketed paste keeps pasted newlines and escape sequences inside the value
/// buffer instead of interpreting them as debugger commands.
#[derive(Default)]
struct DebugEditPasteGuard {
    enabled: bool,
    unsupported: bool,
}

impl DebugEditPasteGuard {
    fn set_enabled(&mut self, enabled: bool) -> io::Result<()> {
        self.set_enabled_with(enabled, |enabled| {
            if enabled {
                execute!(io::stdout(), crossterm::event::EnableBracketedPaste)
            } else {
                execute!(io::stdout(), crossterm::event::DisableBracketedPaste)
            }
        })
    }

    fn set_enabled_with(
        &mut self,
        enabled: bool,
        mut perform: impl FnMut(bool) -> io::Result<()>,
    ) -> io::Result<()> {
        if !self.unsupported && self.enabled != enabled {
            match perform(enabled) {
                Ok(()) => self.enabled = enabled,
                // The legacy Windows console has no bracketed-paste command.
                // That optional capability must not prevent keyboard editing.
                Err(error) if enabled && error.kind() == io::ErrorKind::Unsupported => {
                    self.unsupported = true;
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

impl Drop for DebugEditPasteGuard {
    fn drop(&mut self) {
        let _ = self.set_enabled(false);
    }
}

fn record_debug_edit_changes(
    changes: &mut DebugPanelChanges,
    before: &crate::debugger::DebugSnapshot,
    after: &crate::debugger::DebugSnapshot,
) {
    let history = DebugInspectionHistory {
        previous: Some(DebugInspectionState::from_snapshot(before)),
        ..DebugInspectionHistory::default()
    };
    let edited = history.changes(after);
    // Preserve highlights from the last BASIC instruction, adding the values
    // changed by the user. The next pause uses the committed snapshot as baseline.
    changes.variables.extend(edited.variables);
    changes.arrays.extend(edited.arrays);
}

#[derive(Debug, Default)]
struct DebugViewKeys {
    f3_down: bool,
    f9_down: bool,
    f4_down: bool,
    escape_down: bool,
    tab_down: bool,
    enter_down: bool,
    space_down: bool,
}

impl DebugViewKeys {
    fn accepts_with_edit(&mut self, event: KeyEvent, editing: bool) -> bool {
        let accepted = self.accepts(event);
        accepted
            || (editing && event.code == KeyCode::Char(' ') && event.kind != KeyEventKind::Release)
    }

    fn accepts(&mut self, event: KeyEvent) -> bool {
        let down = match event.code {
            KeyCode::F(3) => &mut self.f3_down,
            KeyCode::F(4) => &mut self.f4_down,
            KeyCode::F(9) => &mut self.f9_down,
            KeyCode::Esc => &mut self.escape_down,
            KeyCode::Tab | KeyCode::BackTab => &mut self.tab_down,
            KeyCode::Enter => &mut self.enter_down,
            KeyCode::Char(' ') => &mut self.space_down,
            _ => return event.kind != KeyEventKind::Release,
        };
        let was_down = *down;
        *down = event.kind != KeyEventKind::Release;
        // Crossterm's Windows backend reports repeated key-downs as Press,
        // followed by Release. Legacy Unix terminals report only Press, so
        // they must still accept separate presses without waiting for key-up.
        event.kind == KeyEventKind::Press && !(cfg!(windows) && was_down)
    }
}

#[derive(Debug, Eq, PartialEq)]
enum DebugOutputKey {
    Return,
    Abort,
    Ignore,
}

fn debug_output_key(code: KeyCode, modifiers: KeyModifiers) -> DebugOutputKey {
    if is_debugger_ctrl_c(code, modifiers) {
        DebugOutputKey::Abort
    } else if code == KeyCode::Esc {
        DebugOutputKey::Return
    } else {
        DebugOutputKey::Ignore
    }
}

fn debug_toggles_output(
    code: KeyCode,
    modifiers: KeyModifiers,
    inspector_focused: bool,
    output_visible: bool,
) -> bool {
    code == KeyCode::F(4) && modifiers.is_empty() && (output_visible || !inspector_focused)
}

fn debug_action_for_panel(
    code: KeyCode,
    modifiers: KeyModifiers,
    inspector_focused: bool,
) -> Option<crate::debugger::DebugAction> {
    use crate::debugger::DebugAction;
    debug_action_for_key(code, modifiers).filter(|action| {
        !inspector_focused
            || matches!(
                action,
                DebugAction::StepInto
                    | DebugAction::StepOver
                    | DebugAction::StepOut
                    | DebugAction::Abort
            )
    })
}

fn debug_action_for_key(
    code: KeyCode,
    modifiers: KeyModifiers,
) -> Option<crate::debugger::DebugAction> {
    use crate::debugger::DebugAction;
    match code {
        KeyCode::F(1) | KeyCode::F(5) => Some(DebugAction::Continue),
        KeyCode::F(6) => Some(DebugAction::StepInto),
        KeyCode::F(7) => Some(DebugAction::StepOver),
        KeyCode::F(8) => Some(DebugAction::StepOut),
        KeyCode::F(9) if modifiers.is_empty() => Some(DebugAction::Restart),
        KeyCode::Char('c' | 'C') if modifiers.contains(KeyModifiers::CONTROL) => {
            Some(DebugAction::Abort)
        }
        KeyCode::Esc => Some(DebugAction::Abort),
        _ => None,
    }
}

fn is_debugger_ctrl_c(code: KeyCode, modifiers: KeyModifiers) -> bool {
    matches!(code, KeyCode::Char('c' | 'C')) && modifiers.contains(KeyModifiers::CONTROL)
}

fn debug_location_status(snapshot: &crate::debugger::DebugSnapshot) -> String {
    let source = &snapshot.location.source;
    let (_, code) = split_line_number(source).unwrap_or(("", source));
    let label = crate::labels::label_definition(code)
        .map(|name| format!(" ({name})"))
        .unwrap_or_default();
    let location = format!(
        "Ln {}{label} Stmt {}",
        snapshot.location.line,
        snapshot.location.statement + 1
    );
    match snapshot
        .location
        .source_path
        .as_deref()
        .and_then(Path::file_name)
    {
        Some(filename) => {
            let filename = filename.to_string_lossy().replace(char::is_control, "?");
            format!("{filename} | {location}")
        }
        None => location,
    }
}

fn debug_status(
    snapshot: &crate::debugger::DebugSnapshot,
    has_inspector: bool,
    inspector: &InspectorState,
    array_visible: bool,
    width: usize,
) -> String {
    if inspector.is_editing() {
        let actions = if has_inspector {
            "EDIT | Enter Apply Esc Cancel"
        } else {
            "Resize to edit | Esc Cancel"
        };
        if actions.chars().count() > width {
            return if has_inspector {
                "Enter OK Esc"
            } else {
                "Resize | Esc"
            }
            .into();
        }
        return match inspector.edit_status() {
            Some(message) => format!("{actions} | {message}"),
            None => actions.into(),
        };
    }
    let location = debug_location_status(snapshot);
    let reason = debug_pause_reason_label(snapshot.reason);
    if array_visible && inspector.focused {
        let keys = "ARRAY | Tab Code F6/F7/F8 Step Esc Arrays";
        let full = format!("{reason} | {location} | {keys}");
        return if full.chars().count() <= width {
            full
        } else {
            keys.into()
        };
    }
    let tab = if array_visible {
        "Tab Array "
    } else if has_inspector {
        "Tab Inspect "
    } else {
        ""
    };
    let focus = if has_inspector && inspector.focused {
        let hint = inspector.status_hint();
        let hint = if hint.is_empty() {
            String::new()
        } else {
            format!("{hint} ")
        };
        let inspect =
            format!("INSPECT | Tab Code {hint}↑↓←→ PgUp/PgDn Scroll F6/F7/F8 Step Esc Abort");
        let full = format!("{reason} | {location} | {inspect}");
        for status in [
            full,
            inspect,
            format!("INSPECT | Tab Code {hint}↑↓←→ F6/F7/F8 Step Esc"),
            format!("Tab Code F6/F7/F8 Step Esc"),
            format!("Tab Code {hint}Esc"),
        ] {
            if status.chars().count() <= width {
                return status;
            }
        }
        return String::from("Tab Code Esc");
    } else {
        format!("CODE | {tab}F2 Break")
    };
    let full = format!(
        "{reason} | {location} | {focus} | F3 Set next F4 Output F5 Go F6 Into F7 Over F8 Out F9 Restart Esc Abort"
    );
    if full.chars().count() <= width {
        return full;
    }
    let compact_actions = "F2 Brk F3 Set F4 Out F5 Go F6/F7/F8 Step F9 Restart Esc";
    for status in [
        format!("{location} | CODE | {tab}{compact_actions}"),
        format!("{location} | {tab}F2 Brk F3 Set F4 Out F5 Go F6/7/8 F9 Rst Esc"),
        format!("{location} | {tab}F3 Set F5 Go F6/7/8 F9 Rst Esc"),
        format!("{tab}F3 Set F9 Rst Esc"),
    ] {
        if status.chars().count() <= width {
            return status;
        }
    }
    "Esc".into()
}

fn debug_status_message(snapshot: &crate::debugger::DebugSnapshot, message: &str) -> String {
    format!(
        "{} | {} | {message}",
        debug_pause_reason_label(snapshot.reason),
        debug_location_status(snapshot)
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DebugTerminalOperation {
    EnableRawMode,
    EnterAlternateScreen,
    ShowCursor,
    LeaveAlternateScreen,
    DisableRawMode,
}

#[derive(Debug)]
enum DebugTerminalBackend {
    Real,
    #[cfg(test)]
    Recording(Rc<RefCell<Vec<DebugTerminalOperation>>>),
}

impl DebugTerminalBackend {
    fn perform(&self, operation: DebugTerminalOperation) -> io::Result<()> {
        #[cfg(test)]
        if let Self::Recording(operations) = self {
            operations.borrow_mut().push(operation);
            return Ok(());
        }

        let mut stdout = io::stdout();
        match operation {
            DebugTerminalOperation::EnableRawMode => enable_raw_mode(),
            DebugTerminalOperation::EnterAlternateScreen => {
                execute!(stdout, EnterAlternateScreen)
            }
            DebugTerminalOperation::ShowCursor => execute!(stdout, Show),
            DebugTerminalOperation::LeaveAlternateScreen => {
                execute!(stdout, LeaveAlternateScreen)
            }
            DebugTerminalOperation::DisableRawMode => disable_raw_mode(),
        }
    }
}

#[derive(Debug)]
struct DebugTerminalInner {
    alternate_screen: Cell<bool>,
    debugger_raw_mode: Cell<bool>,
    cursor_needs_show: Cell<bool>,
    backend: DebugTerminalBackend,
}

impl DebugTerminalInner {
    fn perform(&self, operation: DebugTerminalOperation) -> io::Result<()> {
        self.backend.perform(operation)
    }

    fn restore(&self) -> io::Result<()> {
        let mut first_error = None;
        if self.cursor_needs_show.get() || self.alternate_screen.get() {
            let show_result = self.perform(DebugTerminalOperation::ShowCursor);
            if show_result.is_ok() {
                self.cursor_needs_show.set(false);
            }
            remember_terminal_error(&mut first_error, show_result);
        }
        if self.alternate_screen.get() {
            let leave_result = self.perform(DebugTerminalOperation::LeaveAlternateScreen);
            if leave_result.is_ok() {
                self.alternate_screen.set(false);
            }
            remember_terminal_error(&mut first_error, leave_result);
        }
        if self.debugger_raw_mode.get() {
            let disable_result = self.perform(DebugTerminalOperation::DisableRawMode);
            if disable_result.is_ok() {
                self.debugger_raw_mode.set(false);
            }
            remember_terminal_error(&mut first_error, disable_result);
        }
        first_error.map_or(Ok(()), Err)
    }
}

impl Drop for DebugTerminalInner {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// Terminal state shared by the interactive debugger and the interpreter.
///
/// The alternate screen can remain visible while a silent step executes, but
/// the debugger's raw keyboard mode is always disabled before BASIC resumes.
#[derive(Clone, Debug)]
pub(crate) struct DebugTerminalSession {
    inner: Rc<DebugTerminalInner>,
}

impl DebugTerminalSession {
    pub(crate) fn new() -> Self {
        Self {
            inner: Rc::new(DebugTerminalInner {
                alternate_screen: Cell::new(false),
                debugger_raw_mode: Cell::new(false),
                cursor_needs_show: Cell::new(false),
                backend: DebugTerminalBackend::Real,
            }),
        }
    }

    #[cfg(test)]
    fn recording() -> (Self, Rc<RefCell<Vec<DebugTerminalOperation>>>) {
        let operations = Rc::new(RefCell::new(Vec::new()));
        let session = Self {
            inner: Rc::new(DebugTerminalInner {
                alternate_screen: Cell::new(false),
                debugger_raw_mode: Cell::new(false),
                cursor_needs_show: Cell::new(false),
                backend: DebugTerminalBackend::Recording(operations.clone()),
            }),
        };
        (session, operations)
    }

    #[cfg(test)]
    pub(crate) fn recording_for_test() -> Self {
        Self::recording().0
    }

    #[cfg(test)]
    pub(crate) fn resume_action_for_test(&self, action: crate::debugger::DebugAction) {
        self.enter_pause().unwrap().finish(action).unwrap();
    }

    #[cfg(test)]
    pub(crate) fn alternate_screen_active_for_test(&self) -> bool {
        self.inner.alternate_screen.get()
    }

    #[cfg(test)]
    pub(crate) fn primary_screen_restored_for_test(&self) -> bool {
        !self.inner.alternate_screen.get() && !self.inner.debugger_raw_mode.get()
    }

    fn enter_pause(&self) -> io::Result<DebugTerminalPauseGuard> {
        if self.inner.debugger_raw_mode.get() {
            return Err(io::Error::new(
                io::ErrorKind::Other,
                "debugger terminal is already paused",
            ));
        }

        self.inner.perform(DebugTerminalOperation::EnableRawMode)?;
        self.inner.debugger_raw_mode.set(true);

        if !self.inner.alternate_screen.get() {
            if let Err(err) = self
                .inner
                .perform(DebugTerminalOperation::EnterAlternateScreen)
            {
                let disable_result = self.inner.perform(DebugTerminalOperation::DisableRawMode);
                if disable_result.is_ok() {
                    self.inner.debugger_raw_mode.set(false);
                }
                return Err(err);
            }
            self.inner.alternate_screen.set(true);
        }
        self.inner.cursor_needs_show.set(true);

        Ok(DebugTerminalPauseGuard {
            terminal: self.clone(),
            active: true,
        })
    }

    /// Restores the primary screen before BASIC performs observable I/O.
    /// Returns true only for the transition that actually revealed it.
    pub(crate) fn reveal_runtime_console(&self) -> io::Result<bool> {
        if !self.inner.alternate_screen.get() {
            if self.inner.cursor_needs_show.get() {
                if let Err(err) = self.inner.perform(DebugTerminalOperation::ShowCursor) {
                    let _ = self.inner.restore();
                    return Err(err);
                }
                self.inner.cursor_needs_show.set(false);
            }
            return Ok(false);
        }
        if self.inner.debugger_raw_mode.get() {
            return Err(io::Error::new(
                io::ErrorKind::Other,
                "cannot reveal the runtime console while the debugger is paused",
            ));
        }

        let mut first_error = None;
        let show_result = self.inner.perform(DebugTerminalOperation::ShowCursor);
        if show_result.is_ok() {
            self.inner.cursor_needs_show.set(false);
        }
        remember_terminal_error(&mut first_error, show_result);
        let leave_result = self
            .inner
            .perform(DebugTerminalOperation::LeaveAlternateScreen);
        if leave_result.is_ok() {
            self.inner.alternate_screen.set(false);
        }
        remember_terminal_error(&mut first_error, leave_result);
        if let Some(err) = first_error {
            let _ = self.inner.restore();
            Err(err)
        } else {
            Ok(true)
        }
    }

    fn finish_pause(&self, keep_alternate_screen: bool) -> io::Result<()> {
        let mut first_error = None;
        let show_result = self.inner.perform(DebugTerminalOperation::ShowCursor);
        if show_result.is_ok() {
            self.inner.cursor_needs_show.set(false);
        }
        remember_terminal_error(&mut first_error, show_result);
        if !keep_alternate_screen && self.inner.alternate_screen.get() {
            let leave_result = self
                .inner
                .perform(DebugTerminalOperation::LeaveAlternateScreen);
            if leave_result.is_ok() {
                self.inner.alternate_screen.set(false);
            }
            remember_terminal_error(&mut first_error, leave_result);
        }
        if self.inner.debugger_raw_mode.get() {
            let disable_result = self.inner.perform(DebugTerminalOperation::DisableRawMode);
            if disable_result.is_ok() {
                self.inner.debugger_raw_mode.set(false);
            }
            remember_terminal_error(&mut first_error, disable_result);
        }
        first_error.map_or(Ok(()), Err)
    }
}

fn remember_terminal_error(first_error: &mut Option<io::Error>, result: io::Result<()>) {
    if first_error.is_none() {
        if let Err(err) = result {
            *first_error = Some(err);
        }
    }
}

fn debug_action_keeps_alternate_screen(action: crate::debugger::DebugAction) -> bool {
    matches!(
        action,
        crate::debugger::DebugAction::StepInto
            | crate::debugger::DebugAction::StepOver
            | crate::debugger::DebugAction::StepOut
            | crate::debugger::DebugAction::Restart
    )
}

struct DebugTerminalPauseGuard {
    terminal: DebugTerminalSession,
    active: bool,
}

impl DebugTerminalPauseGuard {
    /// Switch views inside the same pause: keep raw input owned by the
    /// debugger, leave BASIC suspended, and never print into its output.
    fn set_output_visible(&self, visible: bool) -> io::Result<()> {
        let inner = &self.terminal.inner;
        if !inner.debugger_raw_mode.get() {
            return Err(io::Error::new(
                io::ErrorKind::Other,
                "output inspection requires a paused debugger",
            ));
        }
        if inner.alternate_screen.get() == !visible {
            return Ok(());
        }
        if visible {
            inner.perform(DebugTerminalOperation::ShowCursor)?;
            inner.cursor_needs_show.set(false);
            inner.perform(DebugTerminalOperation::LeaveAlternateScreen)?;
            inner.alternate_screen.set(false);
        } else {
            inner.perform(DebugTerminalOperation::EnterAlternateScreen)?;
            inner.alternate_screen.set(true);
            inner.cursor_needs_show.set(true);
        }
        // On any error the enclosing pause guard still restores the terminal.
        Ok(())
    }

    fn finish(mut self, action: crate::debugger::DebugAction) -> io::Result<()> {
        self.terminal
            .finish_pause(debug_action_keeps_alternate_screen(action))?;
        self.active = false;
        Ok(())
    }
}

impl Drop for DebugTerminalPauseGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = self.terminal.inner.restore();
        }
    }
}

const EDITOR_MOUSE_CAPTURE: bool = cfg!(target_os = "macos");

struct FullscreenEditorGuard;

impl FullscreenEditorGuard {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let guard = Self;
        let mut stdout = io::stdout().lock();
        execute!(stdout, EnterAlternateScreen)?;
        if EDITOR_MOUSE_CAPTURE {
            // Normal mouse tracking includes the wheel. SGR extends the coordinate range.
            stdout.write_all(b"\x1b[?1000h\x1b[?1006h")?;
            stdout.flush()?;
        }
        Ok(guard)
    }
}

impl Drop for FullscreenEditorGuard {
    fn drop(&mut self) {
        let mut stdout = io::stdout().lock();
        if EDITOR_MOUSE_CAPTURE {
            let _ = stdout.write_all(b"\x1b[?1006l\x1b[?1000l");
        }
        let _ = execute!(stdout, Show, LeaveAlternateScreen);
        let _ = disable_raw_mode();
    }
}

const MAX_UNDO_STEPS: usize = 200;
const SELECTION_STYLE: &str = "\x1b[7m";
const SELECTION_END_STYLE: &str = "\x1b[27m";
const STATUS_BAR_STYLE: &str = "\x1b[30m\x1b[48;5;250m";
const STATUS_KEY_STYLE: &str = "\x1b[38;5;21m";
const STATUS_KEY_END_STYLE: &str = STATUS_BAR_STYLE;
const DEBUG_BREAKPOINT_STYLE: &str = "\x1b[1m\x1b[31m";
const DEBUG_EXECUTION_DOT_DARK_STYLE: &str = "\x1b[1m\x1b[38;5;41m";
const DEBUG_EXECUTION_DOT_LIGHT_STYLE: &str = "\x1b[1m\x1b[38;5;41m";
const DEBUG_EXECUTION_ARROW_DARK_STYLE: &str = "\x1b[1m\x1b[38;5;226m";
const DEBUG_EXECUTION_ARROW_LIGHT_STYLE: &str = "\x1b[1m\x1b[38;5;202m";
const DEBUG_CURRENT_LINE_DARK_STYLE: &str = "\x1b[48;5;236m";
const DEBUG_CURRENT_LINE_LIGHT_STYLE: &str = "\x1b[48;5;254m";
const DEBUG_PANEL_HEADER_STYLE: &str = "\x1b[1m\x1b[38;5;45m";
const DEBUG_PANEL_CHANGED_DARK_STYLE: &str = "\x1b[1m\x1b[38;5;226m";
const DEBUG_PANEL_CHANGED_LIGHT_STYLE: &str = "\x1b[1m\x1b[38;5;202m";
const DEBUG_STATEMENT_PLACEHOLDER: char = '\u{E001}';
const EDITOR_GUTTER_WIDTH: usize = 3;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct EditorPosition {
    line: usize,
    col: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EditorSnapshot {
    lines: Vec<Vec<char>>,
    breakpoints: HashSet<i32>,
    cursor_line: usize,
    cursor_col: usize,
    top_line: usize,
    left_col: usize,
    dirty: bool,
    selection_anchor: Option<EditorPosition>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct FullscreenEditorState {
    cursor_line: usize,
    cursor_col: usize,
    top_line: usize,
    left_col: usize,
    page_rows: usize,
    dirty: bool,
    selection_anchor: Option<EditorPosition>,
    clipboard: String,
    last_find: String,
    last_replace: String,
    undo_stack: Vec<EditorSnapshot>,
    redo_stack: Vec<EditorSnapshot>,
}

impl FullscreenEditorState {
    fn from_editor(editor: &BasicEditor) -> Self {
        Self {
            cursor_line: editor.cursor_line,
            cursor_col: editor.cursor_col,
            top_line: editor.top_line,
            left_col: editor.left_col,
            page_rows: editor.page_rows,
            dirty: editor.dirty,
            selection_anchor: editor.selection_anchor,
            clipboard: editor.clipboard.clone(),
            last_find: editor.last_find.clone(),
            last_replace: editor.last_replace.clone(),
            undo_stack: editor.undo_stack.clone(),
            redo_stack: editor.redo_stack.clone(),
        }
    }

    fn restore_into(self, editor: &mut BasicEditor) {
        editor.cursor_line = self.cursor_line.min(editor.lines.len().saturating_sub(1));
        editor.cursor_col = self.cursor_col.min(editor.current_line_len());
        editor.top_line = self.top_line.min(editor.lines.len().saturating_sub(1));
        editor.left_col = self.left_col;
        editor.page_rows = self.page_rows.max(1);
        editor.dirty = self.dirty;
        editor.selection_anchor = self.selection_anchor.filter(|position| {
            editor
                .lines
                .get(position.line)
                .is_some_and(|line| position.col <= line.len())
        });
        editor.clipboard = self.clipboard;
        editor.last_find = self.last_find;
        editor.last_replace = self.last_replace;
        editor.undo_stack = self.undo_stack;
        editor.redo_stack = self.redo_stack;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EditorFindResult {
    Found,
    Wrapped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BasicEditor {
    lines: Vec<Vec<char>>,
    breakpoints: HashSet<i32>,
    cursor_line: usize,
    cursor_col: usize,
    top_line: usize,
    left_col: usize,
    page_rows: usize,
    dirty: bool,
    selection_anchor: Option<EditorPosition>,
    clipboard: String,
    last_find: String,
    last_replace: String,
    undo_stack: Vec<EditorSnapshot>,
    redo_stack: Vec<EditorSnapshot>,
}

impl BasicEditor {
    #[cfg(test)]
    fn new(initial_lines: &[String]) -> Self {
        Self::with_breakpoints(initial_lines, HashSet::new())
    }

    fn with_breakpoints(initial_lines: &[String], breakpoints: HashSet<i32>) -> Self {
        let mut lines: Vec<Vec<char>> = initial_lines
            .iter()
            .map(|line| line.chars().collect::<Vec<_>>())
            .collect();
        if lines.is_empty() {
            lines.push(Vec::new());
        }
        Self {
            lines,
            breakpoints,
            cursor_line: 0,
            cursor_col: 0,
            top_line: 0,
            left_col: 0,
            page_rows: 1,
            dirty: false,
            selection_anchor: None,
            clipboard: String::new(),
            last_find: String::new(),
            last_replace: String::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    fn lines_as_strings(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|line| line.iter().collect())
            .collect()
    }

    fn session(&self) -> FullscreenEditorSession {
        FullscreenEditorSession::from_editor(self)
    }

    fn current_line_number(&self) -> Option<i32> {
        self.lines
            .get(self.cursor_line)
            .and_then(|line| editor_line_number(line))
    }

    fn toggle_breakpoint(&mut self) -> Result<(bool, i32), &'static str> {
        let line = self.current_line_number().ok_or("no BASIC line")?;
        if self.breakpoints.remove(&line) {
            Ok((false, line))
        } else {
            self.breakpoints.insert(line);
            Ok((true, line))
        }
    }

    fn default_help() -> String {
        String::from(
            "F12 Apply Esc Cancel F3/F4 Undo/Redo F5/F6 Copy/Paste F7/F8 Find/Replace F9 Renum",
        )
    }

    fn default_status(&self) -> String {
        Self::default_help()
    }

    fn current_line_len(&self) -> usize {
        self.lines
            .get(self.cursor_line)
            .map_or(0, |line| line.len())
    }

    fn current_line_mut(&mut self) -> &mut Vec<char> {
        &mut self.lines[self.cursor_line]
    }

    fn position(&self) -> EditorPosition {
        EditorPosition {
            line: self.cursor_line,
            col: self.cursor_col,
        }
    }

    fn snapshot(&self) -> EditorSnapshot {
        EditorSnapshot {
            lines: self.lines.clone(),
            breakpoints: self.breakpoints.clone(),
            cursor_line: self.cursor_line,
            cursor_col: self.cursor_col,
            top_line: self.top_line,
            left_col: self.left_col,
            dirty: self.dirty,
            selection_anchor: self.selection_anchor,
        }
    }

    fn restore_snapshot(&mut self, snapshot: EditorSnapshot) {
        self.lines = snapshot.lines;
        self.breakpoints = snapshot.breakpoints;
        self.cursor_line = snapshot.cursor_line.min(self.lines.len().saturating_sub(1));
        self.cursor_col = snapshot.cursor_col.min(self.current_line_len());
        self.top_line = snapshot.top_line.min(self.lines.len().saturating_sub(1));
        self.left_col = snapshot.left_col;
        self.dirty = snapshot.dirty;
        self.selection_anchor = snapshot.selection_anchor;
    }

    fn push_undo_snapshot(&mut self, snapshot: EditorSnapshot) {
        self.undo_stack.push(snapshot);
        if self.undo_stack.len() > MAX_UNDO_STEPS {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn record_undo(&mut self) {
        self.push_undo_snapshot(self.snapshot());
    }

    fn clear_selection(&mut self) {
        self.selection_anchor = None;
    }

    fn selection_range(&self) -> Option<(EditorPosition, EditorPosition)> {
        let anchor = self.selection_anchor?;
        let cursor = self.position();
        if anchor == cursor {
            None
        } else if anchor < cursor {
            Some((anchor, cursor))
        } else {
            Some((cursor, anchor))
        }
    }

    fn selection_columns_for_line(&self, line_index: usize) -> Option<(usize, usize)> {
        let (start, end) = self.selection_range()?;
        if line_index < start.line || line_index > end.line {
            return None;
        }

        let line_len = self.lines.get(line_index).map_or(0, Vec::len);
        let selection_start = if line_index == start.line {
            start.col.min(line_len)
        } else {
            0
        };
        let selection_end = if line_index == end.line {
            end.col.min(line_len)
        } else {
            line_len
        };

        (selection_start < selection_end).then_some((selection_start, selection_end))
    }

    fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection_range()?;
        if start.line == end.line {
            return Some(
                self.lines[start.line][start.col..end.col]
                    .iter()
                    .copied()
                    .collect(),
            );
        }

        let mut text = String::new();
        text.extend(self.lines[start.line][start.col..].iter().copied());
        text.push('\n');
        for line in (start.line + 1)..end.line {
            text.extend(self.lines[line].iter().copied());
            text.push('\n');
        }
        text.extend(self.lines[end.line][..end.col].iter().copied());
        Some(text)
    }

    fn selected_text_matches(&self, query: &[char]) -> bool {
        let Some(text) = self.selected_text() else {
            return false;
        };
        let text: Vec<char> = text.chars().collect();
        text.len() == query.len()
            && text
                .iter()
                .zip(query.iter())
                .all(|(left, right)| chars_equal_ignore_ascii_case(*left, *right))
    }

    fn set_selection_range(&mut self, start: EditorPosition, end: EditorPosition) {
        if start == end {
            self.cursor_line = end.line.min(self.lines.len().saturating_sub(1));
            self.cursor_col = end.col.min(self.current_line_len());
            self.clear_selection();
            return;
        }

        self.selection_anchor = Some(start);
        self.cursor_line = end.line.min(self.lines.len().saturating_sub(1));
        self.cursor_col = end.col.min(self.current_line_len());
    }

    fn find_next(&mut self, query: &str) -> Option<EditorFindResult> {
        let query: Vec<char> = query.chars().collect();
        if query.is_empty() {
            return None;
        }

        let start = self
            .selection_range()
            .map(|(_, end)| end)
            .unwrap_or_else(|| self.position());
        if let Some(match_start) = self.find_match_from(&query, start) {
            self.select_match(match_start, query.len());
            return Some(EditorFindResult::Found);
        }

        if start.line != 0 || start.col != 0 {
            let document_start = EditorPosition { line: 0, col: 0 };
            if let Some(match_start) = self.find_match_from(&query, document_start) {
                self.select_match(match_start, query.len());
                return Some(EditorFindResult::Wrapped);
            }
        }

        None
    }

    fn find_next_without_wrap(&mut self, query: &str) -> bool {
        let query: Vec<char> = query.chars().collect();
        if query.is_empty() {
            return false;
        }

        let start = self
            .selection_range()
            .map(|(_, end)| end)
            .unwrap_or_else(|| self.position());
        let Some(match_start) = self.find_match_from(&query, start) else {
            return false;
        };
        self.select_match(match_start, query.len());
        true
    }

    fn find_first(&mut self, query: &str) -> bool {
        let query: Vec<char> = query.chars().collect();
        if query.is_empty() {
            return false;
        }

        let Some(match_start) = self.find_match_from(&query, EditorPosition { line: 0, col: 0 })
        else {
            return false;
        };
        self.select_match(match_start, query.len());
        true
    }

    fn find_match_from(&self, query: &[char], start: EditorPosition) -> Option<EditorPosition> {
        for line_index in start.line..self.lines.len() {
            let line = &self.lines[line_index];
            if query.len() > line.len() {
                continue;
            }

            let start_col = if line_index == start.line {
                start.col.min(line.len())
            } else {
                0
            };
            if start_col + query.len() > line.len() {
                continue;
            }

            for col in start_col..=(line.len() - query.len()) {
                if line_matches_at_ignore_ascii_case(line, col, query) {
                    return Some(EditorPosition {
                        line: line_index,
                        col,
                    });
                }
            }
        }
        None
    }

    fn select_match(&mut self, start: EditorPosition, len: usize) {
        let end = EditorPosition {
            line: start.line,
            col: start.col + len,
        };
        self.set_selection_range(start, end);
    }

    fn replace_selected_match(&mut self, query: &str, replacement: &str) -> bool {
        let query_chars: Vec<char> = query.chars().collect();
        if query_chars.is_empty() || !self.selected_text_matches(&query_chars) {
            return false;
        }

        self.record_undo();
        self.replace_selected_without_history(replacement)
    }

    fn replace_all_from_selection_to_end(&mut self, query: &str, replacement: &str) -> usize {
        let query_chars: Vec<char> = query.chars().collect();
        if query_chars.is_empty() {
            return 0;
        }

        if !self.selected_text_matches(&query_chars) {
            let start = self.position();
            let Some(match_start) = self.find_match_from(&query_chars, start) else {
                return 0;
            };
            self.select_match(match_start, query_chars.len());
        }

        let snapshot = self.snapshot();
        let mut count = 0usize;
        loop {
            if !self.selected_text_matches(&query_chars) {
                break;
            }
            self.replace_selected_without_history(replacement);
            count += 1;

            let next_start = self.position();
            let Some(match_start) = self.find_match_from(&query_chars, next_start) else {
                break;
            };
            self.select_match(match_start, query_chars.len());
        }

        if count > 0 {
            self.push_undo_snapshot(snapshot);
        }
        count
    }

    fn delete_selection_without_history(&mut self) -> bool {
        let Some((start, end)) = self.selection_range() else {
            return false;
        };

        if start.line == end.line {
            self.lines[start.line].drain(start.col..end.col);
        } else {
            let tail: Vec<char> = self.lines[end.line][end.col..].to_vec();
            self.lines[start.line].truncate(start.col);
            self.lines[start.line].extend(tail);
            self.lines.drain((start.line + 1)..=end.line);
        }

        self.cursor_line = start.line;
        self.cursor_col = start.col;
        self.clear_selection();
        self.dirty = true;
        true
    }

    fn replace_selected_without_history(&mut self, replacement: &str) -> bool {
        if !self.delete_selection_without_history() {
            return false;
        }
        self.insert_text_without_history(replacement);
        self.clear_selection();
        self.dirty = true;
        true
    }

    fn insert_text_without_history(&mut self, text: &str) {
        let parts: Vec<&str> = text.split('\n').collect();
        let col = self.cursor_col.min(self.current_line_len());
        if parts.len() == 1 {
            let chars: Vec<char> = parts[0].chars().collect();
            let inserted = chars.len();
            self.current_line_mut().splice(col..col, chars);
            self.cursor_col = col + inserted;
            return;
        }

        let tail = self.current_line_mut().split_off(col);
        self.current_line_mut().extend(parts[0].chars());

        let mut insert_at = self.cursor_line + 1;
        for part in &parts[1..parts.len() - 1] {
            self.lines.insert(insert_at, part.chars().collect());
            insert_at += 1;
        }

        let mut last_line: Vec<char> = parts.last().unwrap_or(&"").chars().collect();
        let cursor_col = last_line.len();
        last_line.extend(tail);
        self.lines.insert(insert_at, last_line);
        self.cursor_line = insert_at;
        self.cursor_col = cursor_col;
    }

    fn format_current_line_separators_without_history(&mut self) {
        if self.cursor_line >= self.lines.len() {
            return;
        }
        let mut line = self.lines[self.cursor_line].clone();
        let mut cursor = self.cursor_col.min(line.len());
        if format_editing_separators_with_cursor(&mut line, &mut cursor) {
            self.lines[self.cursor_line] = line;
            self.cursor_col = cursor.min(self.current_line_len());
            self.dirty = true;
        }
    }

    fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.record_undo();
        self.delete_selection_without_history();
        self.insert_text_without_history(text);
        self.clear_selection();
        self.dirty = true;
    }

    fn insert_char(&mut self, ch: char) {
        let mut text = String::new();
        text.push(ch);
        self.insert_text(&text);
        self.format_current_line_separators_without_history();
    }

    fn insert_newline(&mut self) {
        self.record_undo();
        self.delete_selection_without_history();
        let col = self.cursor_col.min(self.current_line_len());
        let tail = self.current_line_mut().split_off(col);
        self.cursor_line += 1;
        self.cursor_col = 0;
        self.lines.insert(self.cursor_line, tail);
        self.clear_selection();
        self.dirty = true;
    }

    fn backspace(&mut self) {
        if self.selection_range().is_some() {
            self.record_undo();
            self.delete_selection_without_history();
            return;
        }
        if self.cursor_col > 0 {
            self.record_undo();
            self.cursor_col -= 1;
            let col = self.cursor_col;
            self.current_line_mut().remove(col);
            self.dirty = true;
        } else if self.cursor_line > 0 {
            self.record_undo();
            let removed = self.lines.remove(self.cursor_line);
            self.cursor_line -= 1;
            self.cursor_col = self.lines[self.cursor_line].len();
            self.lines[self.cursor_line].extend(removed);
            self.dirty = true;
        }
    }

    fn delete(&mut self) {
        if self.selection_range().is_some() {
            self.record_undo();
            self.delete_selection_without_history();
            return;
        }
        let len = self.current_line_len();
        if self.cursor_col < len {
            self.record_undo();
            let col = self.cursor_col;
            self.current_line_mut().remove(col);
            self.dirty = true;
        } else if self.cursor_line + 1 < self.lines.len() {
            self.record_undo();
            let next = self.lines.remove(self.cursor_line + 1);
            self.current_line_mut().extend(next);
            self.dirty = true;
        }
    }

    fn copy_selection(&mut self) -> bool {
        let Some(text) = self.selected_text() else {
            return false;
        };
        self.clipboard = text;
        true
    }

    fn paste_clipboard(&mut self) -> bool {
        if self.clipboard.is_empty() {
            return false;
        }
        let text = self.clipboard.clone();
        self.insert_text(&text);
        true
    }

    fn renumber_visible_lines(&mut self) -> Result<(), &'static str> {
        let numbered = collect_editor_line_numbers(&self.lines)?;
        if numbered.is_empty() {
            return Err("no program lines");
        }

        let mut seen = HashSet::new();
        for line in &numbered {
            if !seen.insert(line.old_number) {
                return Err("duplicate line number");
            }
        }

        let start = numbered
            .iter()
            .map(|line| line.old_number)
            .min()
            .ok_or("no program lines")?;
        let step = infer_editor_renum_step(numbered.iter().map(|line| line.old_number));

        let mut mapping = HashMap::new();
        let mut next = start;
        for line in &numbered {
            mapping.insert(line.old_number, next);
            next = next.checked_add(step).ok_or("line number overflow")?;
        }

        self.record_undo();
        for line in numbered {
            let new_number = mapping
                .get(&line.old_number)
                .copied()
                .ok_or("internal renum error")?;
            let chars = &self.lines[line.index];
            let prefix: String = chars[..line.number_start].iter().collect();
            let code: String = chars[line.number_end..].iter().collect();
            let code = renumber_editor_line_references(&code, &mapping);
            self.lines[line.index] = format!("{prefix}{new_number}{code}").chars().collect();
        }
        self.breakpoints = self
            .breakpoints
            .iter()
            .filter_map(|line| mapping.get(line).copied())
            .collect();
        self.cursor_col = self.cursor_col.min(self.current_line_len());
        self.clear_selection();
        self.dirty = true;
        Ok(())
    }

    fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.snapshot());
        self.restore_snapshot(snapshot);
        true
    }

    fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.snapshot());
        self.restore_snapshot(snapshot);
        true
    }

    fn move_with_selection<F>(&mut self, extend_selection: bool, move_cursor: F)
    where
        F: FnOnce(&mut Self),
    {
        let before = self.position();
        if extend_selection && self.selection_anchor.is_none() {
            self.selection_anchor = Some(before);
        }
        move_cursor(self);
        if extend_selection {
            if self.selection_anchor == Some(self.position()) {
                self.clear_selection();
            }
        } else {
            self.clear_selection();
        }
    }

    fn move_left_with_selection(&mut self, extend_selection: bool) {
        self.move_with_selection(extend_selection, |editor| {
            editor.move_left_raw();
        });
    }

    fn move_left_raw(&mut self) {
        if self.cursor_col > 0 {
            self.cursor_col -= 1;
        } else if self.cursor_line > 0 {
            self.cursor_line -= 1;
            self.cursor_col = self.current_line_len();
        }
    }

    fn move_right_with_selection(&mut self, extend_selection: bool) {
        self.move_with_selection(extend_selection, |editor| {
            editor.move_right_raw();
        });
    }

    fn move_right_raw(&mut self) {
        if self.cursor_col < self.current_line_len() {
            self.cursor_col += 1;
        } else if self.cursor_line + 1 < self.lines.len() {
            self.cursor_line += 1;
            self.cursor_col = 0;
        }
    }

    fn move_up_with_selection(&mut self, extend_selection: bool) {
        self.move_with_selection(extend_selection, |editor| {
            editor.move_up_raw();
        });
    }

    fn move_up_raw(&mut self) {
        if self.cursor_line > 0 {
            self.cursor_line -= 1;
            self.cursor_col = self.cursor_col.min(self.current_line_len());
        }
    }

    fn move_down_with_selection(&mut self, extend_selection: bool) {
        self.move_with_selection(extend_selection, |editor| {
            editor.move_down_raw();
        });
    }

    fn move_down_raw(&mut self) {
        if self.cursor_line + 1 < self.lines.len() {
            self.cursor_line += 1;
            self.cursor_col = self.cursor_col.min(self.current_line_len());
        }
    }

    fn move_left(&mut self) {
        self.move_left_with_selection(false);
    }

    fn move_right(&mut self) {
        self.move_right_with_selection(false);
    }

    fn move_up(&mut self) {
        self.move_up_with_selection(false);
    }

    fn move_down(&mut self) {
        self.move_down_with_selection(false);
    }

    fn select_left(&mut self) {
        self.move_left_with_selection(true);
    }

    fn select_right(&mut self) {
        self.move_right_with_selection(true);
    }

    fn select_up(&mut self) {
        self.move_up_with_selection(true);
    }

    fn select_down(&mut self) {
        self.move_down_with_selection(true);
    }

    fn move_home(&mut self) {
        self.cursor_col = 0;
        self.clear_selection();
    }

    fn move_end(&mut self) {
        self.cursor_col = self.current_line_len();
        self.clear_selection();
    }

    fn move_document_start(&mut self) {
        self.cursor_line = 0;
        self.cursor_col = 0;
        self.clear_selection();
    }

    fn move_document_end(&mut self) {
        self.cursor_line = self.lines.len().saturating_sub(1);
        self.cursor_col = self.current_line_len();
        self.clear_selection();
    }

    fn page_up(&mut self) {
        let rows = self.page_rows.max(1);
        self.cursor_line = self.cursor_line.saturating_sub(rows);
        self.cursor_col = self.cursor_col.min(self.current_line_len());
        self.clear_selection();
    }

    fn page_down(&mut self) {
        let rows = self.page_rows.max(1);
        self.cursor_line = (self.cursor_line + rows).min(self.lines.len().saturating_sub(1));
        self.cursor_col = self.cursor_col.min(self.current_line_len());
        self.clear_selection();
    }

    fn ensure_cursor_visible(&mut self, cols: usize, rows: usize) {
        self.page_rows = rows.max(1);
        if self.cursor_line < self.top_line {
            self.top_line = self.cursor_line;
        } else if self.cursor_line >= self.top_line + rows {
            self.top_line = self.cursor_line + 1 - rows;
        }

        if self.cursor_col < self.left_col {
            self.left_col = self.cursor_col;
        } else if cols > 0 && self.cursor_col >= self.left_col + cols {
            self.left_col = self.cursor_col + 1 - cols;
        }
    }

    fn ensure_debug_view_visible(&mut self, cols: usize, rows: usize, view_line_len: usize) {
        self.page_rows = rows.max(1);
        if self.cursor_line < self.top_line {
            self.top_line = self.cursor_line;
        } else if self.cursor_line >= self.top_line + rows.max(1) {
            self.top_line = self.cursor_line + 1 - rows.max(1);
        }
        self.left_col = self.left_col.min(view_line_len.saturating_sub(cols.max(1)));
    }

    fn scroll_debug_left(&mut self) {
        self.left_col = self.left_col.saturating_sub(4);
    }

    fn scroll_debug_right(&mut self, cols: usize, view_line_len: usize) {
        let max_left = view_line_len.saturating_sub(cols.max(1));
        self.left_col = self.left_col.saturating_add(4).min(max_left);
    }
}

fn chars_equal_ignore_ascii_case(left: char, right: char) -> bool {
    left.eq_ignore_ascii_case(&right)
}

fn line_matches_at_ignore_ascii_case(line: &[char], start: usize, query: &[char]) -> bool {
    query
        .iter()
        .enumerate()
        .all(|(offset, query_ch)| chars_equal_ignore_ascii_case(line[start + offset], *query_ch))
}

fn format_editing_separators_with_cursor(buffer: &mut Vec<char>, cursor: &mut usize) -> bool {
    let mut marked = String::new();
    let mut cursor_inserted = false;
    for (idx, ch) in buffer.iter().enumerate() {
        if idx == *cursor {
            marked.push(CURSOR_MARKER);
            cursor_inserted = true;
        }
        marked.push(*ch);
    }
    if !cursor_inserted {
        marked.push(CURSOR_MARKER);
    }

    let formatted = format_editing_separators(&marked);
    if formatted == marked {
        return false;
    }

    let mut new_buffer = Vec::new();
    let mut new_cursor = None;
    for ch in formatted.chars() {
        if ch == CURSOR_MARKER {
            new_cursor = Some(new_buffer.len());
        } else {
            new_buffer.push(ch);
        }
    }
    let Some(new_cursor) = new_cursor else {
        return false;
    };

    let changed = *buffer != new_buffer || *cursor != new_cursor;
    *buffer = new_buffer;
    *cursor = new_cursor.min(buffer.len());
    changed
}

fn format_editing_separators(source: &str) -> String {
    if is_label_declaration(source) {
        return source.to_string();
    }
    let (main, comment) = split_single_quote_comment(source);
    let mut result = format_colon_separators(main);
    if let Some((spaces, comment)) = comment {
        let spaces = if result.trim().is_empty() {
            spaces
        } else {
            spaces.max(1)
        };
        result.push_str(&" ".repeat(spaces));
        result.push('\'');
        result.push_str(comment);
    }
    result
}

fn editor_identifier_cases(
    lines: &[Vec<char>],
    fallback: Option<&HashMap<String, String>>,
) -> HashMap<String, String> {
    let mut cases = fallback.cloned().unwrap_or_default();
    for line in lines {
        let text: String = line.iter().collect();
        let code = split_line_number(&text).map_or(text.as_str(), |(_, after)| after);
        record_editor_identifier_cases(code, &mut cases);
    }
    cases
}

fn record_editor_identifier_cases(source: &str, cases: &mut HashMap<String, String>) {
    crate::interpreter::record_identifier_case_forms(source, cases, false);
}

struct EditorNumberedLine {
    index: usize,
    old_number: i32,
    number_start: usize,
    number_end: usize,
}

fn editor_line_number(line: &[char]) -> Option<i32> {
    let mut start = 0usize;
    while start < line.len() && line[start].is_whitespace() {
        start += 1;
    }
    let mut end = start;
    while end < line.len() && line[end].is_ascii_digit() {
        end += 1;
    }
    if end == start || (end < line.len() && !line[end].is_whitespace()) {
        return None;
    }
    let raw: String = line[start..end].iter().collect();
    raw.parse::<i32>().ok().filter(|number| *number > 0)
}

fn collect_editor_line_numbers(
    lines: &[Vec<char>],
) -> Result<Vec<EditorNumberedLine>, &'static str> {
    let mut numbered = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if line.iter().all(|ch| ch.is_whitespace()) {
            continue;
        }

        let mut number_start = 0usize;
        while number_start < line.len() && line[number_start].is_whitespace() {
            number_start += 1;
        }

        let mut number_end = number_start;
        while number_end < line.len() && line[number_end].is_ascii_digit() {
            number_end += 1;
        }
        if number_end == number_start {
            return Err("invalid line");
        }
        if number_end < line.len() && !line[number_end].is_whitespace() {
            return Err("invalid line");
        }

        let raw: String = line[number_start..number_end].iter().collect();
        let old_number = raw.parse::<i32>().map_err(|_| "invalid line number")?;
        if old_number <= 0 {
            return Err("invalid line number");
        }

        numbered.push(EditorNumberedLine {
            index,
            old_number,
            number_start,
            number_end,
        });
    }
    Ok(numbered)
}

fn infer_editor_renum_step(numbers: impl Iterator<Item = i32>) -> i32 {
    let mut numbers: Vec<i32> = numbers.collect();
    numbers.sort_unstable();
    numbers.dedup();

    let mut counts: HashMap<i32, usize> = HashMap::new();
    for pair in numbers.windows(2) {
        let step = pair[1] - pair[0];
        if step > 0 {
            *counts.entry(step).or_insert(0) += 1;
        }
    }

    counts
        .into_iter()
        .max_by(|(step_a, count_a), (step_b, count_b)| {
            count_a.cmp(count_b).then_with(|| step_b.cmp(step_a))
        })
        .map(|(step, _)| step)
        .unwrap_or(10)
}

fn renumber_editor_line_references(code: &str, mapping: &HashMap<i32, i32>) -> String {
    let mut result = code.to_string();
    for range in crate::labels::renumber_target_ranges(code)
        .into_iter()
        .rev()
    {
        let target = code[range.clone()].trim();
        if !target.is_empty() && target.bytes().all(|ch| ch.is_ascii_digit()) {
            if let Ok(old) = target.parse::<i32>() {
                if let Some(new) = mapping.get(&old) {
                    result.replace_range(range, &new.to_string());
                }
            }
        }
    }
    result
}

fn run_editor_replace<I>(
    editor: &mut BasicEditor,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    idle: &mut I,
) -> io::Result<String>
where
    I: FnMut() -> io::Result<()>,
{
    let find_initial = editor.last_find.clone();
    let Some(query) = read_editor_prompt(editor, ansi, cases, "Find: ", &find_initial, idle)?
    else {
        return Ok(editor.default_status());
    };
    if query.is_empty() {
        return Ok(String::from("Find text empty"));
    }

    let replace_initial = editor.last_replace.clone();
    let Some(replacement) =
        read_editor_prompt(editor, ansi, cases, "Replace: ", &replace_initial, idle)?
    else {
        return Ok(editor.default_status());
    };

    editor.last_find = query.clone();
    editor.last_replace = replacement.clone();
    if !editor.find_first(&query) {
        return Ok(String::from("Not found"));
    }

    let mut status = editor_replace_status();
    render_fullscreen_editor(editor, ansi, cases, &status)?;

    loop {
        if !poll(Duration::from_millis(30))? {
            idle()?;
            continue;
        }
        match read()? {
            Event::Key(event) => {
                if event.kind == KeyEventKind::Release {
                    continue;
                }
                match event.code {
                    KeyCode::Enter => {
                        if editor.replace_selected_match(&query, &replacement) {
                            if editor.find_next_without_wrap(&query) {
                                status = editor_replace_status();
                            } else {
                                return Ok(String::from("Replaced; no more matches"));
                            }
                        } else if editor.find_next_without_wrap(&query) {
                            status = editor_replace_status();
                        } else {
                            return Ok(String::from("No more matches"));
                        }
                    }
                    KeyCode::F(7) => {
                        if editor.find_next_without_wrap(&query) {
                            status = editor_replace_status();
                        } else {
                            return Ok(String::from("No more matches"));
                        }
                    }
                    KeyCode::F(8) => {
                        let count = editor.replace_all_from_selection_to_end(&query, &replacement);
                        return Ok(editor_replace_count_status(count));
                    }
                    KeyCode::Esc => return Ok(String::from("Replace stopped")),
                    _ => {}
                }
            }
            Event::Resize(_, _) => {}
            _ => {}
        }
        render_fullscreen_editor(editor, ansi, cases, &status)?;
    }
}

fn editor_replace_status() -> String {
    String::from("Replace: Enter Replace  F7 Skip  F8 All  Esc Done")
}

fn editor_replace_count_status(count: usize) -> String {
    if count == 1 {
        String::from("Replaced 1 occurrence")
    } else {
        format!("Replaced {count} occurrences")
    }
}

fn read_editor_prompt<I>(
    editor: &mut BasicEditor,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    prompt: &str,
    initial: &str,
    idle: &mut I,
) -> io::Result<Option<String>>
where
    I: FnMut() -> io::Result<()>,
{
    let mut input: Vec<char> = initial.chars().collect();
    let mut cursor = input.len();
    render_fullscreen_editor_prompt(editor, ansi, cases, prompt, &input, cursor)?;

    loop {
        if !poll(Duration::from_millis(30))? {
            idle()?;
            continue;
        }
        match read()? {
            Event::Key(event) => {
                if event.kind == KeyEventKind::Release {
                    continue;
                }
                match event.code {
                    KeyCode::Enter => return Ok(Some(input.iter().collect())),
                    KeyCode::Esc => return Ok(None),
                    KeyCode::Char(ch) if should_insert_key_char(ch, event.modifiers) => {
                        input.insert(cursor, ch);
                        cursor += 1;
                    }
                    KeyCode::Backspace => {
                        if cursor > 0 {
                            cursor -= 1;
                            input.remove(cursor);
                        }
                    }
                    KeyCode::Delete => {
                        if cursor < input.len() {
                            input.remove(cursor);
                        }
                    }
                    KeyCode::Left => {
                        cursor = cursor.saturating_sub(1);
                    }
                    KeyCode::Right => {
                        cursor = (cursor + 1).min(input.len());
                    }
                    KeyCode::Home => {
                        cursor = 0;
                    }
                    KeyCode::End => {
                        cursor = input.len();
                    }
                    _ => {}
                }
            }
            Event::Resize(_, _) => {}
            _ => {}
        }
        render_fullscreen_editor_prompt(editor, ansi, cases, prompt, &input, cursor)?;
    }
}

fn render_fullscreen_editor_prompt(
    editor: &mut BasicEditor,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    prompt: &str,
    input: &[char],
    cursor: usize,
) -> io::Result<()> {
    render_fullscreen_editor(editor, ansi, cases, "")?;

    let (cols, rows) = size().unwrap_or((80, 24));
    let cols = cols.max(1) as usize;
    let rows = rows.max(1) as usize;
    let status_row = rows.saturating_sub(1).min(u16::MAX as usize) as u16;
    let prompt_width = prompt.chars().count().min(cols);
    let input_width = cols.saturating_sub(prompt_width);
    let input_left = if input_width == 0 || cursor < input_width {
        0
    } else {
        cursor + 1 - input_width
    };
    let visible_input: String = input
        .iter()
        .skip(input_left)
        .take(input_width)
        .copied()
        .collect();
    let mut status_text = String::new();
    status_text.push_str(prompt);
    status_text.push_str(&visible_input);
    status_text = fit_plain_text(&status_text, cols);

    let cursor_x = if input_width == 0 {
        cols - 1
    } else {
        prompt_width + cursor.saturating_sub(input_left).min(input_width - 1)
    };

    let mut stdout = io::stdout();
    queue!(stdout, MoveTo(0, status_row))?;
    if ansi {
        write!(stdout, "{STATUS_BAR_STYLE}{status_text}{RESET}")?;
    } else {
        write!(stdout, "{status_text}")?;
    }
    queue!(stdout, MoveTo(cursor_x as u16, status_row), Show)?;
    stdout.flush()
}

fn editor_gutter_width(cols: usize) -> usize {
    if cols > EDITOR_GUTTER_WIDTH + 1 {
        EDITOR_GUTTER_WIDTH
    } else {
        0
    }
}

fn render_editor_gutter(ansi: bool, breakpoint: bool, current: bool, viewed: bool) -> String {
    render_editor_gutter_for_theme(ansi, breakpoint, current, viewed, current_syntax_theme())
}

fn debug_execution_dot_style(theme: SyntaxTheme) -> &'static str {
    match theme {
        SyntaxTheme::Dark => DEBUG_EXECUTION_DOT_DARK_STYLE,
        SyntaxTheme::Light => DEBUG_EXECUTION_DOT_LIGHT_STYLE,
    }
}

fn debug_execution_arrow_style(theme: SyntaxTheme) -> &'static str {
    match theme {
        SyntaxTheme::Dark => DEBUG_EXECUTION_ARROW_DARK_STYLE,
        SyntaxTheme::Light => DEBUG_EXECUTION_ARROW_LIGHT_STYLE,
    }
}

fn render_editor_gutter_for_theme(
    ansi: bool,
    breakpoint: bool,
    current: bool,
    viewed: bool,
    theme: SyntaxTheme,
) -> String {
    let breakpoint_marker = if breakpoint { '●' } else { ' ' };
    let line_marker = if current {
        '●'
    } else if viewed {
        '▶'
    } else {
        ' '
    };
    if !ansi {
        return format!("{breakpoint_marker} {line_marker}");
    }

    let mut rendered = String::new();
    if breakpoint {
        rendered.push_str(DEBUG_BREAKPOINT_STYLE);
        rendered.push(breakpoint_marker);
        rendered.push_str(RESET);
    } else {
        rendered.push(' ');
    }
    rendered.push(' ');
    if current {
        rendered.push_str(debug_execution_dot_style(theme));
        rendered.push(line_marker);
        rendered.push_str(RESET);
    } else if viewed {
        rendered.push_str(DEBUG_BREAKPOINT_STYLE);
        rendered.push(line_marker);
        rendered.push_str(RESET);
    } else {
        rendered.push(' ');
    }
    rendered
}

fn debug_statement_column(
    line: &[char],
    statement: usize,
    source_span: Option<&std::ops::Range<usize>>,
) -> Option<usize> {
    let source: String = line.iter().collect();
    if let Some(span) = source_span.filter(|span| {
        span.start < span.end
            && span.end <= source.len()
            && source.is_char_boundary(span.start)
            && source.is_char_boundary(span.end)
    }) {
        return Some(source[..span.start].chars().count());
    }

    let (_, code) = split_line_number(&source)?;
    let code_start = source.len().saturating_sub(code.len());
    let commands = split_command_ranges(code);
    let statement = commands.get(statement)?;
    Some(source[..code_start + statement.start].chars().count())
}

fn debug_viewed_line_len(editor: &BasicEditor, snapshot: &crate::debugger::DebugSnapshot) -> usize {
    let Some(line) = editor.lines.get(editor.cursor_line) else {
        return 0;
    };
    if editor_line_number(line) == Some(snapshot.location.line)
        && debug_statement_column(
            line,
            snapshot.location.statement,
            snapshot.location.source_span.as_ref(),
        )
        .is_some()
    {
        line.len().saturating_add(2)
    } else {
        line.len()
    }
}

fn reveal_debug_statement(
    editor: &mut BasicEditor,
    line_index: usize,
    statement: usize,
    source_span: Option<&std::ops::Range<usize>>,
    code_cols: usize,
    force: bool,
) -> Option<usize> {
    let line = editor.lines.get(line_index)?;
    let statement_col = debug_statement_column(line, statement, source_span)?;
    let display_len = line.len().saturating_add(2);
    let visible_end = editor.left_col.saturating_add(code_cols);
    if force || statement_col < editor.left_col || statement_col.saturating_add(2) > visible_end {
        let max_left = display_len.saturating_sub(code_cols);
        editor.left_col = statement_col.saturating_sub(code_cols / 3).min(max_left);
    }
    Some(statement_col)
}

fn reveal_debug_selection(editor: &mut BasicEditor, selection: &DebugCodeSelection, width: usize) {
    let Some(line) = editor.lines.get(editor.cursor_line) else {
        return;
    };
    if !selection
        .selected()
        .is_some_and(|target| Some(target.line) == editor_line_number(line))
    {
        return;
    }
    let source: String = line.iter().collect();
    let Some(span) = selection.selected_char_span(&source) else {
        return;
    };
    editor.cursor_col = span.start;
    if span.start < editor.left_col
        || span.start.saturating_add(2) > editor.left_col.saturating_add(width)
    {
        let max_left = line.len().saturating_add(2).saturating_sub(width);
        editor.left_col = span.start.saturating_sub(width / 3).min(max_left);
    }
}

fn apply_debug_selection_style(
    rendered: &str,
    ranges: &[std::ops::Range<usize>],
    ansi: bool,
) -> String {
    if !ansi || ranges.is_empty() {
        return rendered.to_string();
    }
    let mut result = String::with_capacity(rendered.len() + 32);
    let mut chars = rendered.chars().peekable();
    let mut column = 0;
    let mut underlined = false;
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            result.push(ch);
            result.push(chars.next().unwrap());
            for code in chars.by_ref() {
                result.push(code);
                if ('@'..='~').contains(&code) {
                    // Syntax and execution styles may reset SGR attributes.
                    if code == 'm' && underlined {
                        result.push_str("\x1b[4m");
                    }
                    break;
                }
            }
            continue;
        }
        let selected = ranges.iter().any(|range| range.contains(&column));
        if selected != underlined {
            result.push_str(if selected { "\x1b[4m" } else { "\x1b[24m" });
            underlined = selected;
        }
        result.push(ch);
        column += 1;
    }
    if underlined {
        result.push_str("\x1b[24m");
    }
    result
}

fn debug_source_window(
    line: &[char],
    left_col: usize,
    width: usize,
    statement: usize,
    source_span: Option<&std::ops::Range<usize>>,
) -> (String, Option<usize>) {
    let Some(statement_col) = debug_statement_column(line, statement, source_span) else {
        return (line.iter().skip(left_col).take(width).collect(), None);
    };
    let mut augmented = line.to_vec();
    let statement_col = statement_col.min(augmented.len());
    augmented.insert(statement_col, DEBUG_STATEMENT_PLACEHOLDER);
    augmented.insert(statement_col + 1, ' ');
    let marker_col = (statement_col >= left_col && statement_col < left_col.saturating_add(width))
        .then(|| statement_col - left_col);
    let visible = augmented
        .iter()
        .skip(left_col)
        .take(width)
        .copied()
        .collect::<String>();
    (visible, marker_col)
}

fn render_debug_source_window(
    line: &[char],
    left_col: usize,
    width: usize,
    statement: usize,
    source_span: Option<&std::ops::Range<usize>>,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
) -> String {
    let (source, marker_col) = debug_source_window(line, 0, usize::MAX, statement, source_span);
    let original: String = line.iter().collect();
    let rendered = if is_label_declaration(&original) {
        // The execution marker is UI, not part of a declaration. Classify the
        // original source first so it keeps both its label style and spelling.
        let highlighted = syntax_highlight_raw_with_cases(&original, ansi, cases);
        let marked = if let Some(column) = marker_col {
            format!(
                "{}{DEBUG_STATEMENT_PLACEHOLDER} {}",
                rendered_line_window(&highlighted, 0, column),
                rendered_line_window(&highlighted, column, usize::MAX)
            )
        } else {
            highlighted
        };
        rendered_line_window(&marked, left_col, width)
    } else {
        syntax_highlight_window_with_cases(&source, left_col, width, ansi, cases)
    };
    if let Some(marker_col) =
        marker_col.filter(|column| *column >= left_col && *column < left_col.saturating_add(width))
    {
        finish_debug_statement_marker(&rendered, ansi, marker_col - left_col)
    } else {
        rendered
    }
}

fn finish_debug_statement_marker(rendered: &str, ansi: bool, marker_col: usize) -> String {
    finish_debug_statement_marker_for_theme(rendered, ansi, marker_col, current_syntax_theme())
}

fn finish_debug_statement_marker_for_theme(
    rendered: &str,
    ansi: bool,
    marker_col: usize,
    theme: SyntaxTheme,
) -> String {
    let marker = if ansi {
        format!("{}▶{RESET}", debug_execution_arrow_style(theme))
    } else {
        String::from("▶")
    };
    let mut out = String::with_capacity(rendered.len() + marker.len());
    let mut chars = rendered.chars().peekable();
    let mut plain_col = 0usize;
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            out.push(ch);
            out.push(chars.next().unwrap());
            for next in chars.by_ref() {
                out.push(next);
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        if plain_col == marker_col && ch == DEBUG_STATEMENT_PLACEHOLDER {
            out.push_str(&marker);
        } else {
            out.push(ch);
        }
        plain_col += 1;
    }
    out
}

fn apply_debug_execution_line_style(rendered: &str, ansi: bool, width: usize) -> String {
    if !ansi {
        return fit_plain_text(rendered, width);
    }

    let style = match current_syntax_theme() {
        SyntaxTheme::Dark => DEBUG_CURRENT_LINE_DARK_STYLE,
        SyntaxTheme::Light => DEBUG_CURRENT_LINE_LIGHT_STYLE,
    };
    let mut out = String::from(style);
    let mut rest = rendered;
    while let Some(index) = rest.find(RESET) {
        let end = index + RESET.len();
        out.push_str(&rest[..end]);
        out.push_str(style);
        rest = &rest[end..];
    }
    out.push_str(rest);
    let rendered_width = visible_width(rendered);
    if rendered_width < width {
        out.push_str(&" ".repeat(width - rendered_width));
    }
    out.push_str(RESET);
    out
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DebugPanelPlacement {
    Hidden,
    Below,
    Right,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DebugLayout {
    code_rows: usize,
    panel_rows: usize,
    status_row: usize,
    gutter_width: usize,
    code_cols: usize,
    code_region_cols: usize,
    panel_cols: usize,
    panel_x: usize,
    panel_y: usize,
    panel_placement: DebugPanelPlacement,
}

impl DebugLayout {
    fn has_inspector(self) -> bool {
        self.panel_rows > 0 && self.panel_cols > 0
    }
}

fn debug_layout(cols: usize, rows: usize, array_open: bool) -> DebugLayout {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let usable_rows = rows.saturating_sub(1);
    let panel_placement = if cols >= 110 && usable_rows >= 4 {
        DebugPanelPlacement::Right
    } else if usable_rows >= 8 {
        DebugPanelPlacement::Below
    } else {
        DebugPanelPlacement::Hidden
    };
    let (code_rows, panel_rows, code_region_cols, panel_cols, panel_x, panel_y) =
        match panel_placement {
            DebugPanelPlacement::Right => {
                let mut panel_cols = (cols / 3).clamp(36, 48);
                let mut code_region_cols = cols - panel_cols - 1;
                if array_open {
                    std::mem::swap(&mut panel_cols, &mut code_region_cols);
                }
                (
                    usable_rows.max(1),
                    usable_rows,
                    code_region_cols,
                    panel_cols,
                    code_region_cols + 1,
                    0,
                )
            }
            DebugPanelPlacement::Below => {
                let mut panel_rows = (usable_rows / 3).clamp(4, 10);
                let mut code_rows = usable_rows - panel_rows;
                if array_open {
                    std::mem::swap(&mut panel_rows, &mut code_rows);
                }
                (code_rows, panel_rows, cols, cols, 0, code_rows)
            }
            DebugPanelPlacement::Hidden => (usable_rows.max(1), 0, cols, 0, 0, 0),
        };
    let gutter_width = editor_gutter_width(code_region_cols);
    DebugLayout {
        code_rows,
        panel_rows,
        status_row: rows - 1,
        gutter_width,
        code_cols: code_region_cols.saturating_sub(gutter_width).max(1),
        code_region_cols,
        panel_cols,
        panel_x,
        panel_y,
        panel_placement,
    }
}

fn terminal_debug_layout(array_open: bool) -> DebugLayout {
    let (cols, rows) = size().unwrap_or((80, 24));
    debug_layout(cols as usize, rows as usize, array_open)
}

fn render_fullscreen_debugger(
    editor: &mut BasicEditor,
    snapshot: &crate::debugger::DebugSnapshot,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    status_message: Option<&str>,
    inspector: &mut InspectorState,
    changes: &DebugPanelChanges,
    navigation: &DebugCodeSelection,
    array_panel: &mut DebugArrayPanel,
    access: &dyn crate::debugger::DebugPauseAccess,
) -> io::Result<()> {
    let (cols, rows) = size().unwrap_or((80, 24));
    let cols = cols.max(1) as usize;
    let rows = rows.max(1) as usize;
    let layout = debug_layout(cols, rows, array_panel.is_open());
    if !layout.has_inspector() && !inspector.is_editing() {
        inspector.focused = false;
    }
    let view_line_len = debug_viewed_line_len(editor, snapshot);
    editor.ensure_debug_view_visible(layout.code_cols, layout.code_rows, view_line_len);
    let render_cases = editor_identifier_cases(&editor.lines, cases);

    let mut stdout = io::stdout();
    queue!(stdout, Hide)?;
    for screen_row in 0..layout.code_rows {
        queue!(stdout, MoveTo(0, screen_row.min(u16::MAX as usize) as u16))?;
        let mut rendered_width = 0usize;
        if let Some(line) = editor.lines.get(editor.top_line + screen_row) {
            let line_number = editor_line_number(line);
            let current = line_number == Some(snapshot.location.line);
            if layout.gutter_width > 0 {
                let gutter = render_editor_gutter(
                    ansi,
                    line_number.is_some_and(|line| editor.breakpoints.contains(&line)),
                    current,
                    !inspector.focused && editor.top_line + screen_row == editor.cursor_line,
                );
                write!(stdout, "{gutter}")?;
                rendered_width += layout.gutter_width;
            }
            let rendered = if current {
                render_debug_source_window(
                    line,
                    editor.left_col,
                    layout.code_cols,
                    snapshot.location.statement,
                    snapshot.location.source_span.as_ref(),
                    ansi,
                    Some(&render_cases),
                )
            } else {
                syntax_highlight_window_with_cases(
                    &line.iter().collect::<String>(),
                    editor.left_col,
                    layout.code_cols,
                    ansi,
                    Some(&render_cases),
                )
            };
            let rendered = if current {
                apply_debug_execution_line_style(&rendered, ansi, layout.code_cols)
            } else {
                rendered
            };
            let rendered =
                if !inspector.focused && editor.top_line + screen_row == editor.cursor_line {
                    navigation
                        .selected()
                        .filter(|target| Some(target.line) == line_number)
                        .map_or(rendered.clone(), |target| {
                            let source: String = line.iter().collect();
                            let marker = if current {
                                debug_statement_column(
                                    line,
                                    snapshot.location.statement,
                                    snapshot.location.source_span.as_ref(),
                                )
                                .map(|column| (column, 2))
                            } else {
                                None
                            };
                            let ranges = navigation::visible_statement_ranges(
                                &source,
                                &target.source_span,
                                editor.left_col,
                                layout.code_cols,
                                marker,
                            );
                            apply_debug_selection_style(&rendered, &ranges, ansi)
                        })
                } else {
                    rendered
                };
            rendered_width += visible_width(&rendered);
            write!(stdout, "{rendered}")?;
        } else if layout.gutter_width > 0 {
            write!(stdout, "{}", " ".repeat(layout.gutter_width))?;
            rendered_width = layout.gutter_width;
        }
        if rendered_width < layout.code_region_cols {
            write!(
                stdout,
                "{}",
                " ".repeat(layout.code_region_cols - rendered_width)
            )?;
        }
    }

    let array_visible = array_panel.is_open() && layout.has_inspector();
    let follow_writes = !array_panel.follow_disabled;
    let mut panel_cursor = None;
    if layout.panel_placement == DebugPanelPlacement::Right {
        for row in 0..layout.panel_rows {
            queue!(stdout, MoveTo(layout.code_region_cols as u16, row as u16))?;
            write!(stdout, "│")?;
        }
    }
    if let Some(view) = array_panel.view().filter(|_| array_visible) {
        panel_cursor = view.render_panel(
            &mut stdout,
            access,
            ansi,
            (
                layout.panel_x as u16,
                layout.panel_y as u16,
                layout.panel_cols as u16,
                layout.panel_rows as u16,
            ),
            inspector.focused,
            follow_writes,
        )?;
    } else if layout.has_inspector() {
        let panel = inspector.panel(snapshot, changes, layout.panel_cols, layout.panel_rows);
        let panel_lines = panel.render_lines(ansi, current_syntax_theme());
        let blank = " ".repeat(layout.panel_cols);
        for panel_row in 0..layout.panel_rows {
            let screen_row = layout.panel_y + panel_row;
            if screen_row >= layout.status_row {
                break;
            }
            queue!(
                stdout,
                MoveTo(
                    layout.panel_x.min(u16::MAX as usize) as u16,
                    screen_row.min(u16::MAX as usize) as u16
                )
            )?;
            let line = panel_lines
                .get(inspector.scroll + panel_row)
                .map_or(blank.as_str(), String::as_str);
            write!(stdout, "{line}")?;
        }
        panel_cursor = panel.edit_cursor().and_then(|(x, y)| {
            let row = y.checked_sub(inspector.scroll)?;
            (x < layout.panel_cols && row < layout.panel_rows)
                .then_some(((layout.panel_x + x) as u16, (layout.panel_y + row) as u16))
        });
    }

    queue!(
        stdout,
        MoveTo(0, layout.status_row.min(u16::MAX as usize) as u16)
    )?;
    let status = if let Some(message) = status_message.filter(|_| !inspector.is_editing()) {
        debug_status_message(snapshot, message)
    } else {
        debug_status(
            snapshot,
            layout.has_inspector(),
            inspector,
            array_visible,
            cols,
        )
    };
    let status_text = fit_plain_text(&status, cols);
    if ansi {
        let status_text = style_editor_status_keys(&status_text);
        write!(stdout, "{STATUS_BAR_STYLE}{status_text}{RESET}")?;
    } else {
        write!(stdout, "{status_text}")?;
    }
    if let Some((x, y)) = panel_cursor {
        queue!(stdout, MoveTo(x, y), Show)?;
    }
    stdout.flush()
}

fn debug_panel_column_count(width: usize) -> usize {
    if width >= 96 {
        3
    } else if width >= 60 {
        2
    } else {
        1
    }
}

fn debug_panel_column_width(width: usize, count: usize) -> usize {
    let count = count.max(1);
    let gap_width = " | ".chars().count();
    (width.saturating_sub(gap_width.saturating_mul(count.saturating_sub(1))) / count).max(1)
}

fn debug_panel_changed_style(theme: SyntaxTheme) -> &'static str {
    match theme {
        SyntaxTheme::Dark => DEBUG_PANEL_CHANGED_DARK_STYLE,
        SyntaxTheme::Light => DEBUG_PANEL_CHANGED_LIGHT_STYLE,
    }
}

#[cfg(test)]
fn debug_panel_lines(snapshot: &crate::debugger::DebugSnapshot, width: usize) -> Vec<String> {
    debug_panel_lines_with_changes(snapshot, &DebugPanelChanges::default(), width)
}

fn debug_panel_change_prefix(changed: bool) -> &'static str {
    if changed {
        "* "
    } else {
        "  "
    }
}

#[cfg(test)]
fn debug_panel_lines_with_changes(
    snapshot: &crate::debugger::DebugSnapshot,
    changes: &DebugPanelChanges,
    width: usize,
) -> Vec<String> {
    InspectorState::default()
        .panel(snapshot, changes, width, usize::MAX)
        .render_lines(false, SyntaxTheme::Dark)
}

fn format_debug_value(value: &crate::debugger::DebugValue) -> String {
    match value {
        crate::debugger::DebugValue::Number(value) => value.to_string(),
        crate::debugger::DebugValue::String(value) => format!("\"{}\"", escape_debug_string(value)),
    }
}

fn escape_debug_string(value: &str) -> String {
    let mut escaped = String::new();
    for ch in value.chars() {
        match ch {
            '"' => escaped.push_str("\"\""),
            '\\' => escaped.push_str("\\\\"),
            '\0' => escaped.push_str("\\0"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            ch if ch.is_control() => {
                let code = ch as u32;
                if code <= 0xff {
                    escaped.push_str(&format!("\\x{code:02X}"));
                } else {
                    escaped.push_str(&format!("\\u{{{code:04X}}}"));
                }
            }
            ch => escaped.push(ch),
        }
    }
    escaped
}

fn debug_array_kind_label(kind: crate::debugger::DebugArrayKind) -> &'static str {
    match kind {
        crate::debugger::DebugArrayKind::Number => "NUM",
        crate::debugger::DebugArrayKind::String => "STR",
    }
}

fn debug_frame_kind_label(kind: crate::debugger::DebugFrameKind) -> &'static str {
    match kind {
        crate::debugger::DebugFrameKind::Program => "MAIN",
        crate::debugger::DebugFrameKind::Gosub => "GOSUB",
        crate::debugger::DebugFrameKind::Sub => "SUB",
        crate::debugger::DebugFrameKind::Function => "FUNCTION",
        crate::debugger::DebugFrameKind::Timer => "TIMER",
        crate::debugger::DebugFrameKind::Mouse => "MOUSE",
    }
}

fn debug_pause_reason_label(reason: crate::debugger::DebugPauseReason) -> &'static str {
    match reason {
        crate::debugger::DebugPauseReason::Breakpoint => "BREAKPOINT",
        crate::debugger::DebugPauseReason::Step => "STEP",
        crate::debugger::DebugPauseReason::PauseRequested => "PAUSE",
    }
}

fn render_fullscreen_editor(
    editor: &mut BasicEditor,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
    status: &str,
) -> io::Result<()> {
    let (cols, rows) = size().unwrap_or((80, 24));
    let cols = cols.max(1) as usize;
    let rows = rows.max(1) as usize;
    let edit_rows = rows.saturating_sub(1).max(1);
    let code_cols = cols;
    editor.ensure_cursor_visible(code_cols, edit_rows);
    let render_cases = editor_identifier_cases(&editor.lines, cases);

    let mut stdout = io::stdout();
    queue!(stdout, Hide)?;
    for screen_row in 0..edit_rows {
        queue!(stdout, MoveTo(0, screen_row.min(u16::MAX as usize) as u16))?;
        let mut rendered_width = 0usize;
        if let Some(line) = editor.lines.get(editor.top_line + screen_row) {
            let line_index = editor.top_line + screen_row;
            let source: String = line.iter().collect();
            let visible_len = line.len().saturating_sub(editor.left_col).min(code_cols);
            let selection =
                editor
                    .selection_columns_for_line(line_index)
                    .and_then(|(start, end)| {
                        let visible_start = editor.left_col;
                        let visible_end = editor.left_col.saturating_add(code_cols);
                        if end <= visible_start || start >= visible_end {
                            return None;
                        }
                        let start = start.saturating_sub(visible_start).min(visible_len);
                        let end = end.saturating_sub(visible_start).min(visible_len);
                        (start < end).then_some((start, end))
                    });
            let rendered = syntax_highlight_window_with_cases(
                &source,
                editor.left_col,
                code_cols,
                ansi,
                Some(&render_cases),
            );
            let rendered = apply_selection_to_rendered(&rendered, ansi, selection);
            rendered_width += visible_width(&rendered);
            write!(stdout, "{rendered}")?;
        }
        // Avoid EL after a full-width write: terminals with pending autowrap
        // may clear the last cell instead of just the unused tail.
        if rendered_width < cols {
            queue!(stdout, Clear(ClearType::UntilNewLine))?;
        }
    }

    let status_row = rows.saturating_sub(1).min(u16::MAX as usize) as u16;
    queue!(stdout, MoveTo(0, status_row))?;
    let status_text = editor_status_line(
        status,
        editor.dirty,
        editor.cursor_line + 1,
        editor.cursor_col + 1,
        cols,
    );
    // The status line is already padded to the terminal width. Clearing after
    // it can erase the final cell on terminals that keep autowrap pending.
    if ansi {
        let status_text = style_editor_status_keys(&status_text);
        write!(stdout, "{STATUS_BAR_STYLE}{status_text}{RESET}")?;
    } else {
        write!(stdout, "{status_text}")?;
    }

    let cursor_x = editor
        .cursor_col
        .saturating_sub(editor.left_col)
        .min(code_cols - 1)
        .min(cols - 1) as u16;
    let cursor_y = editor
        .cursor_line
        .saturating_sub(editor.top_line)
        .min(edit_rows - 1) as u16;
    queue!(stdout, MoveTo(cursor_x, cursor_y), Show)?;
    stdout.flush()
}

fn apply_selection_to_rendered(
    rendered: &str,
    ansi: bool,
    selection: Option<(usize, usize)>,
) -> String {
    let Some((selection_start, selection_end)) = selection else {
        return rendered.to_string();
    };
    if !ansi || selection_start >= selection_end {
        return rendered.to_string();
    }

    let mut out = String::new();
    let mut chars = rendered.chars().peekable();
    let mut plain_index = 0usize;
    let mut selecting = false;

    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            let mut sequence = String::from(ch);
            while let Some(next) = chars.next() {
                sequence.push(next);
                if next == 'm' {
                    break;
                }
            }
            out.push_str(&sequence);
            if selecting && sequence == RESET {
                out.push_str(SELECTION_STYLE);
            }
            continue;
        }

        if plain_index == selection_start {
            out.push_str(SELECTION_STYLE);
            selecting = true;
        }
        if plain_index == selection_end {
            out.push_str(SELECTION_END_STYLE);
            selecting = false;
        }
        out.push(ch);
        plain_index += 1;
    }

    if selecting {
        out.push_str(SELECTION_END_STYLE);
    }
    out
}

fn fit_plain_text(text: &str, width: usize) -> String {
    let mut out: String = text.chars().take(width).collect();
    if out.chars().count() < width {
        out.push_str(&" ".repeat(width - out.chars().count()));
    }
    out
}

fn editor_status_line(status: &str, dirty: bool, line: usize, col: usize, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let left = format!("{} {}", if dirty { "*" } else { " " }, status);
    let right = format!("Ln {line} Col {col}");
    let right_width = right.chars().count();
    if right_width >= width {
        return fit_plain_text(&right, width);
    }

    let gap = 1usize;
    let max_left = width.saturating_sub(right_width + gap);
    let left = truncate_plain_text(&left, max_left);
    let left_width = left.chars().count();
    let spaces = width.saturating_sub(left_width + right_width);
    format!("{left}{}{right}", " ".repeat(spaces))
}

fn style_editor_status_keys(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        if let Some(token_len) = status_key_token_len(&chars, index) {
            out.push_str(STATUS_KEY_STYLE);
            for ch in &chars[index..index + token_len] {
                out.push(*ch);
            }
            out.push_str(STATUS_KEY_END_STYLE);
            index += token_len;
        } else {
            out.push(chars[index]);
            index += 1;
        }
    }
    out
}

fn status_key_token_len(chars: &[char], start: usize) -> Option<usize> {
    const TAB_AND_BACKTAB: [char; 13] = [
        'T', 'a', 'b', '/', 'S', 'h', 'i', 'f', 't', '+', 'T', 'a', 'b',
    ];
    if chars.get(start..start + TAB_AND_BACKTAB.len()) == Some(&TAB_AND_BACKTAB) {
        return Some(TAB_AND_BACKTAB.len());
    }
    if chars.get(start..start + 3) == Some(&['T', 'a', 'b']) {
        return Some(3);
    }
    if chars.get(start..start + 3) == Some(&['E', 's', 'c']) {
        return Some(3);
    }
    if chars.get(start..start + 5) == Some(&['E', 'n', 't', 'e', 'r'])
        || chars.get(start..start + 5) == Some(&['S', 'p', 'a', 'c', 'e'])
    {
        return Some(5);
    }
    if chars.get(start..start + 9) == Some(&['P', 'g', 'U', 'p', '/', 'P', 'g', 'D', 'n']) {
        return Some(9);
    }
    status_function_key_token_len(chars, start)
}

fn status_function_key_token_len(chars: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    loop {
        if chars.get(index) != Some(&'F') {
            return None;
        }
        index += 1;

        let digit_start = index;
        while chars.get(index).is_some_and(|ch| ch.is_ascii_digit()) {
            index += 1;
        }
        if index == digit_start {
            return None;
        }

        if chars.get(index) == Some(&'/')
            && chars.get(index + 1) == Some(&'F')
            && chars.get(index + 2).is_some_and(|ch| ch.is_ascii_digit())
        {
            index += 1;
            continue;
        }

        break;
    }

    Some(index - start)
}

fn truncate_plain_text(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

#[derive(Default)]
struct HistoryNavigation {
    index: Option<usize>,
    draft: Vec<char>,
}

impl HistoryNavigation {
    fn previous(&mut self, entries: &[String], buffer: &[char]) -> Option<Vec<char>> {
        if entries.is_empty() {
            return None;
        }
        let next_index = match self.index {
            Some(index) => index.saturating_sub(1),
            None => {
                self.draft = buffer.to_vec();
                entries.len() - 1
            }
        };
        self.index = Some(next_index);
        Some(entries[next_index].chars().collect())
    }

    fn next(&mut self, entries: &[String]) -> Option<Vec<char>> {
        let index = self.index?;
        if index + 1 < entries.len() {
            let next_index = index + 1;
            self.index = Some(next_index);
            Some(entries[next_index].chars().collect())
        } else {
            self.index = None;
            Some(self.draft.clone())
        }
    }

    fn reset(&mut self) {
        self.index = None;
        self.draft.clear();
    }
}

fn input_history() -> &'static Mutex<Vec<String>> {
    INPUT_HISTORY.get_or_init(|| Mutex::new(Vec::new()))
}

fn history_snapshot() -> Vec<String> {
    input_history()
        .lock()
        .map(|history| history.clone())
        .unwrap_or_default()
}

fn remember_history(line: &str) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }
    let Ok(mut history) = input_history().lock() else {
        return;
    };
    if history.last().is_some_and(|last| last == line) {
        return;
    }
    history.push(line.to_string());
}

// This guard owns only the prompt's terminal state, never an alternate screen.
struct InputLineGuard {
    owns_raw_mode: bool,
    active: bool,
}

impl InputLineGuard {
    fn enter() -> io::Result<Self> {
        let owns_raw_mode = !is_raw_mode_enabled()?;
        if owns_raw_mode {
            enable_raw_mode()?;
        }
        Ok(Self {
            owns_raw_mode,
            active: true,
        })
    }

    fn restore(&mut self) -> io::Result<()> {
        if !self.active {
            return Ok(());
        }
        // Attempt both restorations even if writing the cursor command fails.
        let cursor_result = execute!(io::stdout(), Show);
        let raw_result = if self.owns_raw_mode {
            disable_raw_mode()
        } else {
            Ok(())
        };
        if cursor_result.is_ok() && raw_result.is_ok() {
            self.active = false;
        }
        cursor_result.and(raw_result)
    }
}

impl Drop for InputLineGuard {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

#[derive(Default)]
struct InputLineDisplay {
    cursor_row: usize,
    cursor_col: usize,
    rows: Vec<String>,
    first_row: usize,
    columns: usize,
    screen_rows: usize,
    end_row: usize,
}

impl InputLineDisplay {
    fn write_frame<W: Write>(
        &mut self,
        output: &mut W,
        rendered: &str,
        cursor: usize,
        columns: usize,
        screen_rows: usize,
    ) -> io::Result<()> {
        let columns = columns.max(1);
        let screen_rows = screen_rows.max(1);
        let all_rows = input_line_rows(rendered, columns);
        let first_row = input_line_first_row(
            self.first_row,
            cursor / columns,
            all_rows.len(),
            screen_rows,
        );
        let rows = &all_rows[first_row..all_rows.len().min(first_row + screen_rows)];
        let cursor_row = cursor / columns - first_row;
        let cursor_col = cursor % columns;

        // A resize can reflow old terminal rows in host-specific ways. If the
        // old footprint no longer fits, start below the existing output rather
        // than guessing its new origin and potentially erasing earlier output.
        if !self.rows.is_empty()
            && (screen_rows < self.rows.len()
                || (columns < self.columns
                    && self.rows.iter().any(|row| visible_width(row) > columns)))
        {
            queue!(output, Hide, MoveTo(0, (screen_rows - 1) as u16))?;
            write!(output, "\r\n")?;
            self.rows.clear();
            self.cursor_row = 0;
        }

        let repaint = self.rows != rows || self.columns != columns;
        if repaint {
            queue!(output, Hide, MoveToColumn(0))?;
            if self.cursor_row > 0 {
                queue!(output, MoveUp(self.cursor_row as u16))?;
            }
            let painted_rows = rows.len().max(self.rows.len()).min(screen_rows);
            for row in 0..painted_rows {
                if row > 0 {
                    // Explicit CRLF cancels pending autowrap at the right edge.
                    write!(output, "\r\n")?;
                }
                let text = rows.get(row).map(String::as_str).unwrap_or("");
                write!(output, "{text}")?;
                if visible_width(text) < columns {
                    queue!(output, Clear(ClearType::UntilNewLine))?;
                }
            }
            queue!(output, MoveToColumn(cursor_col as u16))?;
            if painted_rows - 1 > cursor_row {
                queue!(output, MoveUp((painted_rows - 1 - cursor_row) as u16))?;
            }
            queue!(output, Show)?;
        } else if self.cursor_row != cursor_row || self.cursor_col != cursor_col {
            // Navigation alone does not need to recolour or rewrite the line.
            queue!(output, MoveToColumn(cursor_col as u16))?;
            if cursor_row < self.cursor_row {
                queue!(output, MoveUp((self.cursor_row - cursor_row) as u16))?;
            } else if cursor_row > self.cursor_row {
                queue!(output, MoveDown((cursor_row - self.cursor_row) as u16))?;
            }
        }
        self.rows = rows.to_vec();
        self.first_row = first_row;
        self.cursor_row = cursor_row;
        self.cursor_col = cursor_col;
        self.columns = columns;
        self.screen_rows = screen_rows;
        self.end_row = (visible_width(rendered).saturating_sub(1) / columns)
            .saturating_sub(first_row)
            .min(rows.len() - 1);
        Ok(())
    }

    fn finish(&self) -> io::Result<()> {
        let stdout = io::stdout();
        let mut output = io::BufWriter::new(stdout.lock());
        queue!(output, Hide, MoveToColumn(0))?;
        if self.end_row > self.cursor_row {
            queue!(output, MoveDown((self.end_row - self.cursor_row) as u16))?;
        } else if self.end_row < self.cursor_row {
            queue!(output, MoveUp((self.cursor_row - self.end_row) as u16))?;
        }
        // Do this while still in raw mode, with a defined CRLF on every host.
        write!(output, "\r\n")?;
        queue!(output, Show)?;
        output.flush()
    }
}

fn input_line_first_row(previous: usize, cursor_row: usize, rows: usize, height: usize) -> usize {
    let first = previous.min(rows.saturating_sub(height));
    if cursor_row < first {
        cursor_row
    } else if cursor_row >= first + height {
        cursor_row + 1 - height
    } else {
        first
    }
}

// Split the already-highlighted line, carrying its SGR style across row and
// viewport boundaries. As in the existing editor, each source char is one cell.
fn input_line_rows(rendered: &str, columns: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut row = String::new();
    let mut style = String::new();
    let mut width = 0;
    let mut chars = rendered.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            let mut escape = String::from(ch);
            escape.push(chars.next().unwrap());
            for next in chars.by_ref() {
                escape.push(next);
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
            if escape == RESET {
                style.clear();
            } else {
                style.push_str(&escape);
            }
            row.push_str(&escape);
        } else {
            row.push(ch);
            width += 1;
            if width == columns {
                if !style.is_empty() {
                    row.push_str(RESET);
                }
                rows.push(row);
                row = style.clone();
                width = 0;
            }
        }
    }
    if !style.is_empty() {
        row.push_str(RESET);
    }
    // Keep an empty last row at an exact width for the insertion caret.
    rows.push(row);
    rows
}

fn redraw_input_line(
    display: &mut InputLineDisplay,
    prompt: &str,
    buffer: &[char],
    cursor: usize,
    ansi: bool,
    cases: Option<&HashMap<String, String>>,
) -> io::Result<()> {
    let text: String = buffer.iter().collect();
    let rendered = format!(
        "{prompt}{}",
        syntax_highlight_raw_with_cases(&text, ansi, cases)
    );
    let cursor_col =
        visible_width(prompt) + visible_width(&buffer[..cursor].iter().collect::<String>());
    let (columns, rows) = size().unwrap_or((80, 24));
    let stdout = io::stdout();
    // Buffer the entire update, including control sequences, before publishing
    // it. Queue on this writer (not Vec<u8>) also preserves crossterm's WinAPI
    // fallback ordering on consoles that do not support VT sequences.
    let capacity = rendered
        .len()
        .saturating_mul(2)
        .saturating_add(rows as usize * 128)
        .saturating_add(256);
    let mut output = io::BufWriter::with_capacity(capacity, stdout.lock());
    display.write_frame(
        &mut output,
        &rendered,
        cursor_col,
        columns as usize,
        rows as usize,
    )?;
    output.flush()
}

#[cfg(test)]
fn normalized_cursor_position(text: &str, cursor: usize) -> usize {
    if cursor_after_unfinished_colon_separator(text, cursor) {
        return normalize_code(text).chars().count();
    }

    let normalized = normalize_code_for_editing_marked(&mark_cursor(text, cursor));
    normalized
        .chars()
        .position(|ch| ch == CURSOR_MARKER)
        .unwrap_or(cursor)
}

fn mark_cursor(text: &str, cursor: usize) -> String {
    let mut marked = String::new();
    let mut inserted = false;
    for (idx, ch) in text.chars().enumerate() {
        if idx == cursor {
            marked.push(CURSOR_MARKER);
            inserted = true;
        }
        marked.push(ch);
    }
    if !inserted {
        marked.push(CURSOR_MARKER);
    }
    marked
}

#[cfg(test)]
fn cursor_after_unfinished_colon_separator(text: &str, cursor: usize) -> bool {
    if cursor == 0 {
        return false;
    }
    let chars: Vec<char> = text.chars().collect();
    if cursor > chars.len() || chars[cursor - 1] != ':' {
        return false;
    }
    if chars[cursor..].iter().any(|ch| !ch.is_whitespace()) {
        return false;
    }

    let prefix: String = chars[..cursor].iter().collect();
    split_listing_statements(&prefix).trailing_separator
}

fn is_ctrl_c_key(ch: char, modifiers: KeyModifiers) -> bool {
    matches!(ch, 'c' | 'C') && modifiers.contains(KeyModifiers::CONTROL)
}

fn should_insert_key_char(ch: char, modifiers: KeyModifiers) -> bool {
    if ch.is_control() {
        return false;
    }
    if !modifiers.contains(KeyModifiers::CONTROL) {
        return true;
    }
    modifiers.contains(KeyModifiers::ALT) && !ch.is_ascii_alphanumeric()
}

// Materialize assistance only on insertion, allowing generated characters to be deleted.
fn materialize_prompt_assistance(buffer: &mut Vec<char>, cursor: &mut usize) {
    let text: String = buffer.iter().collect();
    let marked = normalize_editing_assistance(&mark_cursor(&text, *cursor), true);
    if let Some(position) = marked.chars().position(|ch| ch == CURSOR_MARKER) {
        *buffer = marked.chars().filter(|ch| *ch != CURSOR_MARKER).collect();
        *cursor = position.min(buffer.len());
    }
}

fn insert_editing_buffer_char(buffer: &mut Vec<char>, cursor: &mut usize, ch: char) {
    let text: String = buffer.iter().collect();
    let file_command = ["LOAD ", "SAVE ", "RUN ", "MERGE ", "CHAIN "]
        .iter()
        .any(|command| {
            text.trim_start()
                .get(..command.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(command))
        });
    if file_command {
        let tail: String = buffer[*cursor..].iter().collect();
        // Accept the real suffix as well as the closing quote without duplicating it.
        if tail.starts_with(".bas\"") && quote_at_cursor_is_closing(buffer, *cursor + 4) {
            if ch == '.' {
                buffer.drain(*cursor..*cursor + 4);
            } else if ch == '"' {
                *cursor += 5;
                return;
            }
        }
    }
    if ch == '"' && quote_at_cursor_is_closing(buffer, *cursor) {
        *cursor += 1;
        return;
    }
    buffer.insert(*cursor, ch);
    *cursor += 1;
}

#[cfg(test)]
fn accept_editing_buffer_virtual_quote(buffer: &mut Vec<char>, cursor: &mut usize) -> bool {
    if !cursor_on_virtual_closing_quote(buffer, *cursor) {
        return false;
    }
    buffer.insert(*cursor, '"');
    *cursor += 1;
    true
}

#[cfg(test)]
fn finish_editing_buffer(buffer: &mut Vec<char>, cursor: &mut usize) -> String {
    accept_editing_buffer_virtual_quote(buffer, cursor);
    buffer.iter().collect()
}

#[cfg(test)]
fn cursor_on_virtual_closing_quote(line: &[char], cursor: usize) -> bool {
    cursor == line.len() && line.iter().filter(|ch| **ch == '"').count() % 2 == 1
}

fn quote_at_cursor_is_closing(line: &[char], cursor: usize) -> bool {
    if cursor >= line.len() || line[cursor] != '"' {
        return false;
    }
    line[..cursor].iter().filter(|ch| **ch == '"').count() % 2 == 1
}

fn visible_width(text: &str) -> usize {
    let mut width = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            width += 1;
        }
    }
    width
}

#[cfg(unix)]
mod runtime_raw {
    use super::{RuntimeRawModeGuard, RuntimeRawModeSuspendGuard, TerminalInputDecoder};
    use std::io::{self, IsTerminal};
    use std::mem;
    use std::ptr;
    use std::sync::{Mutex, OnceLock};
    use std::thread;
    use std::time::{Duration, Instant};

    const STDIN_FD: libc::c_int = 0;

    #[derive(Default)]
    struct RawState {
        depth: usize,
        suspend_depth: usize,
        original: Option<libc::termios>,
        input_decoder: TerminalInputDecoder,
    }

    fn state() -> &'static Mutex<RawState> {
        static STATE: OnceLock<Mutex<RawState>> = OnceLock::new();
        STATE.get_or_init(|| Mutex::new(RawState::default()))
    }

    pub(super) fn enter() -> io::Result<RuntimeRawModeGuard> {
        if !io::stdin().is_terminal() {
            return Ok(RuntimeRawModeGuard::inactive());
        }
        let mut state = state()
            .lock()
            .map_err(|_| io::Error::new(io::ErrorKind::Other, "terminal raw state poisoned"))?;
        if state.depth == 0 {
            let original = get_attrs()?;
            if state.suspend_depth == 0 {
                set_attrs(&runtime_attrs(original))?;
            }
            state.original = Some(original);
        } else if state.suspend_depth == 0 {
            if let Some(original) = state.original {
                set_attrs(&runtime_attrs(original))?;
            }
        }
        state.depth += 1;
        Ok(RuntimeRawModeGuard { active: true })
    }

    pub(super) fn leave() -> io::Result<()> {
        let mut state = state()
            .lock()
            .map_err(|_| io::Error::new(io::ErrorKind::Other, "terminal raw state poisoned"))?;
        if state.depth == 0 {
            return Ok(());
        }
        state.depth -= 1;
        if state.depth == 0 {
            if let Some(original) = state.original {
                set_attrs(&original)?;
            }
            state.original = None;
            state.suspend_depth = 0;
            state.input_decoder.clear();
        }
        Ok(())
    }

    pub(super) fn suspend() -> io::Result<RuntimeRawModeSuspendGuard> {
        let mut state = state()
            .lock()
            .map_err(|_| io::Error::new(io::ErrorKind::Other, "terminal raw state poisoned"))?;
        let Some(original) = state.original else {
            return Ok(RuntimeRawModeSuspendGuard::inactive());
        };
        if state.depth == 0 {
            return Ok(RuntimeRawModeSuspendGuard::inactive());
        }
        if state.suspend_depth == 0 {
            set_attrs(&original)?;
        }
        state.suspend_depth += 1;
        Ok(RuntimeRawModeSuspendGuard { active: true })
    }

    pub(super) fn resume() -> io::Result<()> {
        let mut state = state()
            .lock()
            .map_err(|_| io::Error::new(io::ErrorKind::Other, "terminal raw state poisoned"))?;
        if state.suspend_depth == 0 {
            return Ok(());
        }
        state.suspend_depth -= 1;
        if state.suspend_depth == 0 && state.depth > 0 {
            if let Some(original) = state.original {
                set_attrs(&runtime_attrs(original))?;
            }
        }
        Ok(())
    }

    pub(super) fn read_key_code() -> Option<u8> {
        if !io::stdin().is_terminal() {
            thread::sleep(Duration::from_micros(500));
            return None;
        }

        let mut state = state().lock().ok()?;
        let mut ready = false;
        unsafe {
            let mut readfds: libc::fd_set = mem::zeroed();
            libc::FD_ZERO(&mut readfds);
            libc::FD_SET(STDIN_FD, &mut readfds);
            let mut timeout = libc::timeval {
                tv_sec: 0,
                tv_usec: 0,
            };
            let result = libc::select(
                STDIN_FD + 1,
                &mut readfds,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut timeout,
            );
            if result > 0 && libc::FD_ISSET(STDIN_FD, &readfds) {
                ready = true;
            }
        }

        if ready {
            let mut byte = 0u8;
            let read =
                unsafe { libc::read(STDIN_FD, (&mut byte as *mut u8).cast::<libc::c_void>(), 1) };
            if read == 1 {
                state.input_decoder.push(byte);
                if let Some(code) = state.input_decoder.next_code(Instant::now()) {
                    return Some(code);
                }
            }
        }

        if let Some(code) = state.input_decoder.next_code(Instant::now()) {
            return Some(code);
        }

        drop(state);
        thread::sleep(Duration::from_micros(500));
        None
    }

    pub(super) fn clear_pending_input() {
        if let Ok(mut state) = state().lock() {
            state.input_decoder.clear();
        }
    }

    fn get_attrs() -> io::Result<libc::termios> {
        let mut attrs = unsafe { mem::zeroed::<libc::termios>() };
        let result = unsafe { libc::tcgetattr(STDIN_FD, &mut attrs) };
        if result == 0 {
            Ok(attrs)
        } else {
            Err(io::Error::last_os_error())
        }
    }

    fn set_attrs(attrs: &libc::termios) -> io::Result<()> {
        let result = unsafe { libc::tcsetattr(STDIN_FD, libc::TCSANOW, attrs) };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    fn runtime_attrs(original: libc::termios) -> libc::termios {
        let mut attrs = original;
        attrs.c_lflag &= !(libc::ICANON | libc::ECHO);
        attrs.c_cc[libc::VMIN] = 0;
        attrs.c_cc[libc::VTIME] = 0;
        attrs
    }
}

#[cfg(not(unix))]
mod runtime_raw {
    use super::{RuntimeRawModeGuard, RuntimeRawModeSuspendGuard};
    use std::io;

    pub(super) fn enter() -> io::Result<RuntimeRawModeGuard> {
        Ok(RuntimeRawModeGuard::inactive())
    }

    pub(super) fn leave() -> io::Result<()> {
        Ok(())
    }

    pub(super) fn suspend() -> io::Result<RuntimeRawModeSuspendGuard> {
        Ok(RuntimeRawModeSuspendGuard::inactive())
    }

    pub(super) fn resume() -> io::Result<()> {
        Ok(())
    }

    pub(super) fn read_key_code() -> Option<u8> {
        None
    }

    pub(super) fn clear_pending_input() {}
}

fn normalize_main_code(code: &str) -> String {
    normalize_main_code_inner(code, false)
}

fn normalize_main_code_for_editing_marked(code: &str) -> String {
    normalize_main_code_inner(code, true)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ContextualImmediateCommand {
    Help,
    Profile,
    Pack,
}

fn contextual_immediate_command(line: &str) -> Option<ContextualImmediateCommand> {
    if line.trim().eq_ignore_ascii_case("PROFILE") {
        return Some(ContextualImmediateCommand::Profile);
    }
    if is_help_immediate_line(line) {
        return Some(ContextualImmediateCommand::Help);
    }
    let line = line.trim();
    if !line.get(..4)?.eq_ignore_ascii_case("PACK") {
        return None;
    }
    let rest = &line[4..];
    (rest.is_empty()
        || (rest.starts_with(char::is_whitespace) && rest.trim_start().starts_with('"')))
    .then_some(ContextualImmediateCommand::Pack)
}

pub(crate) fn is_help_immediate_line(line: &str) -> bool {
    let command = line.trim();
    let Some(prefix) = command.get(..4) else {
        return false;
    };
    if !prefix.eq_ignore_ascii_case("HELP") {
        return false;
    }
    let rest = &command[4..];
    if rest.is_empty() {
        return true;
    }
    if !rest.starts_with(char::is_whitespace) {
        return false;
    }
    let topic = rest.trim();
    if topic == "'" {
        return true;
    }
    !topic.contains(['=', ':', '\''])
}

fn highlight_help_topic(line: &str, palette: SyntaxPalette) -> Option<String> {
    let command_start = line.len() - line.trim_start().len();
    let command_end = command_start + "HELP".len();
    let topic_start = line.len() - line[command_end..].trim_start().len();
    let topic_end = line.trim_end().len();
    let topic = line.get(topic_start..topic_end)?;
    let key = help::normalized_key(topic);
    let entry = language::topic(&key)?;
    let style = if matches!(
        entry.kind,
        language::TopicKind::Statement | language::TopicKind::Metacommand
    ) || language::is_keyword(&key)
    {
        palette.keyword
    } else {
        palette.other
    };
    let topic_upper = topic.to_ascii_uppercase();
    let mut out = String::new();
    for (text, style) in [
        (&line[..command_start], palette.other),
        ("HELP", palette.keyword),
        (&line[command_end..topic_start], palette.other),
        (topic_upper.as_str(), style),
        (&line[topic_end..], palette.other),
    ] {
        if !text.is_empty() {
            push_styled(&mut out, style, text);
        }
    }
    Some(out)
}

fn uppercase_leading_help(line: &mut String) {
    let mut command_chars = 0usize;
    let mut command_started = false;
    *line = line
        .chars()
        .map(|ch| {
            if !command_started && ch.is_whitespace() {
                return ch;
            }
            command_started = true;
            if ch == CURSOR_MARKER {
                return ch;
            }
            if command_chars < 4 {
                command_chars += 1;
                ch.to_ascii_uppercase()
            } else {
                ch
            }
        })
        .collect();
}

fn is_contextual_subcommand(word: &str, chars: &[char], start: usize) -> bool {
    let command_words: &[&str] = if ["FULL", "SYNC", "ANTIALIAS", "BILINEAR", "MIPMAP"]
        .iter()
        .any(|name| word.eq_ignore_ascii_case(name))
    {
        &["SCREEN"]
    } else if word.eq_ignore_ascii_case("DEL") {
        &["SPRITE"]
    } else if word.eq_ignore_ascii_case("WHEEL") {
        &["MOUSE", "ON"]
    } else {
        return false;
    };
    let skip_space = |mut end: usize| {
        while end > 0 && (chars[end - 1].is_whitespace() || chars[end - 1] == CURSOR_MARKER) {
            end -= 1;
        }
        end
    };
    let word_start = |mut end: usize| {
        while end > 0 && (is_ident_char(chars[end - 1]) || chars[end - 1] == CURSOR_MARKER) {
            end -= 1;
        }
        end
    };
    let word = |start: usize, end: usize| {
        chars[start..end]
            .iter()
            .filter(|ch| **ch != CURSOR_MARKER)
            .collect::<String>()
    };
    let mut command_start = start;
    for expected in command_words {
        let command_end = skip_space(command_start);
        command_start = word_start(command_end);
        if !word(command_start, command_end).eq_ignore_ascii_case(expected) {
            return false;
        }
    }
    let before = skip_space(command_start);
    if before == 0 || chars[before - 1] == ':' {
        return true;
    }
    let previous = word(word_start(before), before);
    if previous.eq_ignore_ascii_case("THEN") || previous.eq_ignore_ascii_case("ELSE") {
        return true;
    }
    // A line number is also a statement boundary. The caller already excludes
    // strings, DATA and comments; these words remain identifiers elsewhere.
    chars[..before]
        .iter()
        .filter(|ch| **ch != CURSOR_MARKER)
        .all(|ch| ch.is_ascii_digit() || ch.is_whitespace())
}

fn is_contextual_import_keyword(word: &str, chars: &[char], start: usize, end: usize) -> bool {
    word.eq_ignore_ascii_case("IMPORT")
        && chars[..start]
            .iter()
            .all(|ch| ch.is_ascii_digit() || ch.is_whitespace() || *ch == CURSOR_MARKER)
        && matches!(
            chars[end..]
                .iter()
                .copied()
                .find(|ch| !ch.is_whitespace() && *ch != CURSOR_MARKER),
            None | Some('"')
        )
}

pub(crate) fn import_alias_offset(source: &str) -> Option<usize> {
    let code = split_line_number(source).map_or(source, |(_, code)| code);
    let code = code.trim_start();
    if !code.get(..6)?.eq_ignore_ascii_case("IMPORT") {
        return None;
    }
    let path = code[6..].trim_start().strip_prefix('"')?;
    let (_, tail) = path.split_once('"')?;
    let tail = tail.strip_prefix(char::is_whitespace)?.trim_start();
    if !tail.get(..2)?.eq_ignore_ascii_case("AS") {
        return None;
    }
    let alias = tail[2..].strip_prefix(char::is_whitespace)?.trim_start();
    alias
        .starts_with(is_ident_start)
        .then_some(source.len() - alias.len())
}

fn qualified_member_start(chars: &[char], end: usize) -> Option<usize> {
    (chars.get(end) == Some(&'.') && chars.get(end + 1).copied().is_some_and(is_ident_start))
        .then_some(end + 1)
}

fn normalize_main_code_inner(code: &str, editing: bool) -> String {
    let mut out = String::new();
    let chars: Vec<char> = code.chars().collect();
    let code_spans = contextual_code_spans(&chars);
    let import_alias = import_alias_offset(code).map(|offset| code[..offset].chars().count());
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            out.push(ch);
            i += 1;
            let mut closed = false;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '"' {
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                out.push('"');
            }
            continue;
        }
        if is_number_start_at(&chars, i, editing) {
            let start = i;
            let (end, contains_marker) = scan_number_token(&chars, i, editing);
            i = end;
            let raw = chars[start..i].iter().collect::<String>();
            if editing && contains_marker {
                out.push_str(&raw);
            } else {
                out.push_str(&canonicalize_number(&raw));
            }
            continue;
        }
        if is_ident_start(ch) {
            let start = i;
            i += 1;
            while i < chars.len()
                && (is_ident_char(chars[i]) || (editing && chars[i] == CURSOR_MARKER))
            {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            // The caret is not a token boundary. Keep the typed case in the
            // editable buffer: live highlighting may show a keyword in capitals,
            // but extending or joining it must recover the original spelling.
            let upper: String = word
                .chars()
                .filter(|ch| *ch != CURSOR_MARKER)
                .map(|ch| ch.to_ascii_uppercase())
                .collect();
            let displayed_word = if editing { &word } else { &upper };
            if code_spans.labels.contains(&(start, i))
                || import_alias == Some(start)
                || qualified_member_start(&chars, i).is_some()
            {
                out.push_str(&word);
            } else if upper == "REM" && token_boundary(&chars, start, i) {
                out.push_str(displayed_word);
                out.extend(chars[i..].iter());
                return out;
            } else if upper == "DATA" && token_boundary(&chars, start, i) {
                // DATA fields are literal text, including unquoted words. New
                // keywords must never change stored data (e.g. "días" -> "díAS").
                out.push_str(displayed_word);
                if chars.get(i) == Some(&'\t') {
                    out.push(' ');
                    i += 1;
                }
                let mut quoted = false;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == ':' && !quoted {
                        break;
                    }
                    if ch == '"' {
                        quoted = !quoted;
                    }
                    out.push(ch);
                    i += 1;
                }
            } else if (is_known_word(&upper)
                || code_spans.keywords.contains(&start)
                || code_spans.mat_calls.contains(&start)
                || is_contextual_subcommand(&upper, &chars, start)
                || is_contextual_import_keyword(&upper, &chars, start, i))
                && token_boundary(&chars, start, i)
            {
                out.push_str(displayed_word);
                if matches!(
                    upper.as_str(),
                    "LOAD"
                        | "SAVE"
                        | "RUN"
                        | "IMPORT"
                        | "CHAIN"
                        | "MERGE"
                        | "CAT"
                        | "FILES"
                        | "CD"
                        | "PRINT"
                        | "USING"
                        | "GPRINT"
                        | "LABEL"
                ) {
                    let mut probe = i;
                    while probe < chars.len() && chars[probe] == ' ' {
                        probe += 1;
                    }
                    if probe < chars.len() && chars[probe] == '"' && i == probe {
                        out.push(' ');
                    }
                }
            } else if !editing && upper.starts_with("FN") && word.len() > 2 {
                out.push_str("FN");
                out.push_str(&word[2..].to_ascii_uppercase());
            } else {
                out.push_str(&word);
            }
            continue;
        }
        // Grammar whitespace is normalized without touching strings, DATA or REM text.
        out.push(if ch == '\t' { ' ' } else { ch });
        i += 1;
    }
    out
}

fn is_number_start_at(chars: &[char], index: usize, allow_cursor_marker: bool) -> bool {
    let mut probe = index;
    if allow_cursor_marker && chars.get(probe) == Some(&CURSOR_MARKER) {
        probe += 1;
    }
    let Some(ch) = chars.get(probe).copied() else {
        return false;
    };
    ch.is_ascii_digit()
        || (ch == '.'
            && next_non_marker(chars, probe + 1, allow_cursor_marker)
                .is_some_and(|next| next.is_ascii_digit()))
}

fn scan_number_token(chars: &[char], start: usize, allow_cursor_marker: bool) -> (usize, bool) {
    let mut index = start;
    let mut contains_marker = false;
    while index < chars.len() {
        let ch = chars[index];
        if allow_cursor_marker && ch == CURSOR_MARKER {
            contains_marker = true;
            index += 1;
        } else if ch.is_ascii_digit() || ch == '.' {
            index += 1;
        } else {
            break;
        }
    }

    if index < chars.len() && matches!(chars[index], 'e' | 'E') {
        index += 1;
        while index < chars.len() && allow_cursor_marker && chars[index] == CURSOR_MARKER {
            contains_marker = true;
            index += 1;
        }
        if index < chars.len() && matches!(chars[index], '+' | '-') {
            index += 1;
        }
        while index < chars.len() {
            let ch = chars[index];
            if allow_cursor_marker && ch == CURSOR_MARKER {
                contains_marker = true;
                index += 1;
            } else if ch.is_ascii_digit() {
                index += 1;
            } else {
                break;
            }
        }
    }

    (index, contains_marker)
}

fn next_non_marker(chars: &[char], mut index: usize, allow_cursor_marker: bool) -> Option<char> {
    while index < chars.len() {
        let ch = chars[index];
        if allow_cursor_marker && ch == CURSOR_MARKER {
            index += 1;
            continue;
        }
        return Some(ch);
    }
    None
}

fn format_colon_separators(source: &str) -> String {
    if is_label_declaration(source) {
        return source.to_string();
    }
    let (prefix, body) = split_line_number(source).unwrap_or(("", source));
    let statements = split_listing_statements(body);
    if !statements.changed {
        return source.to_string();
    }
    let mut formatted = format!("{prefix}{}", statements.items.join(" : "));
    if statements.trailing_separator && !statements.items.is_empty() {
        formatted.push_str(" :");
    }
    formatted
}

struct ListingStatements {
    items: Vec<String>,
    trailing_separator: bool,
    changed: bool,
}

fn split_listing_statements(code: &str) -> ListingStatements {
    let chars: Vec<char> = code.chars().collect();
    let mut statements = Vec::new();
    let mut buffer = String::new();
    let mut i = 0usize;
    let mut in_string = false;
    let mut in_data = false;
    let mut paren_depth = 0usize;
    let mut trailing_separator = false;
    let mut changed = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            in_string = !in_string;
            buffer.push(ch);
            trailing_separator = false;
            i += 1;
            continue;
        }

        if !in_string
            && !in_data
            && paren_depth == 0
            && formatter_keyword_end(&chars, i, "REM").is_some()
        {
            let mut rem = String::new();
            if buffer
                .chars()
                .all(|ch| ch.is_whitespace() || ch == CURSOR_MARKER)
            {
                rem.push_str(&buffer);
            } else {
                push_statement(&mut statements, &buffer);
            }
            rem.extend(chars[i..].iter());
            push_statement(&mut statements, &rem);
            return ListingStatements {
                items: statements,
                trailing_separator: false,
                changed,
            };
        }

        if !in_string && !in_data && paren_depth == 0 {
            if let Some(end) = formatter_keyword_end(&chars, i, "DATA") {
                buffer.extend(chars[i..end].iter());
                in_data = true;
                trailing_separator = false;
                i = end;
                continue;
            }
        }

        if !in_string
            && !in_data
            && paren_depth == 0
            && formatter_keyword_end(&chars, i, "IF")
                .is_some_and(|end| chars.get(end) == Some(&' '))
        {
            let previous: Vec<char> = chars[..i]
                .iter()
                .copied()
                .filter(|ch| *ch != CURSOR_MARKER)
                .collect();
            let mut prev = previous.len();
            while prev > 0 && previous[prev - 1] == ' ' {
                prev -= 1;
            }
            if prev > 0 && previous[prev - 1] == ':' {
                prev -= 1;
                while prev > 0 && previous[prev - 1] == ' ' {
                    prev -= 1;
                }
            }
            let after_else = prev >= 4
                && previous[prev - 4..prev]
                    .iter()
                    .collect::<String>()
                    .eq_ignore_ascii_case("ELSE")
                && (prev < 5 || !previous[prev - 5].is_ascii_alphanumeric());
            if !after_else {
                let mut if_source = String::new();
                if buffer
                    .chars()
                    .all(|ch| ch.is_whitespace() || ch == CURSOR_MARKER)
                {
                    if_source.push_str(&buffer);
                } else {
                    push_statement(&mut statements, &buffer);
                }
                if_source.extend(chars[i..].iter());
                let if_block = compact_inline_colon_separators(&if_source);
                changed |= if_block != if_source;
                push_statement(&mut statements, &if_block);
                return ListingStatements {
                    items: statements,
                    trailing_separator: false,
                    changed,
                };
            }
        }

        // A colon inside an array reference is a range, whose spacing is left
        // alone just like commas and equals signs within the statement.
        if ch == ':' && !in_string && (in_data || paren_depth == 0) {
            push_statement(&mut statements, &buffer);
            buffer.clear();
            in_data = false;
            trailing_separator = true;
            changed = true;
            i += 1;
            continue;
        }

        if !in_string && !in_data {
            match ch {
                '(' => paren_depth += 1,
                ')' => paren_depth = paren_depth.saturating_sub(1),
                _ => {}
            }
        }
        buffer.push(ch);
        if !ch.is_whitespace() {
            trailing_separator = false;
        }
        i += 1;
    }

    push_statement(&mut statements, &buffer);
    ListingStatements {
        items: statements,
        trailing_separator,
        changed,
    }
}

fn push_statement(statements: &mut Vec<String>, statement: &str) {
    let trimmed = statement.trim();
    if !trimmed.is_empty() {
        statements.push(trimmed.to_string());
    }
}

// A caret may occur anywhere in a keyword, but it must not split an identifier
// such as IFoo or FNIF into a formatter keyword. Return the real source end so
// callers retain every marker when copying the matched spelling.
fn formatter_keyword_end(chars: &[char], start: usize, keyword: &str) -> Option<usize> {
    if chars[..start]
        .iter()
        .rev()
        .find(|ch| **ch != CURSOR_MARKER)
        .is_some_and(|ch| is_ident_char(*ch))
    {
        return None;
    }
    let mut end = start;
    for expected in keyword.chars() {
        while chars.get(end) == Some(&CURSOR_MARKER) {
            end += 1;
        }
        if !chars.get(end)?.eq_ignore_ascii_case(&expected) {
            return None;
        }
        end += 1;
    }
    while chars.get(end) == Some(&CURSOR_MARKER) {
        end += 1;
    }
    (!chars.get(end).is_some_and(|ch| is_ident_char(*ch))).then_some(end)
}

fn compact_inline_colon_separators(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut in_string = false;
    let mut in_data = false;
    let mut paren_depth = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            in_string = !in_string;
            out.push(ch);
            i += 1;
            continue;
        }
        if !in_string && !in_data && paren_depth == 0 {
            if ch == '\'' || formatter_keyword_end(&chars, i, "REM").is_some() {
                out.extend(chars[i..].iter());
                break;
            }
            if let Some(end) = formatter_keyword_end(&chars, i, "DATA") {
                out.extend(chars[i..end].iter());
                i = end;
                in_data = true;
                continue;
            }
        }
        // Retain the existing compact THEN/ELSE separators, while leaving
        // the spacing of subarray ranges untouched inside either branch.
        if ch == ':' && !in_string && (in_data || paren_depth == 0) {
            compact_colon(&chars, &mut i, &mut out);
            in_data = false;
            continue;
        }
        if !in_string && !in_data {
            match ch {
                '(' => paren_depth += 1,
                ')' => paren_depth = paren_depth.saturating_sub(1),
                _ => {}
            }
        }
        out.push(ch);
        i += 1;
    }

    out
}

fn compact_colon(chars: &[char], index: &mut usize, out: &mut String) {
    let mut marker = false;
    while let Some(ch) = out.chars().next_back() {
        if ch == CURSOR_MARKER {
            marker = true;
        } else if !ch.is_whitespace() {
            break;
        }
        out.pop();
    }
    if marker {
        out.push(CURSOR_MARKER);
    }
    out.push(':');
    *index += 1;
    while let Some(&ch) = chars.get(*index) {
        if ch == CURSOR_MARKER {
            out.push(ch);
        } else if !ch.is_whitespace() {
            break;
        }
        *index += 1;
    }
}

fn canonicalize_number(raw: &str) -> String {
    if raw.contains('e') || raw.contains('E') {
        let Ok(value) = raw.parse::<f64>() else {
            return raw.to_string();
        };
        if !value.is_finite() {
            return raw.trim_start_matches('+').to_string();
        }
        if value == 0.0 {
            return "0".to_string();
        }
        let scientific = format!("{value:.14e}");
        let Some((mantissa, exponent)) = scientific.split_once('e') else {
            return raw.to_string();
        };
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let exponent = exponent.parse::<i32>().unwrap_or(0);
        return format!("{mantissa}E{exponent:+}");
    }
    canonicalize_decimal_number(raw)
}

fn canonicalize_decimal_number(raw: &str) -> String {
    let text = raw.trim_start_matches('+');
    let (negative, unsigned) = text
        .strip_prefix('-')
        .map_or((false, text), |rest| (true, rest));
    let mut parts = unsigned.split('.');
    let int_raw = parts.next().unwrap_or_default();
    let frac_raw = parts.next();
    if parts.next().is_some()
        || (!int_raw.chars().all(|ch| ch.is_ascii_digit()))
        || frac_raw.is_some_and(|frac| !frac.chars().all(|ch| ch.is_ascii_digit()))
        || (int_raw.is_empty() && frac_raw.is_none_or(str::is_empty))
    {
        return text.to_string();
    }

    let mut int_part = trim_leading_decimal_zeros(int_raw).to_string();
    let mut frac_part = frac_raw.unwrap_or_default().to_string();
    if frac_part.len() > 14 {
        let kept = frac_part[..14].to_string();
        let dropped = &frac_part[14..];
        let round_up = decimal_rounds_up_half_even(&kept, dropped);
        frac_part = kept;
        if round_up {
            (int_part, frac_part) = increment_fixed_decimal(&int_part, &frac_part, 14);
        }
    }

    while frac_part.ends_with('0') {
        frac_part.pop();
    }
    if int_part == "0" && frac_part.is_empty() {
        "0".to_string()
    } else if frac_part.is_empty() {
        format!("{}{}", if negative { "-" } else { "" }, int_part)
    } else {
        format!(
            "{}{}.{}",
            if negative { "-" } else { "" },
            int_part,
            frac_part
        )
    }
}

fn trim_leading_decimal_zeros(text: &str) -> &str {
    let trimmed = text.trim_start_matches('0');
    if trimmed.is_empty() {
        "0"
    } else {
        trimmed
    }
}

fn decimal_rounds_up_half_even(kept: &str, dropped: &str) -> bool {
    let mut chars = dropped.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if first > '5' {
        return true;
    }
    if first < '5' {
        return false;
    }
    if chars.any(|ch| ch != '0') {
        return true;
    }
    kept.as_bytes()
        .last()
        .is_some_and(|digit| (digit - b'0') % 2 == 1)
}

fn increment_fixed_decimal(int_part: &str, frac_part: &str, frac_width: usize) -> (String, String) {
    let mut digits = format!("{int_part}{frac_part}").into_bytes();
    let mut index = digits.len();
    let mut carry = true;
    while carry && index > 0 {
        index -= 1;
        if digits[index] == b'9' {
            digits[index] = b'0';
        } else {
            digits[index] += 1;
            carry = false;
        }
    }
    if carry {
        digits.insert(0, b'1');
    }
    let split = digits.len().saturating_sub(frac_width);
    let int_part = String::from_utf8(digits[..split].to_vec()).unwrap_or_else(|_| "0".to_string());
    let frac_part = String::from_utf8(digits[split..].to_vec()).unwrap_or_default();
    (trim_leading_decimal_zeros(&int_part).to_string(), frac_part)
}

fn highlight_main(
    text: &str,
    palette: SyntaxPalette,
    mut contextual_immediate: Option<ContextualImmediateCommand>,
) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let code_spans = contextual_code_spans(&chars);
    let import_alias = import_alias_offset(text).map(|offset| text[..offset].chars().count());
    let mut i = 0usize;
    let mut after_def = false;
    let mut expect_sub_name = false;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            let start = i;
            i += 1;
            while i < chars.len() {
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            push_styled(
                &mut out,
                palette.string,
                &chars[start..i].iter().collect::<String>(),
            );
            continue;
        }
        if is_ident_start(ch) {
            let start = i;
            i += 1;
            while i < chars.len() && is_ident_char(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let upper = word.to_ascii_uppercase();
            let contextual_keyword = match contextual_immediate {
                Some(ContextualImmediateCommand::Help) => {
                    upper == "HELP" && chars[..start].iter().all(|ch| ch.is_whitespace())
                }
                Some(ContextualImmediateCommand::Profile) => {
                    upper == "PROFILE" && chars[..start].iter().all(|ch| ch.is_whitespace())
                }
                Some(ContextualImmediateCommand::Pack) => {
                    matches!(upper.as_str(), "ID" | "INCLUDE" | "PERSIST" | "GUI")
                        || (upper == "PACK" && chars[..start].iter().all(|ch| ch.is_whitespace()))
                }
                None => false,
            };
            if contextual_keyword {
                push_styled(&mut out, palette.keyword, &upper);
            } else if code_spans.labels.contains(&(start, i)) {
                push_styled(&mut out, palette.label, &word);
                after_def = false;
            } else if import_alias == Some(start) {
                push_styled(&mut out, palette.import_alias, &word);
            } else if let Some(member_start) = qualified_member_start(&chars, i)
                .filter(|_| !word.contains('$'))
                .filter(|&member_start| {
                    expect_sub_name || matches!(chars[member_start..], ['F' | 'f', 'N' | 'n', ..])
                })
            {
                push_styled(&mut out, palette.import_alias, &word);
                push_styled(&mut out, palette.other, ".");
                i = member_start + 1;
                while i < chars.len() && is_ident_char(chars[i]) {
                    i += 1;
                }
                let member: String = chars[member_start..i]
                    .iter()
                    .map(char::to_ascii_uppercase)
                    .collect();
                let style = if expect_sub_name {
                    palette.keyword
                } else {
                    palette.other
                };
                push_styled(&mut out, style, &member);
                expect_sub_name = false;
                after_def = false;
            } else if expect_sub_name {
                push_styled(&mut out, palette.keyword, &upper);
                expect_sub_name = false;
                after_def = false;
            } else if upper == "REM" && token_boundary(&chars, start, i) {
                push_styled(&mut out, palette.keyword, "REM");
                push_styled(
                    &mut out,
                    palette.comment,
                    &chars[i..].iter().collect::<String>(),
                );
                return out;
            } else if upper == "DATA" && token_boundary(&chars, start, i) {
                push_styled(&mut out, palette.keyword, "DATA");
                while i < chars.len() && chars[i] != ':' {
                    let start = i;
                    let mut quoted = false;
                    while i < chars.len() {
                        if !quoted && matches!(chars[i], ',' | ':') {
                            break;
                        }
                        if chars[i] == '"' {
                            quoted = !quoted;
                        }
                        i += 1;
                    }
                    let field: String = chars[start..i].iter().collect();
                    let trimmed = field.trim();
                    let lower = trimmed.to_ascii_lowercase();
                    let numeric = trimmed.parse::<f64>().is_ok()
                        || lower.strip_prefix("&h").is_some_and(|digits| {
                            !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_hexdigit())
                        })
                        || lower.strip_prefix("&x").is_some_and(|digits| {
                            !digits.is_empty() && digits.chars().all(|ch| matches!(ch, '0' | '1'))
                        });
                    if numeric {
                        out.push_str(&highlight_main(&field, palette, None));
                    } else {
                        push_styled(&mut out, palette.string, &field);
                    }
                    if chars.get(i) == Some(&',') {
                        push_styled(&mut out, palette.other, ",");
                        i += 1;
                    }
                }
                after_def = false;
            } else if language::is_keyword(&upper)
                || code_spans.keywords.contains(&start)
                || is_contextual_subcommand(&upper, &chars, start)
                || is_contextual_import_keyword(&upper, &chars, start, i)
            {
                push_styled(&mut out, palette.keyword, &upper);
                if upper == "DEF" {
                    after_def = true;
                } else if upper == "CALL" || (after_def && upper == "SUB") {
                    expect_sub_name = true;
                    after_def = false;
                } else if after_def {
                    after_def = false;
                }
            } else if is_non_reserved_known_word(&upper)
                || code_spans.mat_calls.contains(&start)
                || upper.starts_with("FN")
            {
                push_styled(&mut out, palette.other, &upper);
                after_def = false;
            } else {
                push_styled(&mut out, palette.variable, &word);
                after_def = false;
            }
            continue;
        }
        if ch.is_ascii_digit()
            || (ch == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit())
            || is_signed_number_start(&chars, i)
            || (ch == '&' && i + 1 < chars.len() && matches!(chars[i + 1], 'h' | 'H' | 'x' | 'X'))
        {
            let start = i;
            if ch == '&' {
                i += 2;
                while i < chars.len() && chars[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let token: String = chars[start..i].iter().collect();
                if token
                    .get(0..2)
                    .is_some_and(|p| p.eq_ignore_ascii_case("&h"))
                {
                    out.push_str(palette.header);
                    out.push_str("&H");
                    out.push_str(palette.hex);
                    out.push_str(&token[2..].to_ascii_uppercase());
                    out.push_str(RESET);
                } else {
                    out.push_str(palette.header);
                    out.push_str("&X");
                    out.push_str(palette.bin);
                    out.push_str(&token[2..]);
                    out.push_str(RESET);
                }
            } else {
                i += 1;
                if matches!(ch, '+' | '-') {
                    i += 1;
                }
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                if i < chars.len() && matches!(chars[i], 'e' | 'E') {
                    i += 1;
                    if i < chars.len() && matches!(chars[i], '+' | '-') {
                        i += 1;
                    }
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                push_styled(
                    &mut out,
                    palette.number,
                    &chars[start..i].iter().collect::<String>(),
                );
            }
            continue;
        }
        if ch == ':' && contextual_immediate == Some(ContextualImmediateCommand::Pack) {
            contextual_immediate = None;
        }
        let other = ch.to_string();
        push_styled(&mut out, palette.other, &other);
        i += 1;
    }
    out
}

fn add_bas_extension_to_leading_file_command(code: &str) -> String {
    complete_bas_extension(code, false)
}

fn complete_bas_extension(code: &str, editing: bool) -> String {
    let trimmed_start = code.trim_start();
    let leading_ws = code.len() - trimmed_start.len();
    let commands = ["CHAIN MERGE", "CHAIN", "MERGE", "LOAD", "SAVE", "RUN"];
    for command in commands {
        if !trimmed_start
            .get(..command.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(command))
        {
            continue;
        }
        let mut rest_start = leading_ws + command.len();
        let mut cursor_markers = String::new();
        while rest_start < code.len() {
            let Some(ch) = code[rest_start..].chars().next() else {
                break;
            };
            if ch == CURSOR_MARKER {
                cursor_markers.push(ch);
                rest_start += ch.len_utf8();
            } else if ch.is_whitespace() {
                rest_start += ch.len_utf8();
            } else {
                break;
            }
        }
        if !code[rest_start..].starts_with('"') {
            continue;
        }
        let path_start = rest_start + 1;
        let Some(relative_end) = code[path_start..].find('"') else {
            continue;
        };
        let path_end = path_start + relative_end;
        let path = &code[path_start..path_end];
        let path_for_extension = path.replace(CURSOR_MARKER, "");
        if (editing
            && path_for_extension
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("")
                .contains('.'))
            || path_for_extension.to_ascii_lowercase().ends_with(".bas")
            || Path::new(&path_for_extension).extension().is_some()
        {
            return code.to_string();
        }
        let mut out = String::new();
        out.push_str(&code[..leading_ws]);
        out.push_str(&trimmed_start[..command.len()]);
        out.push(' ');
        out.push_str(&cursor_markers);
        out.push('"');
        out.push_str(path);
        out.push_str(".bas\"");
        out.push_str(&code[path_end + 1..]);
        return out;
    }
    code.to_string()
}

fn split_line_number(text: &str) -> Option<(&str, &str)> {
    let trimmed = text.trim_start();
    let skipped = text.len() - trimmed.len();
    let digits = trimmed
        .char_indices()
        .take_while(|(_, ch)| ch.is_ascii_digit())
        .map(|(idx, ch)| idx + ch.len_utf8())
        .last()?;
    if digits == 0 {
        return None;
    }
    let mut end = skipped + digits;
    let ws_start = end;
    while end < text.len() {
        let Some(ch) = text[end..].chars().next() else {
            break;
        };
        if !ch.is_whitespace() {
            break;
        }
        end += ch.len_utf8();
    }
    if end == ws_start {
        None
    } else {
        Some((&text[..end], &text[end..]))
    }
}

fn is_label_declaration(source: &str) -> bool {
    // The editing caret never separates a label's name from its colon. Keep
    // the actual spelling and caret position intact before colon formatting.
    if !source.contains(':') {
        return false;
    }
    let plain = source.replace(CURSOR_MARKER, "");
    let (_, code) = split_line_number(&plain).unwrap_or(("", &plain));
    crate::labels::label_definition(code).is_some()
}

#[derive(Default)]
struct ContextualCodeSpans {
    labels: Vec<(usize, usize)>,
    keywords: Vec<usize>,
    mat_calls: Vec<usize>,
    metacommands: Vec<usize>,
    help_topics: Vec<usize>,
}

pub(crate) fn contextual_keyword_byte_offsets(source: &str) -> Vec<usize> {
    let chars: Vec<char> = source.chars().collect();
    let spans = contextual_code_spans(&chars);
    let mut starts: Vec<_> = spans
        .keywords
        .iter()
        .chain(&spans.mat_calls)
        .chain(&spans.metacommands)
        .chain(&spans.help_topics)
        .copied()
        .collect();
    let mut index = 0;
    let mut in_data = false;
    while index < chars.len() {
        match chars[index] {
            '"' => {
                index += 1;
                while index < chars.len() && chars[index] != '"' {
                    index += 1;
                }
                index += usize::from(index < chars.len());
            }
            '\'' => break,
            ':' => {
                in_data = false;
                index += 1;
            }
            ch if is_ident_start(ch) => {
                let start = index;
                index += 1;
                while index < chars.len() && is_ident_char(chars[index]) {
                    index += 1;
                }
                let word: String = chars[start..index].iter().collect();
                if word.eq_ignore_ascii_case("REM") && !in_data {
                    break;
                }
                if word.eq_ignore_ascii_case("DATA") {
                    in_data = true;
                }
                if !in_data
                    && (is_contextual_subcommand(&word, &chars, start)
                        || is_contextual_import_keyword(&word, &chars, start, index))
                {
                    starts.push(start);
                }
            }
            _ => index += 1,
        }
    }
    starts.sort_unstable();
    starts.dedup();
    let byte_offsets: Vec<_> = source.char_indices().map(|(offset, _)| offset).collect();
    starts.into_iter().map(|start| byte_offsets[start]).collect()
}

fn mat_expression_start(after_mat: &str) -> Option<usize> {
    let target = after_mat.strip_prefix(char::is_whitespace)?.trim_start();
    if !target.starts_with(is_ident_start) {
        return None;
    }
    let mut after_target = target.trim_start_matches(is_ident_char).trim_start();
    if after_target.starts_with(['(', '[']) {
        let mut depth = 0usize;
        let mut quoted = false;
        let end = after_target.char_indices().find_map(|(offset, ch)| {
            if ch == '"' {
                quoted = !quoted;
            } else if !quoted {
                if matches!(ch, '(' | '[') {
                    depth += 1;
                } else if matches!(ch, ')' | ']') {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(offset + ch.len_utf8());
                    }
                }
            }
            None
        })?;
        after_target = after_target[end..].trim_start();
    }
    let expression = after_target.strip_prefix('=')?;
    Some(after_mat.len() - expression.len())
}

fn is_mat_map_call(after_map: &str) -> bool {
    let Some(args) = after_map.trim_start().strip_prefix('(') else {
        return false;
    };
    let args = args.trim_start();
    let after_selector = args.trim_start_matches(is_ident_char);
    let selector = &args[..args.len() - after_selector.len()];
    after_selector.trim_start().starts_with(',')
        && crate::interpreter::is_mat_map_function(&selector.to_ascii_uppercase())
}

fn is_matrix_operand(prefix: &str) -> bool {
    let mut context = vec![true];
    let mut word = None;
    let mut chars = prefix.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        if ch == '"' {
            for (_, ch) in chars.by_ref() {
                if ch == '"' {
                    break;
                }
            }
            word = None;
        } else if is_ident_start(ch) {
            let mut end = start + ch.len_utf8();
            while let Some((offset, ch)) = chars.peek().copied().filter(|(_, ch)| is_ident_char(*ch)) {
                end = offset + ch.len_utf8();
                chars.next();
            }
            word = Some(&prefix[start..end]);
        } else if matches!(ch, '(' | '[') {
            let matrix_function = word.is_none_or(|name| {
                matches!(name.to_ascii_uppercase().as_str(), "TRN" | "INV" | "MAP" | "SOLVE")
            });
            context.push(*context.last().unwrap() && ch == '(' && matrix_function);
            word = None;
        } else if matches!(ch, ')' | ']') {
            if context.len() > 1 {
                context.pop();
            }
            word = None;
        } else if !ch.is_whitespace() {
            word = None;
        }
    }
    *context.last().unwrap()
}

fn contextual_code_spans(chars: &[char]) -> ContextualCodeSpans {
    // Resolve the same operand ranges as the interpreter. Keep a map back to
    // the editor's character coordinates: its invisible caret is not syntax.
    let positions: Vec<_> = chars
        .iter()
        .enumerate()
        .filter_map(|(index, ch)| (*ch != CURSOR_MARKER).then_some(index))
        .collect();
    let source: String = positions.iter().map(|index| chars[*index]).collect();
    let numbered = split_line_number(&source);
    let (_, code) = numbered.unwrap_or(("", &source));
    let mut start = source.len() - code.len();
    let mut shorthand = false;
    let mut spans = ContextualCodeSpans::default();
    let mut add_command = |start: usize, end: usize, shorthand: bool, as_end: Option<usize>| {
        let command = &source[start..end];
        let trimmed = command.trim();
        if numbered.is_none() && !(shorthand && crate::labels::label_identifier(trimmed)) {
            if let Some(kind) = contextual_immediate_command(trimmed) {
                let mut chars = command.char_indices().peekable();
                while let Some((offset, ch)) = chars.next() {
                    if ch == '"' {
                        for (_, ch) in chars.by_ref() {
                            if ch == '"' {
                                break;
                            }
                        }
                    } else if is_ident_start(ch) {
                        let mut word_end = offset + ch.len_utf8();
                        while let Some((index, ch)) =
                            chars.peek().copied().filter(|(_, ch)| is_ident_char(*ch))
                        {
                            word_end = index + ch.len_utf8();
                            chars.next();
                        }
                        let word = &command[offset..word_end];
                        let first = offset == command.len() - command.trim_start().len();
                        let char_start = positions[source[..start + offset].chars().count()];
                        if first
                            || (kind == ContextualImmediateCommand::Pack
                                && matches!(
                                    word.to_ascii_uppercase().as_str(),
                                    "ID" | "INCLUDE" | "PERSIST" | "GUI"
                                ))
                        {
                            spans.metacommands.push(char_start);
                        } else if kind == ContextualImmediateCommand::Help {
                            spans.help_topics.push(char_start);
                        }
                    }
                }
            }
        }
        if let Some(as_end) = as_end {
            let suffix = source[as_end..end].trim_start();
            if suffix.trim_end().eq_ignore_ascii_case("RGBA")
                && trimmed
                    .split_whitespace()
                    .next()
                    .is_some_and(|word| word.eq_ignore_ascii_case("BLOAD"))
            {
                spans
                    .keywords
                    .push(positions[source[..end - suffix.len()].chars().count()]);
            }
        }
        if let Some((keyword, args)) = trimmed.split_once(char::is_whitespace) {
            let args = args.trim_start();
            if let Some((word, rest)) = args.split_once(char::is_whitespace) {
                let modifier = (keyword.eq_ignore_ascii_case("MESHLIGHT")
                    && crate::interpreter::mesh_light_modifier(args))
                    || (keyword.eq_ignore_ascii_case("MESHSHADOW")
                        && (word.eq_ignore_ascii_case("MAP") || word.eq_ignore_ascii_case("USE")));
                if modifier && !rest.trim_start().starts_with(',') {
                    let offset = start + command.trim_end().len() - args.len();
                    spans
                        .keywords
                        .push(positions[source[..offset].chars().count()]);
                }
            }
        }
        if let Some((prefix, suffix)) = trimmed.rsplit_once(char::is_whitespace) {
            if suffix.eq_ignore_ascii_case("SCENE")
                && prefix
                    .split_once(char::is_whitespace)
                    .is_some_and(|(keyword, args)| {
                        // A name after a comma is an argument, as in mesh_arguments.
                        let args = args.trim();
                        match keyword.to_ascii_uppercase().as_str() {
                            "GLINE" => crate::interpreter::can_end_expression(args),
                            "FMESH" | "GMESH" | "TMESH" | "MESHBOUNDS" => {
                                !args.is_empty() && !args.ends_with(',')
                            }
                            _ => false,
                        }
                    })
            {
                let offset = start + command.trim_end().len() - suffix.len();
                spans
                    .keywords
                    .push(positions[source[..offset].chars().count()]);
            }
        }
        let ranges = if shorthand && crate::labels::label_identifier(trimmed) {
            let left = command.len() - command.trim_start().len();
            vec![left..left + trimmed.len()]
        } else {
            crate::labels::target_ranges(command)
        };
        for range in ranges {
            if !crate::labels::label_identifier(&command[range.clone()]) {
                continue;
            }
            let first = source[..start + range.start].chars().count();
            let last = first + command[range].chars().count();
            if let Some(&first) = positions.get(first) {
                let last = positions.get(last).copied().unwrap_or(chars.len());
                spans.labels.push((first, last));
            }
        }
    };
    let bytes = source.as_bytes();
    let mut index = start;
    let mut depth = 0usize;
    let mut data = false;
    let mut as_end = None;
    let mut mat_expression = None;
    while index < bytes.len() {
        match bytes[index] {
            b'\'' => break,
            b'"' => {
                index += 1;
                while index < bytes.len() {
                    let ch = bytes[index];
                    index += 1;
                    if ch == b'"' {
                        break;
                    }
                }
            }
            b':' if data || depth == 0 => {
                add_command(start, index, shorthand, as_end.take());
                index += 1;
                start = index;
                shorthand = false;
                data = false;
                depth = 0;
                mat_expression = None;
            }
            b'(' | b'[' if !data => {
                depth += 1;
                index += 1;
            }
            b')' | b']' if !data => {
                depth = depth.saturating_sub(1);
                index += 1;
            }
            ch if ch.is_ascii_alphabetic() || ch == b'_' => {
                let word_start = index;
                index += 1;
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric() || matches!(bytes[index], b'_' | b'$'))
                {
                    index += 1;
                }
                if data {
                    continue;
                }
                let word = source[word_start..index].to_ascii_uppercase();
                if word == "REM" {
                    index = word_start;
                    break;
                }
                if word == "DATA" {
                    data = true;
                } else if depth == 0 && matches!(word.as_str(), "THEN" | "ELSE") {
                    add_command(start, word_start, shorthand, as_end.take());
                    start = index;
                    shorthand = true;
                    mat_expression = None;
                } else if word == "MAT" && source[start..word_start].trim().is_empty() {
                    mat_expression =
                        mat_expression_start(&source[index..]).map(|relative| index + relative);
                } else if matches!(word.as_str(), "MAP" | "SOLVE")
                    && mat_expression.is_some_and(|rhs| word_start >= rhs)
                    && bytes.get(word_start.wrapping_sub(1)) != Some(&b'.')
                    && is_matrix_operand(&source[mat_expression.unwrap()..word_start])
                    && ((word == "MAP" && is_mat_map_call(&source[index..]))
                        || (word == "SOLVE" && source[index..].trim_start().starts_with('(')))
                {
                    spans
                        .mat_calls
                        .push(positions[source[..word_start].chars().count()]);
                } else if depth == 0
                    && word == "AS"
                    && source[..word_start].ends_with(char::is_whitespace)
                    && source[index..].starts_with(char::is_whitespace)
                {
                    as_end.get_or_insert(index);
                }
            }
            _ => index += 1,
        }
    }
    add_command(start, index, shorthand, as_end);
    spans
}

fn split_single_quote_comment(text: &str) -> (&str, Option<(usize, &str)>) {
    let mut in_string = false;
    for (idx, ch) in text.char_indices() {
        if ch == '"' {
            in_string = !in_string;
        } else if ch == '\'' && !in_string {
            let main = text[..idx].trim_end_matches(char::is_whitespace);
            let spaces = text[main.len()..idx].chars().count();
            return (main, Some((spaces, &text[idx + 1..])));
        }
    }
    (text, None)
}

fn push_styled(out: &mut String, style: &str, text: &str) {
    out.push_str(style);
    out.push_str(text);
    out.push_str(RESET);
}

fn is_known_word(word: &str) -> bool {
    language::is_known_word(word)
}

fn is_non_reserved_known_word(word: &str) -> bool {
    language::is_other_word(word)
}

pub fn is_known_basic_word(word: &str) -> bool {
    is_known_word(word)
}

fn apply_identifier_case_for_display(source: &str, cases: &HashMap<String, String>) -> String {
    if cases.is_empty() || is_label_declaration(source) {
        return source.to_string();
    }
    let mut out = String::with_capacity(source.len());
    let chars: Vec<char> = source.chars().collect();
    let code_spans = contextual_code_spans(&chars);
    let import_alias = import_alias_offset(source).map(|offset| source[..offset].chars().count());
    let mut i = 0usize;
    let mut in_string = false;
    let mut in_data = false;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            in_string = !in_string;
            out.push(ch);
            i += 1;
            continue;
        }
        if !in_string && ch == '\'' {
            out.extend(chars[i..].iter());
            break;
        }
        if !in_string && ch == ':' {
            in_data = false;
        }
        if !in_string && !in_data && is_ident_start(ch) {
            let start = i;
            i += 1;
            while i < chars.len() && is_ident_char(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if word.eq_ignore_ascii_case("REM") && token_boundary(&chars, start, i) {
                out.push_str(&word);
                out.extend(chars[i..].iter());
                break;
            } else if word.eq_ignore_ascii_case("DATA") && token_boundary(&chars, start, i) {
                out.push_str(&word);
                in_data = true;
            } else if code_spans.labels.contains(&(start, i))
                || import_alias == Some(start)
                || chars.get(start.wrapping_sub(1)) == Some(&'.')
                || chars.get(i) == Some(&'.')
            {
                out.push_str(&word);
            } else if is_contextual_subcommand(&word, &chars, start)
                || is_contextual_import_keyword(&word, &chars, start, i)
                || code_spans.keywords.contains(&start)
                || code_spans.mat_calls.contains(&start)
                || code_spans.metacommands.contains(&start)
                || code_spans.help_topics.contains(&start)
            {
                out.push_str(&word);
            } else if let Some(display) = cases.get(&word.to_ascii_uppercase()) {
                out.push_str(display);
            } else {
                out.push_str(&word);
            }
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

fn token_boundary(chars: &[char], start: usize, end: usize) -> bool {
    let before = start == 0 || !is_ident_char(chars[start - 1]);
    let after = end >= chars.len() || !is_ident_char(chars[end]);
    before && after
}

fn is_signed_number_start(chars: &[char], index: usize) -> bool {
    let sign = chars[index];
    if !matches!(sign, '+' | '-') {
        return false;
    }
    if index > 0 && is_ident_char(chars[index - 1]) {
        return false;
    }
    let Some(next) = chars.get(index + 1).copied() else {
        return false;
    };
    next.is_ascii_digit()
        || (next == '.'
            && chars
                .get(index + 2)
                .is_some_and(|after_dot| after_dot.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered_character_styles(rendered: &str) -> Vec<(char, String)> {
        let mut result = Vec::new();
        let mut style = String::new();
        let mut chars = rendered.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\x1b' && chars.peek() == Some(&'[') {
                let mut escape = String::from(ch);
                escape.push(chars.next().unwrap());
                for next in chars.by_ref() {
                    escape.push(next);
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
                if escape == RESET {
                    style.clear();
                } else if escape.ends_with('m') {
                    style.push_str(&escape);
                }
            } else {
                result.push((ch, style.clone()));
            }
        }
        result
    }

    #[test]
    fn numbered_diagnostic_highlights_source_separately_from_error_and_underline() {
        let source = "120\tPRINT \"é\" : PRINT 1/0 ' comment";
        let start = source.find("PRINT 1/0").unwrap();
        let mut error = BasicError::new(crate::ErrorCode::DivisionByZero)
            .at_line(120)
            .with_statement(source, start..start + "PRINT 1/0".len());
        error.source_path = Some("library.bas".into());
        let plain = error.display_diagnostic();
        assert_eq!(error_diagnostic_text(false, &error), plain);

        let rendered = error_diagnostic_text(true, &error);
        let lines: Vec<_> = rendered.lines().collect();
        let plain_lines: Vec<_> = plain.lines().collect();
        assert_eq!(lines[0], error_text(true, plain_lines[0]));
        assert_eq!(
            lines[1],
            syntax_highlight_raw_with_cases(plain_lines[1], true, None)
        );
        assert!(!lines[1].contains(current_syntax_palette().error));
        assert_eq!(lines[2], error_text(true, plain_lines[2]));
    }

    #[test]
    fn label_declarations_keep_their_spelling_and_immediate_colon() {
        for source in [
            "100 MiEtiqueta:",
            "MiEtiqueta:",
            "120 FNMiEtiqueta:",
            " 100 _Meta2:",
            "100 MiEtiqueta: ' comentario",
            "120 FNMiEtiqueta:'GOTO Missing:PRINT Other \"sin cerrar",
            " 100 _Meta2:   ' comentario con espacios  ",
        ] {
            assert_eq!(normalize_code(source), source);
            for cursor in 0..=source.chars().count() {
                let marked = mark_cursor(source, cursor);
                assert_eq!(normalize_editing_assistance(&marked, true), marked);
                assert_eq!(format_editing_separators(&marked), marked);
                assert_eq!(normalize_code_for_editing(source, cursor), source);
                assert_eq!(normalized_cursor_position(source, cursor), cursor);
            }
        }
        for source in [
            "100 END:",
            "100 PRINT:",
            "100 MiEtiqueta :",
            "100 MiEtiqueta:PRINT 1",
            "100 MiEtiqueta:REM comment",
            "100 MiEtiqueta:: ' comment",
            "100 MiEtiqueta : ' comment",
        ] {
            assert!(!is_label_declaration(source), "{source}");
        }
        assert_eq!(normalize_code("100 END:"), "100 END :");
        assert_eq!(normalize_code("100 PRINT:"), "100 PRINT :");
    }

    #[test]
    fn label_traces_keep_numeric_destinations_and_use_the_label_style() {
        assert_eq!(trace_text(false, 100), "[100]");
        assert_eq!(
            trace_label_text(false, 100, "MiEtiqueta"),
            "[100 MiEtiqueta:]"
        );
        let palette = current_syntax_palette();
        let rendered = trace_label_text(true, 100, "MiEtiqueta");
        let chars = rendered_character_styles(&rendered);
        assert_eq!(
            chars.iter().map(|(ch, _)| ch).collect::<String>(),
            "[100 MiEtiqueta:]"
        );
        assert_eq!(
            chars
                .iter()
                .filter(|(_, style)| style.ends_with(palette.label))
                .map(|(ch, _)| ch)
                .collect::<String>(),
            "MiEtiqueta:"
        );
        assert_eq!(
            rendered_character_styles(&format!("{rendered}§")).last(),
            Some(&('§', String::new()))
        );
    }

    #[test]
    fn label_prompt_typing_and_editor_caret_do_not_move_the_colon() {
        for source in [
            "100 MiEtiqueta:",
            "120 FNMiEtiqueta:",
            "100 MiEtiqueta: ' comentario",
            "120 FNMiEtiqueta:'GOTO Missing:PRINT Other \"sin cerrar",
        ] {
            let mut buffer = Vec::new();
            let mut cursor = 0;
            type_prompt_text(&mut buffer, &mut cursor, source);
            assert_eq!(buffer.iter().collect::<String>(), source);
            assert_eq!(cursor, buffer.len());
            let colon = buffer.iter().position(|ch| *ch == ':').unwrap();
            buffer.remove(colon);
            cursor = colon;
            type_prompt_text(&mut buffer, &mut cursor, ":");
            assert_eq!(buffer.iter().collect::<String>(), source);
            assert_eq!(cursor, colon + 1);
            for position in 0..=buffer.len() {
                let mut editing = buffer.clone();
                let mut caret = position;
                assert!(!format_editing_separators_with_cursor(
                    &mut editing,
                    &mut caret
                ));
                assert_eq!(editing, buffer);
                assert_eq!(caret, position);
            }
        }
    }

    #[test]
    fn labels_have_a_distinct_style_only_in_declarations_and_control_targets() {
        let examples = [
            ("100 MiEtiqueta:", "MiEtiqueta:"),
            ("100 MiEtiqueta: ' comment", "MiEtiqueta:"),
            ("100 MiEtiqueta:'GOTO Other", "MiEtiqueta:"),
            ("10 GOTO MiEtiqueta", "MiEtiqueta"),
            ("10 GOSUB MiEtiqueta", "MiEtiqueta"),
            ("10 ON ERROR GOTO MiEtiqueta", "MiEtiqueta"),
            ("10 RESUME MiEtiqueta", "MiEtiqueta"),
            ("10 ON X GOTO MiEtiqueta,200,Otra", "MiEtiquetaOtra"),
            ("10 ON X GOSUB 200,MiEtiqueta,300", "MiEtiqueta"),
            (
                "10 IF X THEN GOTO MiEtiqueta ELSE GOSUB Otra",
                "MiEtiquetaOtra",
            ),
            ("10 MiEtiqueta=MiEtiqueta+1:PRINT MiEtiqueta", ""),
            ("10 PRINT \"GOTO MiEtiqueta\"", ""),
            ("10 REM GOTO MiEtiqueta", ""),
            ("10 DATA GOTO MiEtiqueta,200:PRINT MiEtiqueta", ""),
            ("10 PRINT 1 ' GOTO MiEtiqueta", ""),
            ("100 END:", ""),
            ("100 MiEtiqueta:PRINT 1", ""),
            ("100 MiEtiqueta:REM comment", ""),
            ("10 GOTO MiEtiqueta$", ""),
            ("10 GOTO MiEtiqueta+1", ""),
            ("10 RESUME NEXT", ""),
            ("10 AFTER 1 GOSUB MiEtiqueta", "MiEtiqueta"),
            ("10 EVERY 1 GOSUB MiEtiqueta", "MiEtiqueta"),
            ("10 ON MOUSE LEFTDOWN GOSUB MiEtiqueta", "MiEtiqueta"),
            ("10 ON SQ(1) GOSUB MiEtiqueta", "MiEtiqueta"),
            ("10 ON SQValue GOTO MiEtiqueta", "MiEtiqueta"),
            (
                "10 IF X THEN AFTER 1 GOSUB MiEtiqueta ELSE GOSUB Otra",
                "MiEtiquetaOtra",
            ),
            ("10 AFTER 1 GOSUB MiEtiqueta:GOSUB Otra", "MiEtiquetaOtra"),
            ("10 RESTORE MiEtiqueta", ""),
            ("RUN MiEtiqueta", "MiEtiqueta"),
            ("CHAIN \"next.bas\",MiEtiqueta", "MiEtiqueta"),
            (
                "CHAIN MERGE \"next.bas\",MiEtiqueta,DELETE Inicio-Final",
                "MiEtiquetaInicioFinal",
            ),
            ("IF X THEN MiEtiqueta ELSE Otra", "MiEtiquetaOtra"),
            ("IF X GOTO MiEtiqueta ELSE Otra", "MiEtiquetaOtra"),
            ("IF X THEN PRINT MiEtiqueta ELSE Otra", "Otra"),
            ("LIST Inicio-Final", "InicioFinal"),
            ("DELETE -Final", "Final"),
            ("EDIT MiEtiqueta", "MiEtiqueta"),
            ("RENUM 10,10,Inicio,Final", "InicioFinal"),
            ("RENUM MiEtiqueta,Otra,Inicio,Final", "InicioFinal"),
            ("RENUM MiEtiqueta,Otra", ""),
            ("RESTORE MiEtiqueta+1", ""),
            ("CHAIN \"next.bas\",MiEtiqueta+1", ""),
            ("IF X THEN MiEtiqueta+1 ELSE Otra=1", ""),
            ("PRINT A(1:2):GOTO MiEtiqueta", "MiEtiqueta"),
            ("PRINT \"ñ:THEN Otra\":RESTORE MiEtiqueta", ""),
            (
                "DATA RESTORE MiEtiqueta,\"LIST Inicio-Final\":RUN Otra",
                "Otra",
            ),
            ("DATA one ' ignored:RUN MiEtiqueta", ""),
            ("REM RUN MiEtiqueta:LIST Inicio-Final", ""),
            ("DEBUG MiEtiqueta", ""),
        ];
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            assert_ne!(palette.label, palette.variable);
            assert_ne!(palette.label, palette.number);
            assert_ne!(palette.label, palette.keyword);
            for (source, expected) in examples {
                let rendered = highlight_normalized_code(source.to_string(), true, None, palette);
                let chars = rendered_character_styles(&rendered);
                let labels: String = chars
                    .iter()
                    .filter(|(_, style)| style == palette.label)
                    .map(|(ch, _)| ch)
                    .collect();
                assert_eq!(labels, expected, "{source}, {theme:?}");
                assert_eq!(chars.iter().map(|(ch, _)| ch).collect::<String>(), source);
            }
        }
    }

    #[test]
    fn restore_numeric_names_use_variable_colours_in_both_themes() {
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            for source in [
                "RESTORE MiEtiqueta",
                "RESTORE (MiEtiqueta)",
                "RESTORE MiEtiqueta+1",
            ] {
                let rendered = highlight_normalized_code(source.to_string(), true, None, palette);
                let chars = rendered_character_styles(&rendered);
                let start = source.find("MiEtiqueta").unwrap();
                assert!(
                    chars[start..start + "MiEtiqueta".len()]
                        .iter()
                        .all(|(_, style)| style == palette.variable),
                    "{source}, {theme:?}"
                );
            }
        }
    }

    #[test]
    fn line_argument_colours_follow_the_caret_without_changing_label_spelling() {
        for (source, expected) in [
            ("AFTER 1 GOSUB FNmeta", "FNmeta"),
            ("RUN FNmeta", "FNmeta"),
            ("RESTORE MiEtiqueta", ""),
            ("IF X THEN Inicio ELSE Final", "InicioFinal"),
            ("LIST Inicio-Final", "InicioFinal"),
            ("RENUM 10,10,Inicio,Final", "InicioFinal"),
            ("CHAIN \"ñ.bas\",FNmeta", "FNmeta"),
        ] {
            assert_eq!(normalize_main_code_inner(source, false), source);
            let mut typed = Vec::new();
            let mut cursor = 0;
            type_prompt_text(&mut typed, &mut cursor, source);
            assert_eq!(typed.iter().collect::<String>(), source);
            let original: Vec<_> = source.chars().collect();
            for position in 0..=original.len() {
                let mut editing = original.clone();
                editing.insert(position, CURSOR_MARKER);
                let spans = contextual_code_spans(&editing).labels;
                let names: String = spans
                    .into_iter()
                    .flat_map(|(start, end)| editing[start..end].iter().copied())
                    .filter(|ch| *ch != CURSOR_MARKER)
                    .collect();
                assert_eq!(names, expected, "{source}, caret {position}");
            }
        }
    }

    #[test]
    fn label_spelling_is_independent_of_same_named_variables() {
        let cases = HashMap::from([
            ("MIETIQUETA".to_string(), "mIetiqueta".to_string()),
            ("FNMETA".to_string(), "FNMeta".to_string()),
        ]);
        assert_eq!(
            apply_identifier_case_for_display("100 MiEtiqueta:", &cases),
            "100 MiEtiqueta:"
        );
        assert_eq!(
            apply_identifier_case_for_display("10 MiEtiqueta=1:GOTO MiEtiqueta", &cases),
            "10 mIetiqueta=1:GOTO MiEtiqueta"
        );
        assert_eq!(
            apply_identifier_case_for_display("10 RESTORE MiEtiqueta", &cases),
            "10 RESTORE mIetiqueta"
        );
        assert_eq!(normalize_code("10 goto FNmeta"), "10 GOTO FNmeta");
        assert_eq!(
            apply_identifier_case_for_display("10 GOTO FNmeta", &cases),
            "10 GOTO FNmeta"
        );
        let lines = ["10 mIetiqueta=1", "20 MiEtiqueta:", "30 GOTO MIETIQUETA"]
            .map(|line| line.chars().collect());
        let display_cases = editor_identifier_cases(&lines, None);
        assert_eq!(
            display_cases.get("MIETIQUETA").map(String::as_str),
            Some("mIetiqueta")
        );
    }

    #[test]
    fn commented_label_declarations_keep_comment_text_and_its_own_style() {
        let cases = HashMap::from([
            ("MIETIQUETA".to_string(), "mIetiqueta".to_string()),
            ("OTHER".to_string(), "other".to_string()),
        ]);
        for source in [
            "100 MiEtiqueta: ' GOTO Other:PRINT \"sin cerrar",
            "100 MiEtiqueta:'GOTO Other:MiEtiqueta  ",
        ] {
            assert_eq!(normalize_code(source), source);
            assert_eq!(
                syntax_highlight_with_cases(source, false, Some(&cases)),
                source
            );
            assert_eq!(
                syntax_highlight_raw_with_cases(source, false, Some(&cases)),
                source
            );
            for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
                let palette = syntax_palette_for(theme);
                let rendered =
                    highlight_normalized_code(source.to_string(), true, Some(&cases), palette);
                let chars = rendered_character_styles(&rendered);
                assert_eq!(chars.iter().map(|(ch, _)| ch).collect::<String>(), source);
                assert_eq!(
                    chars
                        .iter()
                        .filter(|(_, style)| style == palette.label)
                        .map(|(ch, _)| ch)
                        .collect::<String>(),
                    "MiEtiqueta:"
                );
                assert_eq!(
                    chars
                        .iter()
                        .filter(|(_, style)| style == palette.comment)
                        .map(|(ch, _)| ch)
                        .collect::<String>(),
                    source.split_once('\'').unwrap().1
                );
            }
        }
    }

    #[test]
    fn editor_renum_keeps_symbolic_targets_and_updates_later_numeric_elements() {
        let mapping = HashMap::from([(100, 10), (200, 20), (300, 30)]);
        for (source, expected) in [
            (
                "ON X GOTO Salida,200,Otra,300",
                "ON X GOTO Salida,20,Otra,30",
            ),
            ("ON X GOSUB 100,Salida,200", "ON X GOSUB 10,Salida,20"),
            (
                "ON ERROR GOTO Salida:RESUME 300",
                "ON ERROR GOTO Salida:RESUME 30",
            ),
            (
                "IF X THEN GOTO Salida ELSE GOTO 200",
                "IF X THEN GOTO Salida ELSE GOTO 20",
            ),
            ("Salida:", "Salida:"),
            ("Salida:'GOTO Missing,200", "Salida:'GOTO Missing,200"),
            (
                "PRINT \"GOTO Salida,200\":REM GOTO Salida,300",
                "PRINT \"GOTO Salida,200\":REM GOTO Salida,300",
            ),
            (
                "DATA GOTO Salida,200:ON X GOTO Salida,300",
                "DATA GOTO Salida,200:ON X GOTO Salida,30",
            ),
            ("PRINT 1 ' GOTO Salida,200", "PRINT 1 ' GOTO Salida,200"),
        ] {
            assert_eq!(renumber_editor_line_references(source, &mapping), expected);
        }
    }

    #[test]
    fn editor_renum_uses_complete_shared_line_targets() {
        let mapping = HashMap::from([(110, 1000), (120, 1010), (200, 1020)]);
        for (source, expected) in [
            ("RESTORE 110", "RESTORE 1000"),
            ("RESTORE 00110 ' RESTORE 120", "RESTORE 1000 ' RESTORE 120"),
            ("RESTORE", "RESTORE"),
            (
                "RESTORE Records:RESTORE (110)",
                "RESTORE Records:RESTORE (110)",
            ),
            (
                "RESTORE 110+N:RESTORE 110 + 0",
                "RESTORE 110+N:RESTORE 110 + 0",
            ),
            ("RESTORE +110:RESTORE &H6E", "RESTORE +110:RESTORE &H6E"),
            ("RESTORE 110.0:RESTORE 110E0", "RESTORE 110.0:RESTORE 110E0"),
            (
                "IF X THEN RESTORE 110 ELSE RESTORE 120",
                "IF X THEN RESTORE 1000 ELSE RESTORE 1010",
            ),
            ("RESTORE 999", "RESTORE 999"),
            (
                "PRINT \"RESTORE 110\":REM RESTORE 120",
                "PRINT \"RESTORE 110\":REM RESTORE 120",
            ),
            (
                "DATA RESTORE 110,\"RESTORE 120\":RESTORE 200",
                "DATA RESTORE 110,\"RESTORE 120\":RESTORE 1020",
            ),
            (
                "CHAIN \"child\",110:CHAIN MERGE \"child\",120,DELETE 110-200",
                "CHAIN \"child\",110:CHAIN MERGE \"child\",120,DELETE 1000-1020",
            ),
            (
                "LIST 110-200:EDIT 120:DELETE -200:RENUM 10,10,110,200",
                "LIST 1000-1020:EDIT 1010:DELETE -1020:RENUM 10,10,1000,1020",
            ),
        ] {
            assert_eq!(renumber_editor_line_references(source, &mapping), expected);
        }
    }

    #[test]
    fn fullscreen_windows_do_not_reclassify_clipped_words() {
        let source = "10 PRINT printer : PRINTER=1 : PRINT h : PRINT";
        let palette = current_syntax_palette();
        let last_print = source.rfind("PRINT").unwrap();
        let printer = source.find("printer").unwrap();
        assert_eq!(
            syntax_highlight_window_with_cases(source, last_print, 4, true, None),
            format!("{}PRIN{RESET}", palette.keyword)
        );
        assert_eq!(
            syntax_highlight_window_with_cases(source, last_print + 1, 3, true, None),
            format!("{}RIN{RESET}", palette.keyword)
        );
        assert_eq!(
            syntax_highlight_window_with_cases(source, printer, 5, true, None),
            format!("{}print{RESET}", palette.variable)
        );
        assert_eq!(
            syntax_highlight_window_with_cases("10020 PRINT &HFF", 1, 3, true, None),
            format!("{}002{RESET}", palette.line_number)
        );
        let window = syntax_highlight_window_with_cases(source, last_print, 4, true, None);
        assert_eq!(
            apply_selection_to_rendered(&window, true, Some((1, 3))),
            format!(
                "{}P{SELECTION_STYLE}RI{SELECTION_END_STYLE}N{RESET}",
                palette.keyword
            )
        );
    }

    #[test]
    fn fullscreen_windows_preserve_styles_and_spelling_at_every_boundary() {
        let cases = HashMap::from([
            (String::from("PRINTER"), String::from("Printer")),
            (String::from("MYPROC"), String::from("MyProc")),
        ]);
        for source in [
            "10 PRINT \"hola\" : PRINT \"hola\" : PRINT h : PRINT",
            "10020 PRINTER=PRINTED:PRINT PRINTER",
            "10 PRINT \"PRINT REM : ' DATA áñΩ\":PRINT 1",
            "10 PRINT \"unfinished PRINT REM",
            "10 REM PRINT : \"hello\"",
            "10 PRINT 1 ' PRINT : REM \"hello\"",
            "10 DATA PRINT,HELLO,\"REM:X\",1 : PRINT 2",
            "10 DEF SUB myproc(A,B): PRINT A",
            "10 CALL myproc(1,2):PRINT h",
            "10 PRINT &HFF+&X101+1E-9:END",
            "100 MiEtiqueta:",
            "100 MiEtiqueta:' GOTO Other : PRINT 1 \"quoted\"",
            "10 MiEtiqueta=1:GOTO MiEtiqueta",
            "10 ON X GOTO MiEtiqueta,200,Otra",
            "10 IF X THEN GOTO MiEtiqueta ELSE GOSUB Otra",
            "10 SCREEN SYNC ON:sync$=\"SCREEN SYNC OFF\":PRINT sync",
            "10 DATA screen sync on:SCREEN SYNC OFF ' SCREEN SYNC ON",
        ] {
            for ansi in [false, true] {
                for cases in [None, Some(&cases)] {
                    let full = syntax_highlight_raw_with_cases(source, ansi, cases);
                    let expected = rendered_character_styles(&full);
                    for left in 0..=expected.len() + 2 {
                        for width in [0, 1, 2, 3, 4, 5, 8, 13, expected.len() + 1] {
                            let window = syntax_highlight_window_with_cases(
                                source, left, width, ansi, cases,
                            );
                            let start = left.min(expected.len());
                            let end = left.saturating_add(width).min(expected.len());
                            assert_eq!(
                                rendered_character_styles(&window),
                                expected[start..end],
                                "{source:?}, left={left}, width={width}, ansi={ansi}"
                            );
                            assert!(visible_width(&window) <= width);
                            assert_eq!(
                                rendered_character_styles(&format!("{window}§")).last(),
                                Some(&('§', String::new())),
                                "style escaped viewport for {source:?}, left={left}, width={width}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn rendered_windows_carry_stacked_styles_without_leaking_them() {
        let rendered = format!("\x1b[97m\x1b[3mPRINT{RESET}X");
        assert_eq!(
            rendered_line_window(&rendered, 1, 3),
            format!("\x1b[97m\x1b[3mRIN{RESET}")
        );
        assert_eq!(rendered_line_window(&rendered, 5, 1), "X");
        assert_eq!(rendered_line_window(&rendered, 0, 0), "");
        assert_eq!(rendered_line_window(&rendered, 6, 3), "");
        assert_eq!(rendered_line_window("áñΩxy", 1, 3), "ñΩx");
        assert_eq!(rendered_line_window("abc", usize::MAX, 2), "");
    }

    #[test]
    fn debugger_windows_preserve_marker_and_complete_syntax_context() {
        for (source, statement) in [
            (
                "10 IF 1 THEN PRINT \"PRINT\":DATA PRINT,\"REM\":REM PRINT",
                "PRINT",
            ),
            ("10 DATA PRINT,\"REM\":PRINT PRINTER", "DATA"),
            ("10 REM PRINT : DATA 1", "REM"),
            ("10 PRINT \"PRINT : REM\":PRINT PRINTER", "PRINT PRINTER"),
            ("10 PRINT \"\u{E001}\":END", "END"),
            ("100 MiEtiqueta:", "MiEtiqueta:"),
            ("100 MiEtiqueta:' GOTO Other : PRINT 1", "MiEtiqueta:"),
            (
                "10 IF X THEN GOTO MiEtiqueta ELSE GOSUB Otra",
                "GOTO MiEtiqueta",
            ),
            (
                "10 IF sync THEN SCREEN SYNC ON ELSE SCREEN SYNC OFF",
                "SCREEN SYNC ON",
            ),
        ] {
            let line = source.chars().collect::<Vec<_>>();
            let start = source.find(statement).unwrap();
            let span = start..start + statement.len();
            for ansi in [false, true] {
                let full = render_debug_source_window(
                    &line,
                    0,
                    usize::MAX,
                    usize::MAX,
                    Some(&span),
                    ansi,
                    None,
                );
                assert_eq!(full.matches('▶').count(), 1);
                let expected = rendered_character_styles(&full);
                for left in 0..=expected.len() + 2 {
                    for width in [0, 1, 2, 3, 4, 5, 8, 13, expected.len() + 1] {
                        let window = render_debug_source_window(
                            &line,
                            left,
                            width,
                            usize::MAX,
                            Some(&span),
                            ansi,
                            None,
                        );
                        let start = left.min(expected.len());
                        let end = left.saturating_add(width).min(expected.len());
                        assert_eq!(
                            rendered_character_styles(&window),
                            expected[start..end],
                            "{source:?}, left={left}, width={width}, ansi={ansi}"
                        );
                        assert!(visible_width(&window) <= width);
                    }
                }
            }
        }
    }

    #[test]
    fn debugger_current_label_keeps_label_style_with_its_real_statement_span() {
        use crate::debugger::{DebugAction, DebugSnapshot, Debugger};
        use crate::{Interpreter, RunOutcome};

        for comment in [
            String::new(),
            " ' comentario".to_string(),
            "'GOTO Other:PRINT \"sin cerrar".to_string(),
            format!("' marcador literal {DEBUG_STATEMENT_PLACEHOLDER}"),
        ] {
            let observed = Rc::new(RefCell::new(None::<DebugSnapshot>));
            let captured = observed.clone();
            let mut debugger = Debugger::interactive_editable(move |snapshot, _, _| {
                *captured.borrow_mut() = Some(snapshot.clone());
                Ok(DebugAction::Continue)
            });
            debugger.replace_breakpoints([100]);
            let mut interpreter = Interpreter::new();
            interpreter
                .program
                .load_text(&format!(
                    "10 mIetiqueta=7:GOTO MiEtiqueta\n100 MiEtiqueta:{comment}\n110 END"
                ))
                .unwrap();
            interpreter.set_debugger(debugger);
            assert_eq!(interpreter.run_loaded().unwrap(), RunOutcome::End);
            let snapshot = observed.borrow().as_ref().unwrap().clone();
            assert_eq!(snapshot.location.line, 100);
            let source = &snapshot.location.source;
            let span = snapshot.location.source_span.as_ref().unwrap();
            assert!(source[span.clone()].starts_with("MiEtiqueta:"));
            let line: Vec<_> = source.chars().collect();
            let cases = HashMap::from([("MIETIQUETA".to_string(), "mIetiqueta".to_string())]);
            let mut expected = source.clone();
            expected.insert_str(span.start, "▶ ");
            let palette = current_syntax_palette();
            for ansi in [false, true] {
                let full = render_debug_source_window(
                    &line,
                    0,
                    usize::MAX,
                    snapshot.location.statement,
                    Some(span),
                    ansi,
                    Some(&cases),
                );
                let chars = rendered_character_styles(&full);
                assert_eq!(chars.iter().map(|(ch, _)| ch).collect::<String>(), expected);
                assert_eq!(full.matches('▶').count(), 1);
                assert_eq!(
                    full.matches(DEBUG_STATEMENT_PLACEHOLDER).count(),
                    comment.matches(DEBUG_STATEMENT_PLACEHOLDER).count()
                );
                if ansi {
                    assert_eq!(
                        chars
                            .iter()
                            .filter(|(_, style)| style.ends_with(palette.label))
                            .map(|(ch, _)| ch)
                            .collect::<String>(),
                        "MiEtiqueta:"
                    );
                    assert_eq!(
                        chars
                            .iter()
                            .filter(|(_, style)| style.ends_with(palette.comment))
                            .map(|(ch, _)| ch)
                            .collect::<String>(),
                        comment
                            .strip_prefix(' ')
                            .unwrap_or(&comment)
                            .strip_prefix('\'')
                            .unwrap_or("")
                    );
                    let selected = apply_debug_selection_style(&full, &[6..16], true);
                    assert_eq!(visible_width(&selected), expected.chars().count());
                    assert!(selected.contains(palette.label));
                    assert_eq!(selected.matches('▶').count(), 1);
                }
                for left in 0..=chars.len() + 1 {
                    for width in [0, 1, 2, 4, 12, 60] {
                        let clipped = render_debug_source_window(
                            &line,
                            left,
                            width,
                            snapshot.location.statement,
                            Some(span),
                            ansi,
                            Some(&cases),
                        );
                        let start = left.min(chars.len());
                        let end = left.saturating_add(width).min(chars.len());
                        assert_eq!(
                            rendered_character_styles(&clipped),
                            chars[start..end],
                            "left={left}, width={width}, source={source}"
                        );
                        assert_eq!(
                            rendered_character_styles(&format!("{clipped}§")).last(),
                            Some(&('§', String::new()))
                        );
                    }
                }
            }
            assert_eq!(*observed.borrow().as_ref().unwrap(), snapshot);
        }
    }

    #[test]
    fn input_line_layout_keeps_edge_caret_and_wrapped_tail() {
        assert_eq!(input_line_rows("", 4), [""]);
        assert_eq!(input_line_rows("abcd", 4), ["abcd", ""]);
        assert_eq!(input_line_rows("abcdefghi", 4), ["abcd", "efgh", "i"]);
        assert_eq!(input_line_rows("áñΩxy", 4), ["áñΩx", "y"]);
        assert_eq!(input_line_first_row(0, 5, 6, 3), 3);
        assert_eq!(input_line_first_row(3, 0, 6, 3), 0);
        assert_eq!(input_line_first_row(3, 1, 2, 3), 0);
    }

    #[test]
    fn input_line_wrapping_preserves_string_colour_across_rows() {
        let rendered = format!("{ORCHID}abcdefgh{RESET}X");
        assert_eq!(
            input_line_rows(&rendered, 4),
            [
                format!("{ORCHID}abcd{RESET}"),
                format!("{ORCHID}efgh{RESET}"),
                format!("{ORCHID}{RESET}X"),
            ]
        );
        let source = "10 PRINT \"abcdefghijk\": REM next line";
        let rendered = syntax_highlight_raw_with_cases(source, true, None);
        let rows = input_line_rows(&rendered, 8);
        let mut plain = String::new();
        let mut in_escape = false;
        for ch in rows.iter().flat_map(|row| row.chars()) {
            if ch == '\x1b' {
                in_escape = true;
            } else if in_escape {
                if ch == 'm' {
                    in_escape = false;
                }
            } else {
                plain.push(ch);
            }
        }
        assert_eq!(plain, source);
        assert!(rows.iter().all(|row| visible_width(row) <= 8));
    }

    #[test]
    fn prompt_assistance_respects_edited_quotes_and_extensions() {
        // Reproduce backspacing the name, with and without its opening quote.
        for remove_opening in [false, true] {
            let mut buffer: Vec<char> = "LOAD \"pimachin.bas\"".chars().collect();
            let mut cursor = 14;
            let stop = if remove_opening { 5 } else { 6 };
            while cursor > stop {
                cursor -= 1;
                buffer.remove(cursor);
            }
            if remove_opening {
                assert_eq!(buffer.iter().collect::<String>(), "LOAD .bas\"");
                insert_editing_buffer_char(&mut buffer, &mut cursor, '"');
                materialize_prompt_assistance(&mut buffer, &mut cursor);
                assert_eq!(cursor, 6);
                assert_eq!(buffer.iter().collect::<String>(), "LOAD \".bas\"");
            } else {
                cursor += 1;
                insert_editing_buffer_char(&mut buffer, &mut cursor, 'e');
                materialize_prompt_assistance(&mut buffer, &mut cursor);
                assert_eq!(cursor, 8);
                assert_eq!(buffer.iter().collect::<String>(), "LOAD \".ebas\"");
            }
        }
        for input in ["LOAD \"a.b.c\"", "SAVE \"demo.XXX\"", "LOAD \"demo.BAS\""] {
            let mut buffer = Vec::new();
            let mut cursor = 0;
            for ch in input.chars() {
                insert_editing_buffer_char(&mut buffer, &mut cursor, ch);
                materialize_prompt_assistance(&mut buffer, &mut cursor);
            }
            assert_eq!(buffer.iter().collect::<String>(), input);
            assert_eq!(cursor, buffer.len());
        }
    }

    #[test]
    fn prompt_assistance_file_names_remain_typeable() {
        for (input, expected) in [
            ("LOAD \"demo.bas\"", "LOAD \"demo.bas\""),
            ("SAVE \"demo\"", "SAVE \"demo.bas\""),
            ("LOAD \"pimachin.XXX\"", "LOAD \"pimachin.XXX\""),
            ("SAVE \"samples/demo\"", "SAVE \"samples/demo.bas\""),
            ("MERGE \"demo\"", "MERGE \"demo.bas\""),
            ("CHAIN MERGE \"demo\"", "CHAIN MERGE \"demo.bas\""),
        ] {
            let mut buffer = Vec::new();
            let mut cursor = 0;
            for ch in input.chars() {
                insert_editing_buffer_char(&mut buffer, &mut cursor, ch);
                materialize_prompt_assistance(&mut buffer, &mut cursor);
            }
            assert_eq!(buffer.iter().collect::<String>(), expected, "{input}");
            assert_eq!(cursor, buffer.len(), "{input}");
        }
    }

    #[test]
    fn prompt_assistance_is_real_and_keeps_caret_inside_quotes() {
        let mut buffer = Vec::new();
        let mut cursor = 0;
        for ch in "CD\"samples".chars() {
            insert_editing_buffer_char(&mut buffer, &mut cursor, ch);
            materialize_prompt_assistance(&mut buffer, &mut cursor);
        }
        assert_eq!(buffer.iter().collect::<String>(), "CD \"samples\"");
        assert_eq!(cursor, buffer.len() - 1);
        insert_editing_buffer_char(&mut buffer, &mut cursor, '"');
        materialize_prompt_assistance(&mut buffer, &mut cursor);
        assert_eq!(cursor, buffer.len());
        for ch in " : CAT".chars() {
            insert_editing_buffer_char(&mut buffer, &mut cursor, ch);
            materialize_prompt_assistance(&mut buffer, &mut cursor);
        }
        assert_eq!(buffer.iter().collect::<String>(), "CD \"samples\" : CAT");
        buffer.remove(3);
        assert_eq!(
            syntax_highlight_raw_with_cases(&buffer.iter().collect::<String>(), false, None),
            "CD samples\" : CAT"
        );
    }

    #[test]
    fn prompt_assistance_preserves_partial_numbers_and_literal_colons() {
        for input in [
            "PRINT 1.25E-3",
            "PRINT .5",
            "PRINT \"a:b",
            "REM a\"b",
            "PRINT 1 ' a\"b",
        ] {
            let mut buffer = Vec::new();
            let mut cursor = 0;
            for ch in input.chars() {
                insert_editing_buffer_char(&mut buffer, &mut cursor, ch);
                materialize_prompt_assistance(&mut buffer, &mut cursor);
            }
            let expected = if input == "PRINT \"a:b" {
                "PRINT \"a:b\""
            } else {
                input
            };
            assert_eq!(buffer.iter().collect::<String>(), expected, "{input}");
        }
    }

    fn type_prompt_text(buffer: &mut Vec<char>, cursor: &mut usize, text: &str) {
        for ch in text.chars() {
            insert_editing_buffer_char(buffer, cursor, ch);
            materialize_prompt_assistance(buffer, cursor);
        }
    }

    #[test]
    fn prompt_keyword_prefixes_preserve_the_spelling_that_was_typed() {
        for source in [
            "valor=7",
            "printer=9",
            "orange=2",
            "format=3",
            "remember=4",
            "dataset=5",
            "helpful=6",
            "inkwell=8",
            "screenName=1",
            "vALor=7",
            "pruebaOR=7",
        ] {
            let mut buffer = Vec::new();
            let mut cursor = 0;
            type_prompt_text(&mut buffer, &mut cursor, source);
            let text: String = buffer.iter().collect();
            assert_eq!(text, source);
            assert_eq!(cursor, buffer.len());
            assert_eq!(normalize_code(&text), source);
            let name = source.split('=').next().unwrap();
            let variable = current_syntax_palette().variable;
            assert!(
                syntax_highlight_raw_with_cases(&text, true, None)
                    .contains(&format!("{variable}{name}{RESET}")),
                "{source}"
            );
        }
    }

    #[test]
    fn prompt_live_capitals_are_reversible_when_a_keyword_becomes_a_variable() {
        let mut buffer = Vec::new();
        let mut cursor = 0;
        type_prompt_text(&mut buffer, &mut cursor, "val");
        let text: String = buffer.iter().collect();
        assert_eq!(text, "val");
        let other = current_syntax_palette().other;
        assert!(syntax_highlight_raw_with_cases(&text, true, None)
            .contains(&format!("{other}VAL{RESET}")));
        type_prompt_text(&mut buffer, &mut cursor, "or=7");
        assert_eq!(buffer.iter().collect::<String>(), "valor=7");
    }

    #[test]
    fn prompt_deleting_and_joining_words_does_not_freeze_keyword_case() {
        let other = current_syntax_palette().other;
        for source in ["valor=7", "VALor=7"] {
            let mut buffer = Vec::new();
            let mut cursor = 0;
            type_prompt_text(&mut buffer, &mut cursor, source);
            cursor = 0;
            for _ in 0..3 {
                buffer.remove(cursor);
            }
            assert_eq!(buffer.iter().collect::<String>(), "or=7");
            assert!(syntax_highlight_raw_with_cases("or=7", true, None)
                .contains(&format!("{other}OR{RESET}")));
            type_prompt_text(&mut buffer, &mut cursor, "prueba");
            assert_eq!(buffer.iter().collect::<String>(), "pruebaor=7");
        }
        let mut buffer = Vec::new();
        let mut cursor = 0;
        type_prompt_text(&mut buffer, &mut cursor, "print er=9");
        cursor = 6;
        cursor -= 1;
        buffer.remove(cursor);
        assert_eq!(buffer.iter().collect::<String>(), "printer=9");
        type_prompt_text(&mut buffer, &mut cursor, "x");
        assert_eq!(buffer.iter().collect::<String>(), "printxer=9");
    }

    #[test]
    fn prompt_cursor_inside_identifier_is_not_a_word_boundary() {
        for word in [
            "valor", "printer", "pruebaor", "remember", "dataset", "helpful",
        ] {
            let source = format!("{word}=7");
            for cursor in 0..=word.len() {
                assert_eq!(
                    normalize_code_for_editing(&source, cursor),
                    source,
                    "{source}, cursor={cursor}"
                );
                assert_eq!(normalized_cursor_position(&source, cursor), cursor);
            }
        }
    }

    #[test]
    fn prompt_preserves_literal_case_and_normalizes_keywords_on_acceptance() {
        for (source, normalized) in [
            ("print valor+val(\"7\")", "PRINT valor+VAL(\"7\")"),
            (
                "data val,print,or : print dataset",
                "DATA val,print,or : PRINT dataset",
            ),
            ("rem val Print or", "REM val Print or"),
            ("print 1 ' val Print or", "PRINT 1 ' val Print or"),
            ("help val", "HELP VAL"),
        ] {
            let mut buffer = Vec::new();
            let mut cursor = 0;
            type_prompt_text(&mut buffer, &mut cursor, source);
            let text: String = buffer.iter().collect();
            assert_eq!(text, source);
            assert_eq!(normalize_code(&text), normalized);
        }
    }

    #[test]
    fn prompt_lowercase_file_commands_keep_editable_completion() {
        for (source, expected) in [
            ("load\"demo\"", "load \"demo.bas\""),
            ("save \"demo.txt\"", "save \"demo.txt\""),
            ("chain merge \"demo\"", "chain merge \"demo.bas\""),
            ("LoAd \"demo.BAS\"", "LoAd \"demo.BAS\""),
        ] {
            let mut buffer = Vec::new();
            let mut cursor = 0;
            type_prompt_text(&mut buffer, &mut cursor, source);
            assert_eq!(buffer.iter().collect::<String>(), expected);
            assert_eq!(cursor, buffer.len());
        }
    }

    #[test]
    fn cursor_tracks_inserted_command_space_without_jumping_to_bas_suffix() {
        let load = "load\"a";
        assert_eq!(normalize_code(load), "LOAD \"a.bas\"");
        assert_eq!(normalized_cursor_position(load, load.chars().count()), 7);

        let save = "save\"foo";
        assert_eq!(normalize_code(save), "SAVE \"foo.bas\"");
        assert_eq!(normalized_cursor_position(save, save.chars().count()), 9);
    }

    #[test]
    fn cursor_tracks_auto_closing_quote_for_non_bas_commands() {
        let cd = "cd\"a";
        assert_eq!(normalize_code(cd), "CD \"a\"");
        assert_eq!(normalized_cursor_position(cd, cd.chars().count()), 5);
    }

    #[test]
    fn cursor_after_explicit_file_quote_tracks_completed_bas_name() {
        let load = "load\"a\"";
        assert_eq!(normalize_code(load), "LOAD \"a.bas\"");
        assert_eq!(normalized_cursor_position(load, load.chars().count()), 12);
    }

    #[test]
    fn file_command_bas_completion_survives_cursor_before_quote() {
        let load = "load\"demo\"";
        let cursor = "load".chars().count();
        assert_eq!(
            normalize_code_for_editing(load, cursor),
            "load \"demo.bas\""
        );
        assert_eq!(
            normalized_cursor_position(load, cursor),
            "LOAD ".chars().count()
        );

        let open_load = "load\"demo";
        let cursor = "load".chars().count();
        assert_eq!(
            normalize_code_for_editing(open_load, cursor),
            "load \"demo.bas\""
        );
        assert_eq!(
            normalized_cursor_position(open_load, cursor),
            "LOAD ".chars().count()
        );
    }

    #[test]
    fn cursor_after_trailing_colon_tracks_live_separator_space() {
        let line = "10 print 1:";
        let normalized = normalize_code(line);
        assert_eq!(normalized, "10 PRINT 1 :");
        assert_eq!(
            normalized_cursor_position(line, line.chars().count()),
            normalized.chars().count()
        );
    }

    #[test]
    fn live_input_preserves_number_under_cursor_until_cursor_leaves_it() {
        let decimal = "10 PRINT 1.";
        assert_eq!(
            normalize_code_for_editing(decimal, decimal.chars().count()),
            "10 PRINT 1."
        );
        assert_eq!(normalize_code(decimal), "10 PRINT 1");
        assert_eq!(
            normalized_cursor_position(decimal, decimal.chars().count()),
            "10 PRINT 1.".chars().count()
        );

        let completed_decimal = "10 PRINT 1. + 2";
        let cursor_after_space = "10 PRINT 1. ".chars().count();
        assert_eq!(
            normalize_code_for_editing(completed_decimal, cursor_after_space),
            "10 PRINT 1 + 2"
        );

        let exponent = "10 PRINT 1E+";
        assert_eq!(
            normalize_code_for_editing(exponent, exponent.chars().count()),
            "10 PRINT 1E+"
        );

        let big = "10 PRINT 123456789012345678901234567890";
        assert_eq!(normalize_code_for_editing(big, big.chars().count()), big);

        let leading_decimal = "10 PRINT .5";
        assert_eq!(
            normalize_code_for_editing(leading_decimal, "10 PRINT .".chars().count()),
            "10 PRINT .5"
        );
        assert_eq!(
            syntax_highlight_editing_with_cases(decimal, decimal.chars().count(), false, None),
            "10 PRINT 1."
        );
    }

    #[test]
    fn ctrl_c_accepts_shifted_c_from_caps_lock() {
        assert!(is_ctrl_c_key('c', KeyModifiers::CONTROL));
        assert!(is_ctrl_c_key('C', KeyModifiers::CONTROL));
        assert!(!is_ctrl_c_key('c', KeyModifiers::NONE));
    }

    #[test]
    fn alt_gr_printable_characters_are_text_input() {
        let alt_gr = KeyModifiers::CONTROL | KeyModifiers::ALT;

        assert!(should_insert_key_char('#', alt_gr));
        assert!(should_insert_key_char('@', alt_gr));
        assert!(should_insert_key_char('|', alt_gr));
        assert!(!should_insert_key_char('c', KeyModifiers::CONTROL));
        assert!(!should_insert_key_char('c', alt_gr));
    }

    #[test]
    fn editing_buffer_skips_real_and_virtual_closing_quotes() {
        let mut closed: Vec<char> = r#"10 PRINT "A""#.chars().collect();
        let mut cursor = closed.len() - 1;
        insert_editing_buffer_char(&mut closed, &mut cursor, '"');
        assert_eq!(closed.iter().collect::<String>(), r#"10 PRINT "A""#);
        assert_eq!(cursor, closed.len());

        let mut before_opening: Vec<char> = r#"10 PRINT "A""#.chars().collect();
        let mut cursor = "10 PRINT ".chars().count();
        insert_editing_buffer_char(&mut before_opening, &mut cursor, '"');
        assert_eq!(
            before_opening.iter().collect::<String>(),
            r#"10 PRINT ""A""#
        );
        assert_eq!(cursor, "10 PRINT \"".chars().count());

        let mut open: Vec<char> = r#"10 PRINT "A"#.chars().collect();
        let mut cursor = open.len();
        assert!(accept_editing_buffer_virtual_quote(&mut open, &mut cursor));
        assert_eq!(open.iter().collect::<String>(), r#"10 PRINT "A""#);
        assert_eq!(cursor, open.len());
    }

    #[test]
    fn enter_materializes_virtual_closing_quote() {
        let mut empty: Vec<char> = "10 PRINT \"".chars().collect();
        let mut cursor = empty.len();
        assert_eq!(
            finish_editing_buffer(&mut empty, &mut cursor),
            "10 PRINT \"\""
        );
        assert_eq!(cursor, empty.len());

        let mut text: Vec<char> = "10 PRINT \"A".chars().collect();
        let mut cursor = text.len();
        assert_eq!(
            finish_editing_buffer(&mut text, &mut cursor),
            "10 PRINT \"A\""
        );
        assert_eq!(cursor, text.len());

        let mut closed: Vec<char> = "10 PRINT \"\"".chars().collect();
        let mut cursor = closed.len();
        assert_eq!(
            finish_editing_buffer(&mut closed, &mut cursor),
            "10 PRINT \"\""
        );
        assert_eq!(cursor, closed.len());
    }

    #[test]
    fn normalization_closes_empty_unfinished_string() {
        assert_eq!(normalize_code("10 print\""), "10 PRINT \"\"");
        assert_eq!(
            normalize_code_for_editing("10 print\"", "10 print\"".chars().count()),
            "10 print \"\""
        );
    }

    #[test]
    fn history_navigation_walks_up_down_and_restores_draft() {
        let entries = vec!["LIST".to_string(), "RUN".to_string()];
        let mut history = HistoryNavigation::default();
        let draft: Vec<char> = "LO".chars().collect();

        assert_eq!(
            history.previous(&entries, &draft).unwrap(),
            "RUN".chars().collect::<Vec<_>>()
        );
        assert_eq!(
            history.previous(&entries, &[]).unwrap(),
            "LIST".chars().collect::<Vec<_>>()
        );
        assert_eq!(
            history.next(&entries).unwrap(),
            "RUN".chars().collect::<Vec<_>>()
        );
        assert_eq!(history.next(&entries).unwrap(), draft);
    }

    #[test]
    fn raw_highlight_keeps_editor_text_unformatted() {
        let source = "10 print 1:";
        assert_eq!(syntax_highlight_raw_with_cases(source, false, None), source);
        assert_eq!(
            syntax_highlight_with_cases(source, false, None),
            "10 PRINT 1 :"
        );
    }

    #[test]
    fn removed_showcase_commands_are_ordinary_identifiers() {
        let cases = HashMap::from([
            ("TOUR".to_string(), "tour".to_string()),
            ("SAMPLES".to_string(), "Samples".to_string()),
        ]);

        assert_eq!(
            syntax_highlight_with_cases("tour", false, Some(&cases)),
            "tour"
        );
        assert_eq!(
            syntax_highlight_with_cases("samples", false, Some(&cases)),
            "Samples"
        );
        assert_eq!(
            syntax_highlight_with_cases("PRINT tour; samples", false, Some(&cases)),
            "PRINT tour; Samples"
        );
        assert_eq!(normalize_code("tour"), "tour");
        assert_eq!(normalize_code("samples"), "samples");
        assert!(!is_known_basic_word("TOUR"));
        assert!(!is_known_basic_word("SAMPLES"));
    }

    #[test]
    fn help_is_contextual_without_becoming_a_reserved_word() {
        assert_eq!(normalize_code("help"), "HELP");
        assert_eq!(normalize_code("help right$"), "HELP RIGHT$");
        assert_eq!(normalize_code("help '"), "HELP '");
        assert_eq!(normalize_code("  help   right$  "), "  HELP   RIGHT$");
        let SyntaxPalette {
            keyword, other, ..
        } = current_syntax_palette();
        let expected = format!("{keyword}HELP{RESET}{other} {RESET}{other}RIGHT${RESET}");
        assert_eq!(syntax_highlight("help right$", true), expected);
        assert_eq!(
            syntax_highlight_raw_with_cases("help right$", true, None),
            expected
        );

        for cursor in 0..="help right$".chars().count() {
            assert!(
                syntax_highlight_editing_with_cases("help right$", cursor, false, None)
                    .starts_with("HELP ")
            );
        }

        assert!(!is_known_basic_word("HELP"));
        for source in [
            "help=1",
            "help = 1",
            "10 help",
            "10 help=1",
            "PRINT help",
            "help:",
            "help ' comment",
        ] {
            let highlighted = syntax_highlight(source, true);
            assert!(
                !highlighted.contains(&format!("{keyword}HELP{RESET}")),
                "unexpected HELP highlighting for {source}: {highlighted:?}"
            );
        }
        assert_eq!(normalize_code("help=1"), "help=1");
        assert_eq!(normalize_code("help = 1"), "help = 1");
        assert_eq!(normalize_code("10 help"), "10 help");
    }

    #[test]
    fn help_argument_uses_the_catalog_topic_style() {
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            for (topic, style) in [
                ("goto", palette.keyword),
                ("import", palette.keyword),
                ("pack", palette.keyword),
                ("screen   full", palette.keyword),
                ("screen sync", palette.keyword),
                ("else if", palette.keyword),
                ("'", palette.keyword),
                ("and", palette.other),
                ("crop$", palette.other),
                ("@", palette.other),
                ("missingtopic", palette.variable),
            ] {
                let source = format!("  help {topic}");
                let displayed = if style == palette.variable {
                    topic.to_owned()
                } else {
                    topic.to_ascii_uppercase()
                };
                let token = format!("{style}{displayed}{RESET}");
                let raw = highlight_ansi_line(&source, palette);
                let normalized = syntax_highlight_with_theme_for_test(&source, theme);
                assert!(raw.contains(&token), "{theme:?}: {source}: {raw:?}");
                assert!(normalized.contains(&token), "{theme:?}: {source}: {normalized:?}");
            }
        }
        assert!(!is_known_basic_word("PACK"));
        assert!(!is_known_basic_word("IMPORT"));
    }

    #[test]
    fn pack_highlights_contextual_keywords_in_the_prompt() {
        let source = r#"  pack "samples/Target ID.bas" to "Dustline.exe" include "Persist/" persist "scores.csv" id "dustline" gui"#;
        let keywords = ["PACK", "TO", "INCLUDE", "PERSIST", "ID", "GUI"];
        let palette = current_syntax_palette();
        let raw = syntax_highlight_raw_with_cases(source, true, None);
        for keyword in keywords {
            assert!(raw.contains(&format!("{}{keyword}{RESET}", palette.keyword)));
        }
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            let rendered = syntax_highlight_with_theme_for_test(source, theme);
            for keyword in keywords {
                assert!(rendered.contains(&format!("{}{keyword}{RESET}", palette.keyword)));
            }
            assert!(rendered.contains(&format!(
                "{}\"samples/Target ID.bas\"{RESET}",
                palette.string
            )));
        }

        for source in [
            "pack = id",
            "10 pack \"program.bas\" include \"assets/\"",
            "PRINT pack; target; include; persist; id; gui",
        ] {
            let rendered = syntax_highlight_raw_with_cases(source, true, None);
            for keyword in keywords {
                assert!(!rendered.contains(&format!("{}{keyword}{RESET}", palette.keyword)));
            }
        }
        let partial = syntax_highlight_raw_with_cases("pack \"program.bas\" include", true, None);
        assert!(partial.contains(&format!("{}INCLUDE{RESET}", palette.keyword)));
        let removed = syntax_highlight_raw_with_cases("pack \"program.bas\" target", true, None);
        assert!(removed.contains(&format!("{}target{RESET}", palette.variable)));
        let separated =
            syntax_highlight_raw_with_cases("pack \"program.bas\": PRINT include", true, None);
        assert!(separated.contains(&format!("{}include{RESET}", palette.variable)));
    }

    #[test]
    fn mat_map_has_function_style_inside_mat_expressions() {
        let source =
            r#"10 if name$="π" then mat a=trn(map(abs, map(int,a*10)))*2 else mat a=map(sin,b)"#;
        let normalized =
            r#"10 IF name$="π" THEN MAT a=TRN(MAP(ABS, MAP(INT,a*10)))*2 ELSE MAT a=MAP(SIN,b)"#;
        assert_eq!(normalize_code(source), normalized);
        let cases = HashMap::from([("MAP".to_string(), "Map".to_string())]);
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            let mat = format!("{}MAT{RESET}", palette.keyword);
            let map = format!("{}MAP{RESET}", palette.other);
            let int = format!("{}INT{RESET}", palette.other);
            assert_eq!(
                highlight_ansi_line(source, palette).matches(&mat).count(),
                2
            );
            for code in [source, &apply_identifier_case_for_display(source, &cases)] {
                let highlighted = highlight_ansi_line(code, palette);
                assert_eq!(highlighted.matches(&map).count(), 3, "{highlighted:?}");
                assert!(highlighted.contains(&int), "{highlighted:?}");
            }
        }
    }

    #[test]
    fn mat_map_highlighting_keeps_other_map_identifiers() {
        let palette = DARK_SYNTAX_PALETTE;
        let map = format!("{}MAP{RESET}", palette.other);
        let variable = format!("{}map{RESET}", palette.variable);
        for source in [
            "dim map(2) : print map(1)",
            "mat map=a : mat a=map",
            "mat a=int(map(1))",
            "mat a=map(int,b) : print map(1)",
            "print map(1) : rem mat a=map(int,b)",
            "data mat a=map(int,b) : print map(1)",
        ] {
            let highlighted = highlight_ansi_line(source, palette);
            assert!(highlighted.contains(&variable), "{source}: {highlighted:?}");
            assert_eq!(
                highlighted.matches(&map).count(),
                usize::from(source.starts_with("mat a=map(int,b)")),
                "{source}: {highlighted:?}"
            );
        }
    }

    #[test]
    fn solve_syntax_preserves_scalar_identifiers_and_subarray_targets() {
        for (source, expected) in [
            ("10 Solve=7:PRINT Solve", "10 Solve=7 : PRINT Solve"),
            ("10 MAT Solve=A", "10 MAT Solve=A"),
            ("10 MAT X=INT(Solve(1))", "10 MAT X=INT(Solve(1))"),
            (
                "10 mat a(1:2)=solve(Solve,b)",
                "10 MAT a(1:2)=SOLVE(Solve,b)",
            ),
            (
                "10 mat a=trn(solve(b,c))+int(Solve(1))",
                "10 MAT a=TRN(SOLVE(b,c))+INT(Solve(1))",
            ),
        ] {
            assert_eq!(normalize_code(source), expected);
        }
        let cases = HashMap::from([("SOLVE".to_string(), "Solve".to_string())]);
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            let source = "10 MAT x=SOLVE(Solve,b)+INT(Solve(1))";
            let rendered = highlight_normalized_code(
                normalize_code(source),
                true,
                Some(&cases),
                palette,
            );
            assert_eq!(
                rendered.matches(&format!("{}SOLVE{RESET}", palette.other)).count(),
                1
            );
            assert_eq!(
                rendered.matches(&format!("{}Solve{RESET}", palette.variable)).count(),
                2
            );
            assert_eq!(
                syntax_highlight_with_cases(source, false, Some(&cases)),
                source
            );
        }
    }

    #[test]
    fn contextual_byte_offsets_protect_syntax_without_capturing_identifiers() {
        let source = r#"IF text$="π" THEN MAT map=MAP(INT,map):MAT x=SOLVE(solve,b):PRINT Solve(1)"#;
        let offsets = contextual_keyword_byte_offsets(source);
        let words: Vec<_> = offsets
            .iter()
            .map(|offset| {
                source[*offset..]
                    .split(|ch: char| !is_ident_char(ch))
                    .next()
                    .unwrap()
            })
            .collect();
        assert_eq!(words, ["MAP", "SOLVE"]);
        for (source, expected) in [
            ("HELP SCREEN FULL:PRINT Full", vec!["HELP", "SCREEN", "FULL"]),
            (
                r#"PACK "a.bas" TO "a.exe" ID "x" INCLUDE "a" PERSIST "b" GUI:PRINT Gui"#,
                vec!["PACK", "ID", "INCLUDE", "PERSIST", "GUI"],
            ),
            ("PRINT Full:SCREEN FULL OFF", vec!["FULL"]),
            ("MAT V=INT(Solve(1))", vec![]),
            ("IF 1 THEN Wheel", vec![]),
            (r#"PRINT "SCREEN FULL":DATA FULL:REM SCREEN FULL"#, vec![]),
        ] {
            let offsets = contextual_keyword_byte_offsets(source);
            let words: Vec<_> = offsets
                .iter()
                .map(|offset| {
                    source[*offset..]
                        .split(|ch: char| !is_ident_char(ch))
                        .next()
                        .unwrap()
                })
                .collect();
            assert_eq!(words, expected, "{source}");
        }
    }

    #[test]
    fn wheel_is_a_keyword_in_on_mouse_and_an_identifier_elsewhere() {
        let code = "10 IF wheel=1 THEN on mouse wheel gosub Wheel";
        assert_eq!(
            normalize_code(code),
            "10 IF wheel=1 THEN ON MOUSE WHEEL GOSUB Wheel"
        );
        assert_eq!(normalize_code("20 Wheel:"), "20 Wheel:");
        assert!(!language::is_reserved_base_name("WHEEL"));

        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            let event = format!("{}WHEEL{RESET}", palette.keyword);
            for rendered in [
                syntax_highlight_with_theme_for_test(code, theme),
                highlight_main(code, palette, None),
            ] {
                assert!(rendered.contains(&event));
                assert!(rendered.contains(&format!("{}wheel{RESET}", palette.variable)));
                assert!(rendered.contains(&format!("{}Wheel{RESET}", palette.label)));
            }
            for text in [
                r#"PRINT "ON MOUSE WHEEL""#,
                "10 REM ON MOUSE WHEEL GOSUB Wheel",
                "10 DATA on mouse wheel",
                "10 MOUSE WHEEL",
            ] {
                assert!(!highlight_main(text, palette, None).contains(&event));
            }
        }
    }

    #[test]
    fn mesh_modifiers_are_only_keywords_in_context() {
        for (command, modifier) in [
            ("10 meshlight add -1,1,2,1,.5,RGB(255,0,0)", "add"),
            ("meshlight sun 1,2,3,.5", "sun"),
            ("10 IF 1 THEN meshshadow map d", "map"),
            ("10 IF 1 THEN meshshadow use 2,.8,.02", "use"),
        ] {
            assert_eq!(
                contextual_keyword_byte_offsets(command),
                [command.find(modifier).unwrap()]
            );
        }
        for command in [
            "meshlight add * 3,0,0,1,1,1",
            "meshlight sun ,0,0,1,1,1",
            "meshshadow map , .5",
            "meshshadow use , .5",
            "10 REM meshlight sun 1,2,3,.5",
        ] {
            assert!(contextual_keyword_byte_offsets(command).is_empty());
        }
    }

    #[test]
    fn scene_is_a_keyword_only_as_a_mesh_modifier() {
        let conditional = r#"10 if name$="π" then tmesh t$,d,v,f, Scene scene else gmesh d,v, Scene"#;
        assert_eq!(
            normalize_code(conditional),
            r#"10 IF name$="π" THEN TMESH t$,d,v,f, Scene SCENE ELSE GMESH d,v, Scene"#
        );
        assert_eq!(
            contextual_keyword_byte_offsets(conditional),
            [conditional.find("scene").unwrap()]
        );
        assert!(!language::is_reserved_base_name("SCENE"));
        let cases = HashMap::from([("SCENE".to_string(), "Scene".to_string())]);
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            let keyword = format!("{}SCENE{RESET}", palette.keyword);
            let variable = format!("{}Scene{RESET}", palette.variable);
            for source in [
                "fmesh d,v,f,c scene",
                "10 gmesh d,v,f scene",
                "10 meshbounds v,b scene",
                "10 gline d,1,2,3,4,5,6,7,8,9,10,11,12 scene",
                "10 DATA scene:fmesh d,v,f,c scene 'scene",
                conditional,
            ] {
                for rendered in [
                    highlight_ansi_line(source, palette),
                    syntax_highlight_with_theme_for_test(source, theme),
                ] {
                    assert_eq!(rendered.matches(&keyword).count(), 1, "{source}: {rendered:?}");
                }
            }
            let with_cases =
                highlight_ansi_line(&apply_identifier_case_for_display(conditional, &cases), palette);
            assert_eq!(with_cases.matches(&keyword).count(), 1);
            assert_eq!(with_cases.matches(&variable).count(), 2);

            for source in [
                "10 Scene=1:PRINT Scene",
                "10 FMESH d,v,f, Scene",
                "10 GMESH d,v, Scene",
                "10 MESHBOUNDS v, Scene",
                "10 GLINE d,1,2,3,4,5,6,7,8,9,10,11,12 + Scene",
                "10 TMESH t$,d,v,f,uv, Scene",
                "10 TMESH t$,d,v,f, Scene",
                "10 MESHPOSE 0,0,0,0,0, Scene",
            ] {
                let rendered = highlight_ansi_line(source, palette);
                assert!(rendered.contains(&variable), "{source}: {rendered:?}");
                assert!(!rendered.contains(&keyword), "{source}: {rendered:?}");
            }
            for source in [
                r#"PRINT "GMESH d,v,f scene""#,
                "10 REM GMESH d,v,f scene",
                "10 DATA GMESH d,v,f scene",
                "10 PRINT 1 'GMESH d,v,f scene",
                "10 Scene:",
            ] {
                assert!(!highlight_ansi_line(source, palette).contains(&keyword));
            }
        }
    }

    #[test]
    fn screen_subcommands_are_contextual_keywords_in_both_syntax_themes() {
        for name in ["full", "sync"] {
            let keyword = name.to_ascii_uppercase();
            for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
                let palette = syntax_palette_for(theme);
                for source in [
                    format!("screen {name} on"),
                    format!("10 screen {name} off"),
                    format!("10 MODE 640,360:screen {name} on"),
                    format!("10 IF {name}=1 THEN screen {name} on ELSE screen {name} off"),
                    format!("10 DATA screen {name} on:screen {name} off"),
                ] {
                    let rendered = syntax_highlight_with_theme_for_test(&source, theme);
                    assert!(
                        rendered.contains(&format!("{}{keyword}{RESET}", palette.keyword)),
                        "{theme:?}: {source}: {rendered:?}"
                    );
                    let raw = highlight_main(&source, palette, None);
                    assert!(raw.contains(&format!("{}{keyword}{RESET}", palette.keyword)));
                }
                for source in [
                    format!("{name}=1:PRINT {name}"),
                    format!("10 SCREEN {name}$"),
                    format!("10 SCREEN {name}Image$"),
                    format!("10 PRINT \"SCREEN {name} on\""),
                    format!("10 DATA screen {name} on,\"SCREEN {keyword} OFF\""),
                    format!("10 REM screen {name} on"),
                    format!("10 PRINT 1 ' SCREEN {name} on"),
                    format!("10 PRINT SCREEN {keyword} ON"),
                ] {
                    let rendered = syntax_highlight_with_theme_for_test(&source, theme);
                    assert!(
                        !rendered.contains(&format!("{}{keyword}{RESET}", palette.keyword)),
                        "{theme:?}: {source}: {rendered:?}"
                    );
                }
                let variable = syntax_highlight_with_theme_for_test(
                    &format!("{name}=1:SCREEN {name}$"),
                    theme,
                );
                assert!(variable.contains(&format!("{}{name}{RESET}", palette.variable)));
                assert!(variable.contains(&format!("{}{name}${RESET}", palette.variable)));
            }
            assert!(!is_known_basic_word(&keyword));
            assert!(!language::is_reserved_base_name(&keyword));
            assert_eq!(
                normalize_code(&format!("screen {name} on")),
                format!("SCREEN {keyword} ON")
            );
            assert_eq!(
                normalize_code(&format!("{name}=1:SCREEN {name}$")),
                format!("{name}=1 : SCREEN {name}$")
            );
            for prefix in ["DATA", "REM"] {
                let source = format!("{prefix} screen {name} on");
                assert_eq!(normalize_code(&source), source);
            }
        }
    }

    #[test]
    fn screen_subcommands_ignore_variable_case_preferences_and_keep_editor_carets() {
        for (name, display) in [
            ("full", "FuLl"),
            ("sync", "SyNc"),
            ("antialias", "AntiAlias"),
            ("bilinear", "BiLinear"),
            ("mipmap", "MipMap"),
        ] {
            let keyword = name.to_ascii_uppercase();
            let cases = HashMap::from([
                (keyword.clone(), display.to_string()),
                (format!("{keyword}$"), format!("{display}$")),
            ]);
            let source = format!(
                "10 IF {name}=1 THEN screen {name} on ELSE screen {name} off:SCREEN {name}$"
            );
            let displayed = syntax_highlight_with_cases(&source, false, Some(&cases));
            assert!(displayed.contains(&format!(
                "IF {display}=1 THEN SCREEN {keyword} ON ELSE SCREEN {keyword} OFF"
            )));
            assert!(displayed.ends_with(&format!("SCREEN {display}$")));
            for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
                let palette = syntax_palette_for(theme);
                let rendered =
                    highlight_normalized_code(normalize_code(&source), true, Some(&cases), palette);
                assert_eq!(
                    rendered
                        .matches(&format!("{}{keyword}{RESET}", palette.keyword))
                        .count(),
                    2
                );
                assert!(rendered.contains(&format!("{}{display}{RESET}", palette.variable)));
                assert!(rendered.contains(&format!("{}{display}${RESET}", palette.variable)));
            }
            let editing = format!("10 screen {name} off");
            let palette = current_syntax_palette();
            for cursor in 0..=editing.chars().count() {
                assert_eq!(normalize_code_for_editing(&editing, cursor), editing);
                let rendered =
                    syntax_highlight_editing_with_cases(&editing, cursor, true, Some(&cases));
                assert!(rendered.contains(&format!("{}{keyword}{RESET}", palette.keyword)));
                assert!(!rendered.contains(&format!("{}{display}{RESET}", palette.variable)));
            }
            let raw =
                syntax_highlight_raw_with_cases(&format!("screen {name} off"), true, Some(&cases));
            assert!(raw.contains(&format!("{}{keyword}{RESET}", palette.keyword)));
        }
    }

    #[test]
    fn screen_sync_typing_preserves_case_and_becomes_a_variable_with_a_suffix() {
        let mut buffer = Vec::new();
        let mut cursor = 0;
        type_prompt_text(&mut buffer, &mut cursor, "screen sYnC");
        let source = buffer.iter().collect::<String>();
        assert_eq!(source, "screen sYnC");
        let SyntaxPalette {
            keyword, variable, ..
        } = current_syntax_palette();
        assert!(syntax_highlight_raw_with_cases(&source, true, None)
            .contains(&format!("{keyword}SYNC{RESET}")));
        type_prompt_text(&mut buffer, &mut cursor, "$");
        let source = buffer.iter().collect::<String>();
        assert_eq!(source, "screen sYnC$");
        assert_eq!(cursor, source.chars().count());
        assert!(syntax_highlight_raw_with_cases(&source, true, None)
            .contains(&format!("{variable}sYnC${RESET}")));
        for cursor in 0..=source.chars().count() {
            assert_eq!(normalize_code_for_editing(&source, cursor), source);
        }
    }

    #[test]
    fn clipped_screen_sync_keeps_context_in_both_syntax_themes() {
        let source = "10 SCREEN SYNC ON:sync$=\"SYNC\":sync=1";
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            let rendered = highlight_normalized_code(source.to_string(), true, None, palette);
            assert_eq!(
                rendered_line_window(&rendered, source.find("SYNC").unwrap() + 1, 2),
                format!("{}YN{RESET}", palette.keyword)
            );
            assert_eq!(
                rendered_line_window(&rendered, source.find("sync$").unwrap(), 4),
                format!("{}sync{RESET}", palette.variable)
            );
        }
    }

    #[test]
    fn rgba_is_contextual_to_the_bload_suffix() {
        let source = r#"10 IF ready THEN bload "ñ:AS.png",image$ as rgba ELSE PRINT rgba"#;
        assert_eq!(
            normalize_code(source),
            r#"10 IF ready THEN BLOAD "ñ:AS.png",image$ AS RGBA ELSE PRINT rgba"#
        );
        let palette = current_syntax_palette();
        let cases = HashMap::from([("RGBA".to_owned(), "Rgba".to_owned())]);
        let styled = syntax_highlight_raw_with_cases(source, true, Some(&cases));
        let keyword = format!("{}RGBA{RESET}", palette.keyword);
        assert_eq!(styled.matches(&keyword).count(), 1, "{styled:?}");
        assert!(styled.contains(&format!("{}Rgba{RESET}", palette.variable)));

        let after_data = r#"10 DATA BLOAD image$,AS rgba : BLOAD image$,image$ AS rgba ' AS rgba"#;
        let styled = syntax_highlight_raw_with_cases(after_data, true, None);
        assert_eq!(styled.matches(&keyword).count(), 1, "{styled:?}");
        for source in [
            r#"BLOAD "AS RGBA",image$ : PRINT rgba"#,
            "BLOAD image$,PIC$(AS rgba)",
            "rgba = 5",
        ] {
            assert!(
                !syntax_highlight_raw_with_cases(source, true, None).contains(&keyword),
                "{source}"
            );
        }
        assert!(!language::is_reserved_base_name("RGBA"));
    }

    #[test]
    fn del_is_contextual_to_the_sprite_subcommand() {
        let source = "10 IF expired THEN sprite del id ELSE PRINT del";
        assert_eq!(
            normalize_code(source),
            "10 IF expired THEN SPRITE DEL id ELSE PRINT del"
        );
        let palette = current_syntax_palette();
        let styled = syntax_highlight_raw_with_cases(source, true, None);
        assert!(styled.contains(&format!("{}DEL{RESET}", palette.keyword)));
        assert!(styled.contains(&format!("{}del{RESET}", palette.variable)));
        assert!(!language::is_reserved_base_name("DEL"));
    }

    #[test]
    fn alpha_is_highlighted_and_normalized_as_a_reserved_keyword() {
        let source = "10 FRECTANGLE 0,0,20,20 alpha Opacity:PRINT \"alpha\" ' alpha";
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            let highlighted = syntax_highlight_with_theme_for_test(source, theme);
            assert!(highlighted.contains(&format!("{}ALPHA{RESET}", palette.keyword)));
            assert!(!highlighted.contains(&format!("{}alpha{RESET}", palette.variable)));
            assert!(highlighted.contains(&format!("{}Opacity{RESET}", palette.variable)));
            assert!(highlighted.contains(&format!("{}\"alpha\"{RESET}", palette.string)));
            assert!(highlighted.contains(&format!("{} alpha{RESET}", palette.comment)));
        }
        let palette = current_syntax_palette();
        let raw = syntax_highlight_raw_with_cases("SPRITE MOVE 1,20,30 alpha .5", true, None);
        assert!(raw.contains(&format!("{}ALPHA{RESET}", palette.keyword)));
        assert_eq!(
            normalize_code("FRECTANGLE 0,0,20,20 alpha Opacity"),
            "FRECTANGLE 0,0,20,20 ALPHA Opacity"
        );
        assert_eq!(normalize_code("alphabet=7"), "alphabet=7");
        assert!(is_known_basic_word("ALPHA"));
    }

    #[test]
    fn import_is_normalized_only_in_a_declaration() {
        assert_eq!(normalize_code("10 import=5"), "10 import=5");
        assert_eq!(normalize_code("10 import"), "10 IMPORT");
        assert_eq!(
            normalize_code("10 import \"Timing.bas\" as Timing"),
            "10 IMPORT \"Timing.bas\" AS Timing"
        );
    }

    #[test]
    fn import_is_highlighted_before_its_filename_is_typed() {
        let palette = current_syntax_palette();
        let keyword = format!("{}IMPORT{RESET}", palette.keyword);
        for source in ["import", "10 iMpOrT", "10 import ", "10 import \""] {
            let rendered = syntax_highlight_raw_with_cases(source, true, None);
            assert!(rendered.contains(&keyword), "{source}: {rendered:?}");
        }
        for source in [
            "10 iMpOrT=5",
            "10 iMpOrT = 5",
            "10 iMpOrT$=\"value\"",
            "10 PRINT iMpOrT",
            "10 DATA iMpOrT",
            "10 REM iMpOrT",
        ] {
            let rendered = syntax_highlight_raw_with_cases(source, true, None);
            assert!(!rendered.contains(&keyword), "{source}: {rendered:?}");
        }
        let assignment = syntax_highlight_raw_with_cases("10 iMpOrT = 5", true, None);
        assert!(assignment.contains(&format!("{}iMpOrT{RESET}", palette.variable)));
    }

    #[test]
    fn import_alias_and_qualified_routines_have_distinct_styles_in_both_themes() {
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            assert_ne!(palette.import_alias, palette.variable);
            assert_ne!(palette.import_alias, palette.keyword);
            assert_ne!(palette.import_alias, palette.other);
            assert_ne!(palette.import_alias, palette.label);
            let alias = format!("{}Automata{RESET}", palette.import_alias);

            let declaration = syntax_highlight_with_theme_for_test(
                r#"10 import "automata.bas" as Automata"#,
                theme,
            );
            assert!(declaration.contains(&alias), "{declaration:?}, {theme:?}");

            let call = syntax_highlight_with_theme_for_test(
                "20 IF X THEN CALL Automata.NextGeneration(A)",
                theme,
            );
            let ordinary_call =
                syntax_highlight_with_theme_for_test("20 CALL NextGeneration(A)", theme);
            let subroutine = format!("{}NEXTGENERATION{RESET}", palette.keyword);
            assert!(call.contains(&alias), "{call:?}, {theme:?}");
            assert!(call.contains(&subroutine), "{call:?}, {theme:?}");
            assert!(ordinary_call.contains(&subroutine));

            let expression = syntax_highlight_with_theme_for_test(
                r#"30 PRINT Automata.FnCell(1);"Automata.FnCell(1)" ' Automata.FnCell(1)"#,
                theme,
            );
            let ordinary_function =
                syntax_highlight_with_theme_for_test("30 PRINT FnCell(1)", theme);
            let function = format!("{}FNCELL{RESET}", palette.other);
            assert!(expression.contains(&alias), "{expression:?}, {theme:?}");
            assert!(expression.contains(&function), "{expression:?}, {theme:?}");
            assert!(ordinary_function.contains(&function));
            assert!(
                expression.contains(&format!("{}\"Automata.FnCell(1)\"{RESET}", palette.string))
            );
            assert!(expression.contains(&format!("{} Automata.FnCell(1){RESET}", palette.comment)));
        }
    }

    #[test]
    fn import_alias_spelling_is_independent_of_same_named_variables() {
        let lines = [
            r#"10 IMPORT "automata.bas" AS Automata"#,
            "20 CALL Automata.NextGeneration(Grid)",
            "30 PRINT aUtOmAtA.FNCELL(1,1)",
            "40 automata=1",
        ]
        .map(String::from);
        let editor = BasicEditor::new(&lines);
        let cases = editor_identifier_cases(&editor.lines, None);

        assert_eq!(cases.get("AUTOMATA").map(String::as_str), Some("automata"));
        for source in &lines[..3] {
            assert_eq!(
                syntax_highlight_raw_with_cases(source, false, Some(&cases)),
                *source
            );
            assert_eq!(
                syntax_highlight_with_cases(source, false, Some(&cases)),
                *source
            );
        }
        assert_eq!(
            syntax_highlight_with_cases("50 PRINT AUTOMATA", false, Some(&cases)),
            "50 PRINT automata"
        );
    }

    #[test]
    fn highlighted_functions_constants_and_operators_have_help_topics() {
        for word in language::other_words() {
            assert!(
                crate::help::has_topic(word),
                "highlighted entry {word} has no HELP topic"
            );
        }
    }

    #[test]
    fn data_highlighting_preserves_literal_words_and_resumes_after_colon() {
        let source = "140 DATA olive, lime, navy, teal, tan, maroon, ivory";
        let cases = HashMap::from([("OLIVE".to_string(), "Olive".to_string())]);
        for ansi in [false, true] {
            for rendered in [
                syntax_highlight_with_cases(source, ansi, Some(&cases)),
                syntax_highlight_raw_with_cases(source, ansi, Some(&cases)),
            ] {
                assert!(rendered.contains("olive"));
                assert!(rendered.contains("tan"));
                assert!(!rendered.contains("TAN"));
                assert!(!rendered.contains("Olive"));
            }
        }
        for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
            let palette = syntax_palette_for(theme);
            let rendered = highlight_main(
                "DATA tan, REM, print, \"a:b,c\", 12, -2.5, &hff:PRINT TAN(0)",
                palette,
                None,
            );
            for literal in [" tan", " REM", " print", " \"a:b,c\""] {
                assert!(rendered.contains(&format!("{}{literal}{RESET}", palette.string)));
            }
            assert!(rendered.contains(&format!("{}12{RESET}", palette.number)));
            assert!(rendered.contains(&format!("{}PRINT{RESET}", palette.keyword)));
            assert!(rendered.contains(&format!("{}TAN{RESET}", palette.other)));
        }
        assert_eq!(
            syntax_highlight_raw_with_cases(
                "DATA olive, \"a:b\", olive:PRINT OLIVE",
                false,
                Some(&cases)
            ),
            "DATA olive, \"a:b\", olive:PRINT Olive"
        );
    }

    #[test]
    fn syntax_theme_is_explicit_light_or_default_dark() {
        assert_eq!(
            syntax_theme_from_env_value(Some("light")),
            SyntaxTheme::Light
        );
        assert_eq!(
            syntax_theme_from_env_value(Some(" LIGHT ")),
            SyntaxTheme::Light
        );
        assert_eq!(syntax_theme_from_env_value(Some("dark")), SyntaxTheme::Dark);
        assert_eq!(
            syntax_theme_from_env_value(Some("unknown")),
            SyntaxTheme::Dark
        );
        assert_eq!(syntax_theme_from_env_value(None), SyntaxTheme::Dark);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_dark_syntax_highlights_literal_prefixes_and_tokens() {
        let line = "10 PRINT Variable, 255, &HAB22, &X1010, \"texto\" ' comentario";
        for (palette, tokens) in [
            (
                MACOS_DARK_RGB_PALETTE,
                [
                    "\x1b[38;2;242;166;0m10",
                    "\x1b[1m\x1b[3m\x1b[38;2;242;242;242mPRINT",
                    "\x1b[1m\x1b[38;2;0;187;255mVariable",
                    "\x1b[38;2;242;166;0m255",
                    "\x1b[38;2;148;162;172m&H\x1b[38;2;255;255;98mAB22",
                    "\x1b[38;2;148;162;172m&X\x1b[38;2;255;255;98m1010",
                    "\x1b[38;2;255;147;255m\"texto\"",
                    "\x1b[38;2;0;242;0m comentario",
                ],
            ),
            (
                MACOS_DARK_INDEXED_PALETTE,
                [
                    "\x1b[38;5;214m10",
                    "\x1b[1m\x1b[3m\x1b[38;5;255mPRINT",
                    "\x1b[1m\x1b[38;5;39mVariable",
                    "\x1b[38;5;214m255",
                    "\x1b[38;5;247m&H\x1b[38;5;227mAB22",
                    "\x1b[38;5;247m&X\x1b[38;5;227m1010",
                    "\x1b[38;5;213m\"texto\"",
                    "\x1b[38;5;46m comentario",
                ],
            ),
        ] {
            let rendered = highlight_normalized_code(normalize_code(line), true, None, palette);
            for token in tokens {
                assert!(rendered.contains(token), "{token:?}: {rendered:?}");
            }
        }
    }

    #[test]
    fn light_syntax_theme_uses_dark_visible_styles() {
        let highlighted =
            syntax_highlight_with_theme_for_test("10 PRINT ABS(X)+&HFF", SyntaxTheme::Light);

        assert!(highlighted.contains(&format!("{LIGHT_KEYWORD_STYLE}PRINT{RESET}")));
        assert!(highlighted.contains(&format!("{LIGHT_OTHER_STYLE}ABS{RESET}")));
        assert!(highlighted.contains(&format!("{LIGHT_VARIABLE_STYLE}X{RESET}")));
        assert!(highlighted.contains(&format!("{LIGHT_HEADER_STYLE}&H{LIGHT_HEX_STYLE}FF{RESET}")));
        let dark_keyword = syntax_palette_for(SyntaxTheme::Dark).keyword;
        assert!(!highlighted.contains(&format!("{dark_keyword}PRINT{RESET}")));
        assert_eq!(
            syntax_palette_for(SyntaxTheme::Light).error,
            LIGHT_ERROR_STYLE
        );
    }

    #[test]
    fn live_separator_formatting_updates_buffer_and_cursor() {
        let mut top_level: Vec<char> = "10 print 1:print 2".chars().collect();
        let mut cursor = top_level.len();
        assert!(format_editing_separators_with_cursor(
            &mut top_level,
            &mut cursor
        ));
        assert_eq!(top_level.iter().collect::<String>(), "10 print 1 : print 2");
        assert_eq!(cursor, top_level.len());

        let mut trailing: Vec<char> = "10 print 1:".chars().collect();
        let mut cursor = trailing.len();
        assert!(format_editing_separators_with_cursor(
            &mut trailing,
            &mut cursor
        ));
        assert_eq!(trailing.iter().collect::<String>(), "10 print 1 : ");
        assert_eq!(cursor, trailing.len());

        let mut if_body: Vec<char> = "10 if a then print 1:print 2 else print 3:print 4"
            .chars()
            .collect();
        let mut cursor = if_body.len();
        assert!(!format_editing_separators_with_cursor(
            &mut if_body,
            &mut cursor
        ));

        let mut spaced_if_body: Vec<char> = "10 if a then print 1 : print 2".chars().collect();
        let mut cursor = spaced_if_body.len();
        assert!(format_editing_separators_with_cursor(
            &mut spaced_if_body,
            &mut cursor
        ));
        assert_eq!(
            spaced_if_body.iter().collect::<String>(),
            "10 if a then print 1:print 2"
        );
        assert_eq!(cursor, spaced_if_body.len());

        let mut comment: Vec<char> = "10 print 1'comment".chars().collect();
        let mut cursor = comment.len();
        assert!(format_editing_separators_with_cursor(
            &mut comment,
            &mut cursor
        ));
        assert_eq!(comment.iter().collect::<String>(), "10 print 1 'comment");
        assert_eq!(cursor, comment.len());
    }

    #[test]
    fn matrix_range_spacing_is_preserved_and_top_level_separators_are_formatted() {
        for (source, expected) in [
            ("10 MAT A=B(2:5,1:3)", "10 MAT A=B(2:5,1:3)"),
            ("10 MAT A=B(2 : 5,1 : 3)", "10 MAT A=B(2 : 5,1 : 3)"),
            (
                "20 MAT A(2 : 5,1 : 3)=B(1 : 4,2 : 4):PRINT A(2,1)",
                "20 MAT A(2 : 5,1 : 3)=B(1 : 4,2 : 4) : PRINT A(2,1)",
            ),
            ("MAT A=B(8 : -1,)", "MAT A=B(8 : -1,)"),
            ("MAT A=B(,2 : 4)", "MAT A=B(,2 : 4)"),
            ("MAT A(2 : 5 , 1 : 3) = 5", "MAT A(2 : 5 , 1 : 3) = 5"),
            (
                "MAT A=B((1+ABS(-2)) : LBOUND(B,1)+3,1 : 4)",
                "MAT A=B((1+ABS(-2)) : LBOUND(B,1)+3,1 : 4)",
            ),
            (
                "IF OK THEN MAT A=B(2 : 5,1 : 3) : PRINT 1 ELSE MAT A=B(8 : -1,)",
                "IF OK THEN MAT A=B(2 : 5,1 : 3):PRINT 1 ELSE MAT A=B(8 : -1,)",
            ),
        ] {
            assert_eq!(normalize_code(source), expected, "{source}");
            assert_eq!(syntax_highlight(source, false), expected, "{source}");
            assert_eq!(normalize_code(expected), expected, "idempotence: {source}");
        }
    }

    #[test]
    fn range_formatting_preserves_strings_comments_and_data_parentheses() {
        for (source, expected) in [
            (
                "MAT A=B(VAL(\"2 : 5\") : 5,1 : 3):PRINT \"(2 : 5)\"",
                "MAT A=B(VAL(\"2 : 5\") : 5,1 : 3) : PRINT \"(2 : 5)\"",
            ),
            (
                "DATA foo(, IF x, REM x:MAT A=B(2 : 5,1 : 3)",
                "DATA foo(, IF x, REM x : MAT A=B(2 : 5,1 : 3)",
            ),
            (
                "DATA \"(2 : 5)\",foo):MAT A=B(2 : 5,1 : 3)",
                "DATA \"(2 : 5)\",foo) : MAT A=B(2 : 5,1 : 3)",
            ),
            ("REM A(2 : 5):PRINT 1", "REM A(2 : 5):PRINT 1"),
            ("REM:A(2 : 5)", "REM:A(2 : 5)"),
            (
                "MAT A=B(2 : 5) ' A(2 : 5):PRINT 1",
                "MAT A=B(2 : 5) ' A(2 : 5):PRINT 1",
            ),
            (
                "IF OK THEN MAT A=B(2 : 5) : REM A(2 : 5):PRINT 1",
                "IF OK THEN MAT A=B(2 : 5):REM A(2 : 5):PRINT 1",
            ),
            (
                "IF OK THEN DATA REM literal( : MAT A=B(2 : 5)",
                "IF OK THEN DATA REM literal(:MAT A=B(2 : 5)",
            ),
        ] {
            assert_eq!(normalize_code(source), expected, "{source}");
        }
    }

    #[test]
    fn live_range_formatting_keeps_the_caret_on_its_side_of_the_colon() {
        for (source, expected) in [
            ("MAT A=B(2  | :  5)", "MAT A=B(2  | :  5)"),
            ("MAT A=B(2 :| 5)", "MAT A=B(2 :| 5)"),
            ("MAT A=B(2:  | 5)", "MAT A=B(2:  | 5)"),
            ("MAT A=B(2 : 5|,1 : 3)", "MAT A=B(2 : 5|,1 : 3)"),
            ("MAT A=B(2 : 5,|1 : 3)", "MAT A=B(2 : 5,|1 : 3)"),
            ("MAT A=B(2 :|", "MAT A=B(2 :|"),
            (
                "MAT A=B(2 : 5,1 : 3):PRINT 1|",
                "MAT A=B(2 : 5,1 : 3) : PRINT 1|",
            ),
        ] {
            let mut cursor = source.chars().position(|ch| ch == '|').unwrap();
            let mut buffer: Vec<char> = source.chars().filter(|ch| *ch != '|').collect();
            format_editing_separators_with_cursor(&mut buffer, &mut cursor);
            assert_eq!(buffer.iter().collect::<String>(), expected.replace('|', ""));
            assert_eq!(cursor, expected.chars().position(|ch| ch == '|').unwrap());
        }
        let partial = "MAT A=B(2:";
        assert!(!cursor_after_unfinished_colon_separator(
            partial,
            partial.len()
        ));
        assert_eq!(normalize_code_for_editing(partial, partial.len()), partial);
        assert_eq!(
            normalized_cursor_position(partial, partial.len()),
            partial.len()
        );
    }

    #[test]
    fn typing_ranges_does_not_insert_statement_separator_spaces() {
        let mut buffer = Vec::new();
        let mut cursor = 0;
        for (source, expected) in [
            (
                "mat A=B(2:5,1:3):print A(2,1)",
                "mat A=B(2:5,1:3) : print A(2,1)",
            ),
            (
                "mat A=B(2 : 5 , 1 : 3):print A(2,1)",
                "mat A=B(2 : 5 , 1 : 3) : print A(2,1)",
            ),
            (
                "if OK then print 1 : print 2 else print 3:print 4",
                "if OK then print 1:print 2 else print 3:print 4",
            ),
        ] {
            buffer.clear();
            cursor = 0;
            type_prompt_text(&mut buffer, &mut cursor, source);
            assert_eq!(buffer.iter().collect::<String>(), expected);
            assert_eq!(cursor, buffer.len());
        }
        let source = "MAT A=B(2 : 5,1 : 3)";
        assert_eq!(syntax_highlight_raw_with_cases(source, false, None), source);
    }

    #[test]
    fn caret_in_inline_if_preserves_ranges_and_compacts_statement_separators() {
        let source = "10 if OK then MAT A=B(2 : 5,1 : 3) : print 1 else MAT A=B(8 : -1,) : print 2";
        let expected = "10 if OK then MAT A=B(2 : 5,1 : 3):print 1 else MAT A=B(8 : -1,):print 2";
        // Include every position inside IF, after the word, and in both branch
        // ranges. The caret must never change the formatter's statement grammar.
        for cursor in 3..=source.chars().count() {
            let marked = mark_cursor(source, cursor);
            for formatted in [
                format_editing_separators(&marked),
                normalize_editing_assistance(&marked, false),
            ] {
                assert_eq!(
                    formatted.matches(CURSOR_MARKER).count(),
                    1,
                    "cursor={cursor}"
                );
                assert_eq!(
                    formatted.replace(CURSOR_MARKER, ""),
                    expected,
                    "cursor={cursor}"
                );
                assert_eq!(format_editing_separators(&formatted), formatted);
            }
        }
        for (source, expected) in [
            (
                "10 |  if OK then MAT A=B(2 : 5) : print 1 else MAT A=B(8 : -1,) : print 2",
                "10 |  if OK then MAT A=B(2 : 5):print 1 else MAT A=B(8 : -1,):print 2",
            ),
            (
                "10 PRINT 0: |  if OK then MAT A=B(2 : 5) : print 1 else MAT A=B(8 : -1,) : print 2",
                "10 PRINT 0 : |  if OK then MAT A=B(2 : 5):print 1 else MAT A=B(8 : -1,):print 2",
            ),
        ] {
            let mut cursor = source.chars().position(|ch| ch == '|').unwrap();
            let mut buffer = source.chars().filter(|ch| *ch != '|').collect();
            format_editing_separators_with_cursor(&mut buffer, &mut cursor);
            assert_eq!(buffer.iter().collect::<String>(), expected.replace('|', ""));
            assert_eq!(cursor, expected.chars().position(|ch| ch == '|').unwrap());
        }
    }

    #[test]
    fn caret_in_literal_keywords_preserves_data_and_rem_text() {
        for (source, expected, word) in [
            (
                "10 DATA foo(, IF x, REM x:MAT A=B(2 : 5)",
                "10 DATA foo(, IF x, REM x : MAT A=B(2 : 5)",
                "DATA",
            ),
            ("10 REM A(2 : 5):PRINT 1", "10 REM A(2 : 5):PRINT 1", "REM"),
            (
                "10 PRINT 0:  REM A(2 : 5):PRINT 1",
                "10 PRINT 0 : REM A(2 : 5):PRINT 1",
                "REM",
            ),
            (
                "10 IF OK THEN DATA foo(, REM x:MAT A=B(2 : 5)",
                "10 IF OK THEN DATA foo(, REM x:MAT A=B(2 : 5)",
                "DATA",
            ),
            (
                "10 IF OK THEN MAT A=B(2 : 5) : REM A(2 : 5):PRINT 1",
                "10 IF OK THEN MAT A=B(2 : 5):REM A(2 : 5):PRINT 1",
                "REM",
            ),
        ] {
            let start = source.find(word).unwrap();
            for cursor in start..=start + word.len() {
                let marked = mark_cursor(source, cursor);
                let formatted = format_editing_separators(&marked);
                assert_eq!(formatted.matches(CURSOR_MARKER).count(), 1);
                assert_eq!(formatted.replace(CURSOR_MARKER, ""), expected, "{marked}");
            }
        }
    }

    #[test]
    fn caret_does_not_split_formatter_keywords_out_of_identifiers() {
        for name in [
            "IFoo", "FNIF", "IF_name", "REMinder", "FNREM", "DATAset", "FNDATA",
        ] {
            let source = format!("10 {name} = A(2 : 5):PRINT 1");
            let expected = format!("10 {name} = A(2 : 5) : PRINT 1");
            for cursor in 3..=3 + name.len() {
                let mut buffer: Vec<char> = source.chars().collect();
                let mut actual_cursor = cursor;
                format_editing_separators_with_cursor(&mut buffer, &mut actual_cursor);
                assert_eq!(buffer.iter().collect::<String>(), expected);
                assert_eq!(actual_cursor, cursor, "{name}, cursor={cursor}");
            }
        }
    }

    #[test]
    fn fullscreen_editor_splits_and_joins_lines() {
        let lines = vec!["10 PRINT 1".to_string()];
        let mut editor = BasicEditor::new(&lines);
        editor.cursor_col = 2;

        editor.insert_newline();
        assert_eq!(
            editor.lines_as_strings(),
            vec!["10".to_string(), " PRINT 1".to_string()]
        );

        editor.backspace();
        assert_eq!(editor.lines_as_strings(), lines);
    }

    #[test]
    fn fullscreen_editor_keeps_quotes_literal_for_multiline_editing() {
        let lines = vec![r#"10 PRINT "A""#.to_string()];
        let mut editor = BasicEditor::new(&lines);
        editor.cursor_col = lines[0].chars().count() - 1;

        editor.insert_char('"');

        assert_eq!(
            editor.lines_as_strings(),
            vec![r#"10 PRINT "A"""#.to_string()]
        );
        assert_eq!(editor.cursor_col, lines[0].chars().count());
        assert!(editor.dirty);

        let open = vec![r#"10 PRINT "A"#.to_string()];
        let mut editor = BasicEditor::new(&open);
        editor.cursor_col = open[0].chars().count();

        editor.move_right();

        assert_eq!(editor.lines_as_strings(), open);
        assert_eq!(editor.cursor_col, open[0].chars().count());
        assert!(!editor.dirty);

        let mut editor = BasicEditor::new(&lines);
        editor.cursor_col = "10 PRINT ".chars().count();

        editor.insert_char('"');

        assert_eq!(
            editor.lines_as_strings(),
            vec![r#"10 PRINT ""A""#.to_string()]
        );
        assert_eq!(editor.cursor_col, "10 PRINT \"".chars().count());
    }

    #[test]
    fn fullscreen_editor_copies_deletes_and_pastes_selection() {
        let lines = vec!["10 PRINT 1".to_string()];
        let mut editor = BasicEditor::new(&lines);
        editor.cursor_col = 3;
        editor.select_right();
        editor.select_right();
        editor.select_right();
        editor.select_right();
        editor.select_right();

        assert!(editor.copy_selection());
        assert_eq!(editor.clipboard, "PRINT");

        editor.delete();
        assert_eq!(editor.lines_as_strings(), vec!["10  1".to_string()]);
        assert_eq!(editor.cursor_col, 3);

        assert!(editor.paste_clipboard());
        assert_eq!(editor.lines_as_strings(), lines);
    }

    #[test]
    fn fullscreen_editor_renumbers_visible_order_and_references() {
        let lines = vec![
            "100 GOTO 295".to_string(),
            "110 PRINT \"A\"".to_string(),
            "295 PRINT \"MOVED\"".to_string(),
            "296 GOSUB 330".to_string(),
            "120 END".to_string(),
            "330 RETURN".to_string(),
        ];
        let mut editor = BasicEditor::new(&lines);

        editor.renumber_visible_lines().unwrap();

        assert_eq!(
            editor.lines_as_strings(),
            vec![
                "100 GOTO 120".to_string(),
                "110 PRINT \"A\"".to_string(),
                "120 PRINT \"MOVED\"".to_string(),
                "130 GOSUB 150".to_string(),
                "140 END".to_string(),
                "150 RETURN".to_string(),
            ]
        );
        assert!(editor.dirty);

        assert!(editor.undo());
        assert_eq!(editor.lines_as_strings(), lines);
    }

    #[test]
    fn fullscreen_editor_renum_rejects_duplicate_line_numbers() {
        let lines = vec!["10 PRINT 1".to_string(), "10 PRINT 2".to_string()];
        let mut editor = BasicEditor::new(&lines);

        assert_eq!(
            editor.renumber_visible_lines().unwrap_err(),
            "duplicate line number"
        );
        assert_eq!(editor.lines_as_strings(), lines);
        assert!(!editor.dirty);
    }

    #[test]
    fn fullscreen_editor_identifier_cases_preserve_existing_forms() {
        let lines = vec!["10 NewVar=1".to_string(), "20 newvar=2".to_string()];
        let editor = BasicEditor::new(&lines);
        let fallback = HashMap::from([("NEWVAR".to_string(), "newvar".to_string())]);

        let cases = editor_identifier_cases(&editor.lines, Some(&fallback));

        assert_eq!(cases.get("NEWVAR"), Some(&"newvar".to_string()));
    }

    #[test]
    fn fullscreen_editor_new_forms_follow_visible_references_and_skip_literals() {
        let lines = vec![
            "10 x=10".to_string(),
            "20 DATA mivar".to_string(),
            "40 MiVar=2".to_string(),
            "30 PRINT mivar".to_string(),
        ];
        let editor = BasicEditor::new(&lines);
        let existing = HashMap::from([("X".to_string(), "X".to_string())]);
        let cases = editor_identifier_cases(&editor.lines, Some(&existing));
        assert_eq!(cases.get("X"), Some(&"X".to_string()));
        assert_eq!(cases.get("MIVAR"), Some(&"MiVar".to_string()));
    }

    #[test]
    fn fullscreen_editor_find_selects_case_insensitive_match() {
        let lines = vec!["10 print 1".to_string(), "20 GOTO 10".to_string()];
        let mut editor = BasicEditor::new(&lines);

        assert_eq!(editor.find_next("PRINT"), Some(EditorFindResult::Found));
        assert_eq!(
            editor.selection_anchor,
            Some(EditorPosition { line: 0, col: 3 })
        );
        assert_eq!(editor.cursor_line, 0);
        assert_eq!(editor.cursor_col, 8);

        assert_eq!(editor.find_next("goto"), Some(EditorFindResult::Found));
        assert_eq!(
            editor.selection_anchor,
            Some(EditorPosition { line: 1, col: 3 })
        );
        assert_eq!(editor.cursor_line, 1);
        assert_eq!(editor.cursor_col, 7);
    }

    #[test]
    fn fullscreen_editor_find_wraps_to_top() {
        let lines = vec!["10 PRINT 1".to_string(), "20 END".to_string()];
        let mut editor = BasicEditor::new(&lines);
        editor.cursor_line = 1;
        editor.cursor_col = 6;

        assert_eq!(editor.find_next("print"), Some(EditorFindResult::Wrapped));
        assert_eq!(
            editor.selection_anchor,
            Some(EditorPosition { line: 0, col: 3 })
        );
        assert_eq!(editor.cursor_line, 0);
        assert_eq!(editor.cursor_col, 8);
    }

    #[test]
    fn fullscreen_editor_replace_search_starts_at_document_top() {
        let lines = vec!["10 PRINT 1".to_string(), "20 PRINT 2".to_string()];
        let mut editor = BasicEditor::new(&lines);
        editor.cursor_line = 1;
        editor.cursor_col = "20 PRINT 2".chars().count();

        assert!(editor.find_first("print"));
        assert_eq!(
            editor.selection_anchor,
            Some(EditorPosition { line: 0, col: 3 })
        );
        assert_eq!(editor.cursor_line, 0);
        assert_eq!(editor.cursor_col, 8);
    }

    #[test]
    fn fullscreen_editor_replace_selected_match_is_undoable() {
        let lines = vec!["10 PRINT 1".to_string(), "20 PRINT 2".to_string()];
        let mut editor = BasicEditor::new(&lines);

        assert_eq!(editor.find_next("print"), Some(EditorFindResult::Found));
        assert!(editor.replace_selected_match("print", "INPUT"));
        assert_eq!(
            editor.lines_as_strings(),
            vec!["10 INPUT 1".to_string(), "20 PRINT 2".to_string()]
        );
        assert!(editor.dirty);
        assert_eq!(editor.selection_anchor, None);
        assert_eq!(editor.cursor_line, 0);
        assert_eq!(editor.cursor_col, 8);

        assert!(editor.undo());
        assert_eq!(editor.lines_as_strings(), lines);
        assert_eq!(
            editor.selection_anchor,
            Some(EditorPosition { line: 0, col: 3 })
        );
        assert_eq!(editor.cursor_line, 0);
        assert_eq!(editor.cursor_col, 8);
        assert!(!editor.dirty);
    }

    #[test]
    fn fullscreen_editor_replace_all_from_selection_stops_at_document_end() {
        let lines = vec![
            "10 PRINT 1".to_string(),
            "20 PRINT 2".to_string(),
            "30 PRINT 3".to_string(),
        ];
        let mut editor = BasicEditor::new(&lines);

        assert_eq!(editor.find_next("print"), Some(EditorFindResult::Found));
        assert!(editor.find_next_without_wrap("print"));
        assert_eq!(
            editor.replace_all_from_selection_to_end("print", "INPUT"),
            2
        );

        assert_eq!(
            editor.lines_as_strings(),
            vec![
                "10 PRINT 1".to_string(),
                "20 INPUT 2".to_string(),
                "30 INPUT 3".to_string(),
            ]
        );

        assert!(editor.undo());
        assert_eq!(editor.lines_as_strings(), lines);
    }

    #[test]
    fn fullscreen_editor_undo_redo_restores_text_and_dirty_state() {
        let lines = vec!["10 PRINT 1".to_string()];
        let mut editor = BasicEditor::new(&lines);
        editor.cursor_col = 2;

        editor.insert_text(" REM");
        assert_eq!(
            editor.lines_as_strings(),
            vec!["10 REM PRINT 1".to_string()]
        );
        assert!(editor.dirty);

        assert!(editor.undo());
        assert_eq!(editor.lines_as_strings(), lines);
        assert!(!editor.dirty);

        assert!(editor.redo());
        assert_eq!(
            editor.lines_as_strings(),
            vec!["10 REM PRINT 1".to_string()]
        );
        assert!(editor.dirty);
    }

    #[test]
    fn fullscreen_editor_selection_rendering_preserves_reset_styles() {
        let rendered = format!("a{RESET}bc");
        let selected = apply_selection_to_rendered(&rendered, true, Some((0, 3)));

        assert!(selected.starts_with(SELECTION_STYLE));
        assert!(selected.contains(&format!("{RESET}{SELECTION_STYLE}")));
        assert!(selected.ends_with(SELECTION_END_STYLE));
        let source = "100 MiEtiqueta:";
        let rendered = syntax_highlight_raw_with_cases(source, true, None);
        let selected = apply_selection_to_rendered(&rendered, true, Some((4, 14)));
        assert_eq!(visible_width(&selected), source.chars().count());
        assert_eq!(
            rendered_character_styles(&selected)
                .iter()
                .map(|(ch, _)| ch)
                .collect::<String>(),
            source
        );
        assert!(selected.contains(current_syntax_palette().label));
        assert!(selected.contains(SELECTION_STYLE));
        assert_eq!(
            rendered_character_styles(&format!("{selected}§")).last(),
            Some(&('§', String::new()))
        );
    }

    #[test]
    fn fullscreen_editor_scrolls_to_keep_cursor_visible() {
        let lines = (0..10).map(|i| format!("{i}")).collect::<Vec<_>>();
        let mut editor = BasicEditor::new(&lines);
        editor.cursor_line = 7;
        editor.cursor_col = 5;

        editor.ensure_cursor_visible(4, 3);

        assert_eq!(editor.top_line, 5);
        assert_eq!(editor.left_col, 2);
    }

    #[test]
    fn fullscreen_editor_moves_to_document_edges() {
        let lines = vec![
            "10 PRINT 1".to_string(),
            "20 PRINT 22".to_string(),
            "30 PRINT 333".to_string(),
        ];
        let mut editor = BasicEditor::new(&lines);
        editor.cursor_line = 1;
        editor.cursor_col = 4;

        editor.move_document_end();
        assert_eq!(editor.cursor_line, 2);
        assert_eq!(editor.cursor_col, "30 PRINT 333".chars().count());

        editor.move_document_start();
        assert_eq!(editor.cursor_line, 0);
        assert_eq!(editor.cursor_col, 0);
    }

    #[test]
    fn editor_status_places_position_at_right_edge() {
        let line = editor_status_line("F12 Apply", true, 12, 34, 24);
        assert_eq!(line.chars().count(), 24);
        assert!(line.ends_with("Ln 12 Col 34"));

        let narrow = editor_status_line("F12 Apply", false, 123, 456, 8);
        assert_eq!(narrow, "Ln 123 C");
    }

    #[test]
    fn status_bar_styles_help_keys_without_changing_width() {
        let plain =
            "F12 Apply Esc Cancel F3/F4 Undo/Redo F9 Renum Tab/Shift+Tab Inspect Enter Collapse Space Pin Ln 1 Col 1";
        let styled = style_editor_status_keys(plain);

        assert_eq!(visible_width(&styled), plain.chars().count());
        assert!(styled.contains(&format!("{STATUS_KEY_STYLE}F12{STATUS_KEY_END_STYLE}")));
        assert!(styled.contains(&format!("{STATUS_KEY_STYLE}F3/F4{STATUS_KEY_END_STYLE}")));
        assert!(styled.contains(&format!("{STATUS_KEY_STYLE}F9{STATUS_KEY_END_STYLE}")));
        assert!(styled.contains(&format!(
            "{STATUS_KEY_STYLE}Esc{STATUS_KEY_END_STYLE} Cancel"
        )));
        assert!(styled.contains(&format!(
            "{STATUS_KEY_STYLE}Tab/Shift+Tab{STATUS_KEY_END_STYLE} Inspect"
        )));
        assert!(styled.contains(&format!(
            "{STATUS_KEY_STYLE}Enter{STATUS_KEY_END_STYLE} Collapse"
        )));
        assert!(styled.contains(&format!(
            "{STATUS_KEY_STYLE}Space{STATUS_KEY_END_STYLE} Pin"
        )));
    }

    fn sample_debug_snapshot() -> crate::debugger::DebugSnapshot {
        use crate::debugger::{
            DebugArrayKind, DebugArraySummary, DebugDataSnapshot, DebugFrameKind, DebugLocation,
            DebugPauseReason, DebugSnapshot, DebugStackFrame, DebugTimerSnapshot, DebugValue,
            DebugVariable,
        };
        DebugSnapshot {
            reason: DebugPauseReason::Breakpoint,
            location: DebugLocation {
                source_path: None,
                line: 20,
                statement: 1,
                source_span: None,
                source: String::from("20 CALL DRAW(I):PRINT I"),
                command: String::from("PRINT I"),
            },
            source_lines: vec![
                String::from("10 A=1"),
                String::from("20 CALL DRAW(I):PRINT I"),
            ],
            variables: vec![
                DebugVariable {
                    name: String::from("I"),
                    value: DebugValue::Number(4.0),
                },
                DebugVariable {
                    name: String::from("NAME$"),
                    value: DebugValue::String(String::from("SHIP")),
                },
            ],
            array_elements: vec![DebugVariable {
                name: String::from("P(7,3)"),
                value: DebugValue::Number(19.0),
            }],
            arrays: vec![DebugArraySummary {
                name: String::from("P"),
                alias_of: Some(String::from("A")),
                kind: DebugArrayKind::Number,
                dimensions: vec![20, 10],
                elements: 231,
            }],
            stack: vec![
                DebugStackFrame {
                    kind: DebugFrameKind::Program,
                    name: None,
                    line: Some(10),
                },
                DebugStackFrame {
                    kind: DebugFrameKind::Sub,
                    name: Some(String::from("DRAW")),
                    line: Some(20),
                },
                DebugStackFrame {
                    kind: DebugFrameKind::Mouse,
                    name: None,
                    line: Some(900),
                },
            ],
            err: 5,
            erl: 120,
            timers: vec![DebugTimerSnapshot {
                number: 1,
                target: 500,
                repeat: true,
                active: true,
                interval: Duration::from_millis(1000),
                remaining: Duration::from_millis(250),
            }],
            data: DebugDataSnapshot::Next {
                position: 4,
                line: 100,
                line_item: 3,
                value: DebugValue::String(String::from("READY")),
            },
        }
    }

    #[test]
    fn debugger_uses_contiguous_function_keys_without_f10_or_f11() {
        use crate::debugger::DebugAction;
        assert_eq!(
            debug_action_for_key(KeyCode::F(4), KeyModifiers::NONE),
            None
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(1), KeyModifiers::NONE),
            Some(DebugAction::Continue)
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(5), KeyModifiers::NONE),
            Some(DebugAction::Continue)
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(6), KeyModifiers::NONE),
            Some(DebugAction::StepInto)
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(7), KeyModifiers::NONE),
            Some(DebugAction::StepOver)
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(8), KeyModifiers::NONE),
            Some(DebugAction::StepOut)
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(10), KeyModifiers::NONE),
            None
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(11), KeyModifiers::NONE),
            None
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(11), KeyModifiers::CONTROL),
            None
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(11), KeyModifiers::SHIFT),
            None
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(11), KeyModifiers::CONTROL | KeyModifiers::SHIFT),
            None
        );
        assert_eq!(
            debug_action_for_key(KeyCode::Esc, KeyModifiers::NONE),
            Some(DebugAction::Abort)
        );
        assert_eq!(
            debug_action_for_key(KeyCode::Char('c'), KeyModifiers::CONTROL),
            Some(DebugAction::Abort)
        );
        assert_eq!(
            debug_action_for_key(
                KeyCode::Char('C'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT
            ),
            Some(DebugAction::Abort)
        );
        assert_eq!(
            debug_action_for_key(KeyCode::F(9), KeyModifiers::NONE),
            Some(DebugAction::Restart)
        );
        let help = BasicEditor::default_help();
        assert!(help.contains("F5/F6 Copy/Paste"));
        assert!(help.contains("F9 Renum"));
        assert!(!help.contains("Break"));
        assert!(!help.contains("Debug"));
        assert!(!help.contains("Step"));
    }

    #[test]
    fn editor_breakpoints_toggle_by_basic_line_and_session_prunes_stale_entries() {
        let lines = vec!["10 PRINT 1".to_string(), "20 END".to_string()];
        let mut editor = BasicEditor::new(&lines);
        assert_eq!(editor.toggle_breakpoint(), Ok((true, 10)));
        assert!(editor.breakpoints.contains(&10));
        assert_eq!(editor.toggle_breakpoint(), Ok((false, 10)));

        editor.cursor_line = 1;
        assert_eq!(editor.toggle_breakpoint(), Ok((true, 20)));
        editor.breakpoints.insert(999);
        assert_eq!(editor.session().breakpoints(), &HashSet::from([20]));

        editor.lines[1] = "REM not a numbered line".chars().collect();
        assert_eq!(editor.toggle_breakpoint(), Err("no BASIC line"));
    }

    #[test]
    fn renum_moves_breakpoints_and_undo_restores_them() {
        let lines = vec![
            "100 GOTO 295".to_string(),
            "295 PRINT 1".to_string(),
            "330 RETURN".to_string(),
        ];
        let mut editor = BasicEditor::with_breakpoints(&lines, HashSet::from([295, 330]));

        editor.renumber_visible_lines().unwrap();
        assert_eq!(editor.breakpoints, HashSet::from([135, 170]));
        assert!(editor.undo());
        assert_eq!(editor.breakpoints, HashSet::from([295, 330]));
    }

    #[test]
    fn debugger_gutter_distinguishes_breakpoint_execution_and_viewed_lines() {
        assert_eq!(render_editor_gutter(false, false, false, false), "   ");
        assert_eq!(render_editor_gutter(false, true, false, false), "●  ");
        assert_eq!(render_editor_gutter(false, false, true, false), "  ●");
        assert_eq!(render_editor_gutter(false, true, true, false), "● ●");
        assert_eq!(render_editor_gutter(false, false, false, true), "  ▶");
        assert_eq!(render_editor_gutter(false, true, false, true), "● ▶");
        assert_eq!(render_editor_gutter(false, true, true, true), "● ●");
        assert!(render_editor_gutter(true, false, false, true)
            .contains(&format!("{DEBUG_BREAKPOINT_STYLE}▶{RESET}")));
        assert_eq!(
            render_editor_gutter_for_theme(true, false, true, false, SyntaxTheme::Dark),
            format!("  {DEBUG_EXECUTION_DOT_DARK_STYLE}●{RESET}")
        );
        assert_eq!(
            render_editor_gutter_for_theme(true, false, true, false, SyntaxTheme::Light),
            format!("  {DEBUG_EXECUTION_DOT_LIGHT_STYLE}●{RESET}")
        );
        assert_eq!(
            render_editor_gutter_for_theme(true, true, true, true, SyntaxTheme::Light),
            format!("{DEBUG_BREAKPOINT_STYLE}●{RESET} {DEBUG_EXECUTION_DOT_LIGHT_STYLE}●{RESET}")
        );
        assert_eq!(
            visible_width(&render_editor_gutter(true, true, true, true)),
            EDITOR_GUTTER_WIDTH
        );
    }

    #[test]
    fn debugger_places_the_execution_marker_before_the_exact_statement() {
        let line = "915 P=N : GOSUB 700 : GOSUB 700"
            .chars()
            .collect::<Vec<_>>();

        assert_eq!(debug_statement_column(&line, 0, None), Some(4));
        assert_eq!(debug_statement_column(&line, 1, None), Some(10));
        assert_eq!(debug_statement_column(&line, 2, None), Some(22));

        let (visible, marker_col) = debug_source_window(&line, 0, 40, 1, None);
        assert_eq!(marker_col, Some(10));
        let rendered = finish_debug_statement_marker(&visible, false, marker_col.unwrap());
        assert_eq!(rendered, "915 P=N : ▶ GOSUB 700 : GOSUB 700");

        let (visible, marker_col) = debug_source_window(&line, 11, 12, 1, None);
        assert_eq!(marker_col, None);
        assert_eq!(visible.chars().count(), 12);
        assert!(!visible.contains(DEBUG_STATEMENT_PLACEHOLDER));

        let (visible, marker_col) = debug_source_window(&line, 8, 20, 2, None);
        assert_eq!(marker_col, Some(14));
        let rendered = finish_debug_statement_marker(&visible, false, marker_col.unwrap());
        assert_eq!(rendered.chars().nth(14), Some('▶'));
    }

    #[test]
    fn debugger_source_spans_distinguish_repeated_then_and_else_statements() {
        let source = "10 IF X THEN A=1:A=1 ELSE A=1:A=1";
        let line = source.chars().collect::<Vec<_>>();
        let starts = source
            .match_indices("A=1")
            .map(|(start, _)| start)
            .collect::<Vec<_>>();
        assert_eq!(starts.len(), 4);

        for start in &starts {
            let span = *start..*start + "A=1".len();
            assert_eq!(
                debug_statement_column(&line, usize::MAX, Some(&span)),
                Some(source[..*start].chars().count())
            );
        }

        let then_span = starts[0]..starts[0] + "A=1".len();
        let (visible, marker_col) = debug_source_window(&line, 0, 80, usize::MAX, Some(&then_span));
        let rendered = finish_debug_statement_marker(&visible, false, marker_col.unwrap());
        assert_eq!(rendered, "10 IF X THEN ▶ A=1:A=1 ELSE A=1:A=1");

        let else_span = starts[2]..starts[2] + "A=1".len();
        let (visible, marker_col) = debug_source_window(&line, 0, 80, usize::MAX, Some(&else_span));
        let rendered = finish_debug_statement_marker(&visible, false, marker_col.unwrap());
        assert_eq!(rendered, "10 IF X THEN A=1:A=1 ELSE ▶ A=1:A=1");
    }

    #[test]
    fn debugger_source_span_byte_offsets_become_utf8_character_columns() {
        let source = "10 IF 1 THEN PRINT \"é:ELSE\":B=2 ELSE B=2";
        let line = source.chars().collect::<Vec<_>>();
        let start = source.find("B=2").unwrap();
        let span = start..start + "B=2".len();
        let expected_column = source[..start].chars().count();

        assert!(start > expected_column);
        assert_eq!(
            debug_statement_column(&line, usize::MAX, Some(&span)),
            Some(expected_column)
        );
        let (visible, marker_col) = debug_source_window(&line, 0, 80, usize::MAX, Some(&span));
        let rendered = finish_debug_statement_marker(&visible, false, marker_col.unwrap());
        assert_eq!(rendered, "10 IF 1 THEN PRINT \"é:ELSE\":▶ B=2 ELSE B=2");
    }

    #[test]
    fn debugger_invalid_source_spans_safely_fall_back_to_the_statement_index() {
        let source = "10 PRINT \"é\":B=2";
        let line = source.chars().collect::<Vec<_>>();
        let fallback = debug_statement_column(&line, 1, None);
        let command_start = source.find("B=2").unwrap();
        assert_eq!(fallback, Some(source[..command_start].chars().count()));

        let inside_utf8 = source.find('é').unwrap() + 1;
        let invalid_utf8 = inside_utf8..inside_utf8 + 1;
        assert_eq!(
            debug_statement_column(&line, 1, Some(&invalid_utf8)),
            fallback
        );

        let out_of_bounds = source.len()..source.len() + 1;
        assert_eq!(
            debug_statement_column(&line, 1, Some(&out_of_bounds)),
            fallback
        );

        let (start, end) = (8, 3);
        let reversed = start..end;
        assert_eq!(debug_statement_column(&line, 1, Some(&reversed)), fallback);
    }

    #[test]
    fn debugger_reveals_a_spanned_inline_statement_when_horizontally_scrolled() {
        let source = format!("10 IF 1 THEN PRINT \"{}\":TARGET=1", "X".repeat(60));
        let target_start = source.find("TARGET=1").unwrap();
        let target_span = target_start..target_start + "TARGET=1".len();
        let mut editor = BasicEditor::new(std::slice::from_ref(&source));

        let statement_col =
            reveal_debug_statement(&mut editor, 0, usize::MAX, Some(&target_span), 20, true)
                .unwrap();
        assert_eq!(statement_col, source[..target_start].chars().count());
        assert!(editor.left_col > 0);

        let (visible, marker_col) = debug_source_window(
            &editor.lines[0],
            editor.left_col,
            20,
            usize::MAX,
            Some(&target_span),
        );
        let rendered = finish_debug_statement_marker(&visible, false, marker_col.unwrap());
        assert!(rendered.contains("▶ TARGET=1"));
    }

    #[test]
    fn debugger_statement_marker_preserves_ansi_width_and_execution_background() {
        let line = "915 P=N : GOSUB 700".chars().collect::<Vec<_>>();
        let (visible, marker_col) = debug_source_window(&line, 0, 20, 1, None);
        let marker_col = marker_col.unwrap();
        let highlighted = syntax_highlight_raw_with_cases(&visible, true, None);
        let marked = finish_debug_statement_marker(&highlighted, true, marker_col);
        let rendered = apply_debug_execution_line_style(&marked, true, 20);

        assert!(rendered.contains(&format!(
            "{}▶{RESET}",
            debug_execution_arrow_style(current_syntax_theme())
        )));
        assert!(!rendered.contains(DEBUG_STATEMENT_PLACEHOLDER));
        assert_eq!(visible_width(&rendered), 20);
    }

    #[test]
    fn debugger_statement_marker_uses_an_independent_arrow_style_for_each_theme() {
        let rendered = format!("A{DEBUG_STATEMENT_PLACEHOLDER} B");
        let dark = finish_debug_statement_marker_for_theme(&rendered, true, 1, SyntaxTheme::Dark);
        let light = finish_debug_statement_marker_for_theme(&rendered, true, 1, SyntaxTheme::Light);

        assert!(dark.contains(&format!("{DEBUG_EXECUTION_ARROW_DARK_STYLE}▶{RESET}")));
        assert!(light.contains(&format!("{DEBUG_EXECUTION_ARROW_LIGHT_STYLE}▶{RESET}")));
        assert!(!dark.contains(DEBUG_EXECUTION_DOT_DARK_STYLE));
        assert!(!light.contains(DEBUG_EXECUTION_DOT_LIGHT_STYLE));
        assert_eq!(visible_width(&dark), visible_width(&light));
    }

    #[test]
    fn debugger_replaces_only_its_own_statement_placeholder() {
        let line = format!("10 PRINT \"{DEBUG_STATEMENT_PLACEHOLDER}\" : END")
            .chars()
            .collect::<Vec<_>>();
        let (visible, marker_col) = debug_source_window(&line, 0, 80, 1, None);
        let rendered = finish_debug_statement_marker(&visible, false, marker_col.unwrap());

        assert_eq!(rendered.matches('▶').count(), 1);
        assert_eq!(rendered.matches(DEBUG_STATEMENT_PLACEHOLDER).count(), 1);
        assert!(rendered.ends_with("▶ END"));
    }

    #[test]
    fn debugger_execution_background_survives_syntax_resets() {
        let highlighted = format!("{LINE_NUMBER_STYLE}10{RESET} {KEYWORD_STYLE}PRINT{RESET} A");
        let rendered = apply_debug_execution_line_style(&highlighted, true, 20);
        let background = match current_syntax_theme() {
            SyntaxTheme::Dark => DEBUG_CURRENT_LINE_DARK_STYLE,
            SyntaxTheme::Light => DEBUG_CURRENT_LINE_LIGHT_STYLE,
        };

        assert!(rendered.starts_with(background));
        assert!(rendered.contains(&format!("{RESET}{background}")));
        assert!(rendered.ends_with(RESET));
        assert_eq!(visible_width(&rendered), 20);
    }

    #[test]
    fn debugger_string_values_escape_every_terminal_control() {
        use crate::debugger::DebugValue;
        let value = DebugValue::String(String::from("A\"\\\0\t\n\r\x08\x1b\x7f\u{85}Z"));
        let rendered = format_debug_value(&value);

        assert_eq!(rendered, "\"A\"\"\\\\\\0\\t\\n\\r\\x08\\x1B\\x7F\\x85Z\"");
        assert!(!rendered.chars().any(char::is_control));
    }

    #[test]
    fn fullscreen_session_round_trip_preserves_complete_editor_state() {
        let lines = vec!["10 PRINT 1".to_string(), "20 END".to_string()];
        let mut editor = BasicEditor::with_breakpoints(&lines, HashSet::from([20]));
        editor.cursor_line = 1;
        editor.cursor_col = 2;
        editor.top_line = 1;
        editor.left_col = 1;
        editor.page_rows = 7;
        editor.selection_anchor = Some(EditorPosition { line: 0, col: 3 });
        editor.clipboard = String::from("PRINT");
        editor.last_find = String::from("END");
        editor.last_replace = String::from("STOP");
        editor.insert_text(" REM");
        assert!(editor.undo());

        let expected = editor.clone();
        let session = editor.session();
        assert_eq!(session.lines(), lines);
        assert_eq!(session.breakpoints(), &HashSet::from([20]));

        let restored = session.into_editor();
        assert_eq!(restored.cursor_line, expected.cursor_line);
        assert_eq!(restored.cursor_col, expected.cursor_col);
        assert_eq!(restored.top_line, expected.top_line);
        assert_eq!(restored.left_col, expected.left_col);
        assert_eq!(restored.selection_anchor, expected.selection_anchor);
        assert_eq!(restored.clipboard, expected.clipboard);
        assert_eq!(restored.last_find, expected.last_find);
        assert_eq!(restored.last_replace, expected.last_replace);
        assert_eq!(restored.undo_stack, expected.undo_stack);
        assert_eq!(restored.redo_stack, expected.redo_stack);
        assert!(!restored.dirty);
        assert_eq!(restored.breakpoints, HashSet::from([20]));
    }

    #[test]
    fn debugger_layout_hides_inspector_only_on_very_short_terminals() {
        let wide = debug_layout(120, 30, false);
        assert_eq!(wide.panel_placement, DebugPanelPlacement::Right);
        assert_eq!(wide.gutter_width, EDITOR_GUTTER_WIDTH);
        assert_eq!(wide.code_rows, 29);
        assert_eq!(wide.panel_rows, 29);
        assert_eq!(wide.code_region_cols + 1 + wide.panel_cols, 120);
        assert_eq!(wide.panel_x, wide.code_region_cols + 1);

        let normal = debug_layout(100, 30, false);
        assert_eq!(normal.panel_placement, DebugPanelPlacement::Below);
        assert!(normal.code_rows > normal.panel_rows);
        assert!(normal.panel_rows >= 4);
        assert_eq!(normal.code_rows + normal.panel_rows, 29);
        assert_eq!(normal.panel_y, normal.code_rows);

        let short = debug_layout(40, 7, false);
        assert_eq!(short.panel_placement, DebugPanelPlacement::Hidden);
        assert_eq!(short.panel_rows, 0);
        assert_eq!(short.status_row, 6);
        assert_eq!(short.code_rows, 6);
    }

    #[test]
    fn debugger_array_panel_swaps_space_with_the_code_without_hiding_it() {
        let wide = debug_layout(120, 30, false);
        let wide_with_array = debug_layout(120, 30, true);
        assert_eq!(wide_with_array.code_region_cols, wide.panel_cols);
        assert_eq!(wide_with_array.panel_cols, wide.code_region_cols);
        assert_eq!(
            wide_with_array.panel_x,
            wide_with_array.code_region_cols + 1
        );
        assert_eq!(wide_with_array.code_rows, wide.code_rows);

        let narrow = debug_layout(80, 24, false);
        let narrow_with_array = debug_layout(80, 24, true);
        assert_eq!(narrow_with_array.code_rows, narrow.panel_rows);
        assert_eq!(narrow_with_array.panel_rows, narrow.code_rows);
        assert_eq!(narrow_with_array.panel_y, narrow_with_array.code_rows);
        assert_eq!(narrow_with_array.panel_cols, 80);
        assert_eq!(debug_layout(80, 6, true), debug_layout(80, 6, false));
    }

    #[test]
    fn debugger_array_panel_refreshes_the_same_binding_and_rejects_a_namesake() {
        use crate::debugger::{
            DebugArrayPin, DebugEditTarget, DebugPauseAccess, DebugSnapshot, DebugValue,
        };

        #[derive(Default)]
        struct BindingAccess(u64, std::cell::Cell<usize>);

        impl DebugPauseAccess for BindingAccess {
            fn idle(&mut self) -> io::Result<()> {
                Ok(())
            }

            fn set_variable(
                &mut self,
                _: &DebugEditTarget,
                _: DebugValue,
            ) -> Result<DebugSnapshot, String> {
                unreachable!()
            }

            fn pin_array_cell(&self, name: &str, indexes: &[i32]) -> Result<DebugArrayPin, String> {
                let mut pin = DebugArrayPin::test_pin(name, indexes.to_vec());
                pin.binding = self.0;
                Ok(pin)
            }

            fn last_array_write(&self, _: &str) -> Option<Vec<i32>> {
                self.1.set(self.1.get() + 1);
                Some(vec![2, 3])
            }
        }

        let mut snapshot = sample_debug_snapshot();
        let summary = snapshot.arrays.first_mut().unwrap();
        let name = summary.name.clone();
        let mut panel = DebugArrayPanel::default();
        let access = BindingAccess(1, Default::default());
        let layout = debug_layout(120, 30, true);
        panel.open(summary.clone(), &access).unwrap();
        summary.dimensions = vec![2, 3];
        summary.elements = 12;
        assert_eq!(panel.refresh(&snapshot, &access, layout), None);
        assert_eq!(access.1.get(), 0, "opening the array is not a step");
        assert_eq!(panel.view().unwrap().summary().dimensions, [2, 3]);

        // This snapshot reports a breakpoint. Follow still applies when it
        // was reached through a step, and consumes the request only once.
        panel.follow_after_step = true;
        assert_eq!(panel.refresh(&snapshot, &access, layout), None);
        assert_eq!(panel.refresh(&snapshot, &access, layout), None);
        assert_eq!(access.1.get(), 1);
        panel.follow_disabled = true;
        panel.follow_after_step = true;
        assert_eq!(panel.refresh(&snapshot, &access, layout), None);
        assert_eq!(access.1.get(), 1);

        assert_eq!(
            panel.refresh(&snapshot, &BindingAccess(2, Default::default()), layout),
            Some(format!("{name}() is out of scope")),
        );
        assert!(!panel.is_open());
    }

    #[test]
    fn debugger_array_panel_advertises_tab_in_both_focus_states() {
        let snapshot = sample_debug_snapshot();
        let mut inspector = InspectorState::default();
        let status = debug_status(&snapshot, true, &inspector, true, 120);
        assert!(status.contains("Tab Array"));
        assert!(status.contains("F6"));
        inspector.focused = true;
        let status = debug_status(&snapshot, true, &inspector, true, 120);
        assert!(status.contains("ARRAY | Tab Code F6/F7/F8 Step Esc Arrays"));
    }

    #[test]
    fn debugger_status_starts_with_pause_reason_and_only_advertises_visible_inspector() {
        let snapshot = sample_debug_snapshot();
        let mut inspector = InspectorState::default();
        let with_panel = debug_status(&snapshot, true, &inspector, false, 200);
        assert!(with_panel.starts_with("BREAKPOINT | Ln 20 Stmt 2 | CODE | Tab Inspect"));
        assert!(with_panel.contains("Ln 20 Stmt 2"));
        assert!(with_panel.contains("F4 Output"));
        assert!(with_panel.contains("F5 Go F6 Into F7 Over F8 Out"));
        assert!(!with_panel.contains("F10"));
        assert!(!with_panel.contains("F11"));
        assert!(with_panel.contains("Tab Inspect"));
        assert!(!with_panel.contains("Shift+Tab"));

        let without_panel = debug_status(&snapshot, false, &inspector, false, 200);
        assert!(without_panel.starts_with("BREAKPOINT | Ln 20 Stmt 2 | CODE | F2 Break"));
        assert!(!without_panel.contains("Tab Inspect"));
        inspector.focused = true;
        inspector.panel(&snapshot, &DebugPanelChanges::default(), 40, 20);
        let inspecting = debug_status(&snapshot, true, &inspector, false, 200);
        assert!(inspecting.contains("INSPECT | Tab Code Space Collapse ↑↓←→"));
        let compact = debug_status(&snapshot, true, &inspector, false, 80);
        assert!(compact.chars().count() <= 80);
        assert!(compact.contains("Tab Code Space Collapse ↑↓←→"));
        for status in [&inspecting, &compact] {
            assert!(status.contains("F6/F7/F8 Step"));
            assert!(status.contains("Esc"));
            for action in ["F1", "F2", "F4", "F5", "F9", "Enter"] {
                assert!(
                    !status.contains(action),
                    "{action} was advertised in {status}"
                );
            }
        }
        for width in [60, 40, 30, 12] {
            let status = debug_status(&snapshot, true, &inspector, false, width);
            assert!(status.chars().count() <= width, "{width}: {status}");
            assert!(status.contains("Tab Code"));
            assert!(status.ends_with("Esc"));
        }
        assert!(debug_status_message(&snapshot, "Breakpoint set at 10")
            .starts_with("BREAKPOINT | Ln 20 Stmt 2 |"));
    }

    #[test]
    fn debugger_location_shows_the_label_alongside_its_numeric_line() {
        let mut snapshot = sample_debug_snapshot();
        snapshot.location.line = 100;
        snapshot.location.statement = 0;
        snapshot.location.source = "100 MiEtiqueta:".to_string();
        assert_eq!(
            debug_location_status(&snapshot),
            "Ln 100 (MiEtiqueta) Stmt 1"
        );
        for source in [
            "100 MiEtiqueta: ' comentario",
            "100 MiEtiqueta:'GOTO Missing",
        ] {
            snapshot.location.source = source.to_string();
            assert_eq!(
                debug_location_status(&snapshot),
                "Ln 100 (MiEtiqueta) Stmt 1"
            );
        }
        snapshot.location.source = "100 PRINT 1".to_string();
        assert_eq!(debug_location_status(&snapshot), "Ln 100 Stmt 1");
        snapshot.location.source_path = Some(Path::new("libs").join("timing.bas"));
        assert_eq!(
            debug_location_status(&snapshot),
            "timing.bas | Ln 100 Stmt 1"
        );
    }

    #[test]
    fn debugger_status_omits_view_and_selection_fields() {
        let snapshot = sample_debug_snapshot();
        let mut inspector = InspectorState::default();
        for width in [80, 100, 120, 200] {
            let status = debug_status(&snapshot, true, &inspector, false, width);
            assert!(status.chars().count() <= width, "{width}: {status}");
            for text in ["Ln 20 Stmt 2", "Tab Inspect", "F3", "F9", "Esc"] {
                assert!(status.contains(text), "Missing {text}: {status}");
            }
            for has_inspector in [true, false] {
                let status = debug_status(&snapshot, has_inspector, &inspector, false, width);
                assert!(!status.contains("View"), "{status}");
                assert!(!status.contains("Sel"), "{status}");
            }
        }
        inspector.focused = true;
        let status = debug_status(&snapshot, true, &inspector, false, 120);
        for text in ["View", "Sel", "F3", "F9"] {
            assert!(
                !status.contains(text),
                "CODE control leaked into INSPECT: {status}"
            );
        }
        let message = debug_status_message(&snapshot, "Next statement set");
        assert!(message.contains("Ln 20 Stmt 2"));
        assert!(!message.contains("View"));
        assert!(!message.contains("Sel"));
    }

    #[test]
    fn debugger_selection_underline_survives_syntax_resets_without_leaking() {
        let source = format!("A{RESET}BC{KEYWORD_STYLE}DE{RESET}FGH");
        let ranges = [1..3, 5..7];
        let rendered = apply_debug_selection_style(&source, &ranges, true);
        assert_eq!(visible_width(&source), visible_width(&rendered));
        assert_eq!(apply_debug_selection_style(&source, &ranges, false), source);
        let mut chars = rendered.chars().peekable();
        let mut underlined = false;
        let mut marked = String::new();
        let mut plain = String::new();
        while let Some(ch) = chars.next() {
            if ch == '\x1b' && chars.peek() == Some(&'[') {
                chars.next();
                let mut sgr = String::new();
                for code in chars.by_ref() {
                    sgr.push(code);
                    if ('@'..='~').contains(&code) {
                        break;
                    }
                }
                match sgr.as_str() {
                    "4m" => underlined = true,
                    "0m" | "24m" => underlined = false,
                    _ => {}
                }
            } else {
                plain.push(ch);
                if underlined {
                    marked.push(ch);
                }
            }
        }
        assert_eq!(plain, "ABCDEFGH");
        assert_eq!(marked, "BCFG");
        assert!(!underlined);
    }

    #[test]
    fn debugger_selected_statement_is_revealed_without_changing_breakpoints() {
        use crate::debugger::DebugStatementTarget;
        let source = format!("10 A$=\"{}\":B=2:C=3", "ñ".repeat(100));
        let start = source.find("B=2").unwrap();
        let mut navigation = DebugCodeSelection::new(&[DebugStatementTarget {
            line: 10,
            source_span: start..start + 3,
        }]);
        navigation.sync_line(Some(10), None);
        let mut editor = BasicEditor::with_breakpoints(&[source.clone()], HashSet::from([10]));
        reveal_debug_selection(&mut editor, &navigation, 25);
        assert_eq!(editor.cursor_col, source[..start].chars().count());
        assert!(editor.left_col <= editor.cursor_col);
        assert!(editor.cursor_col + 2 <= editor.left_col + 25);
        assert_eq!(editor.breakpoints, HashSet::from([10]));
    }

    #[test]
    fn debugger_status_advertises_scrolling_when_no_visible_entry_has_an_action() {
        let mut inspector = InspectorState::default();
        inspector.focused = true;
        let status = debug_status(&sample_debug_snapshot(), true, &inspector, false, 80);
        assert!(status.contains("PgUp/PgDn Scroll"));
        assert!(status.chars().count() <= 80);
        assert!(!status.contains("Enter"));
        assert!(!status.contains("Space"));
        assert!(status.contains("Esc Abort"));
        assert!(!status.contains("F4"));
        assert!(!status.contains("F5"));
        assert!(style_editor_status_keys(&status).contains(&format!(
            "{STATUS_KEY_STYLE}PgUp/PgDn{STATUS_KEY_END_STYLE} Scroll"
        )));
    }

    #[test]
    fn debugger_keeps_alternate_screen_for_steps_and_restart() {
        use crate::debugger::DebugAction;

        assert!(!debug_action_keeps_alternate_screen(DebugAction::Continue));
        assert!(debug_action_keeps_alternate_screen(DebugAction::StepInto));
        assert!(debug_action_keeps_alternate_screen(DebugAction::StepOver));
        assert!(debug_action_keeps_alternate_screen(DebugAction::StepOut));
        assert!(debug_action_keeps_alternate_screen(DebugAction::Restart));
        assert!(!debug_action_keeps_alternate_screen(DebugAction::Abort));
    }

    #[test]
    fn debugger_inspector_can_step_and_abort_but_cannot_continue_restart_or_show_output() {
        use crate::debugger::DebugAction;
        for code in [KeyCode::F(1), KeyCode::F(5), KeyCode::F(9)] {
            for modifiers in [
                KeyModifiers::NONE,
                KeyModifiers::SHIFT,
                KeyModifiers::CONTROL,
            ] {
                assert_eq!(
                    debug_action_for_panel(code, modifiers, true),
                    None,
                    "{code:?}"
                );
                assert_eq!(
                    debug_action_for_panel(code, modifiers, false),
                    debug_action_for_key(code, modifiers),
                );
            }
        }
        for (key, action) in [
            (6, DebugAction::StepInto),
            (7, DebugAction::StepOver),
            (8, DebugAction::StepOut),
        ] {
            assert_eq!(
                debug_action_for_panel(KeyCode::F(key), KeyModifiers::NONE, true),
                Some(action)
            );
        }
        for (code, modifiers) in [
            (KeyCode::Esc, KeyModifiers::NONE),
            (KeyCode::Char('c'), KeyModifiers::CONTROL),
            (
                KeyCode::Char('C'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
        ] {
            for focused in [false, true] {
                assert_eq!(
                    debug_action_for_panel(code, modifiers, focused),
                    Some(DebugAction::Abort)
                );
            }
        }
        assert!(!debug_toggles_output(
            KeyCode::F(4),
            KeyModifiers::NONE,
            true,
            false
        ));
        assert!(debug_toggles_output(
            KeyCode::F(4),
            KeyModifiers::NONE,
            false,
            false
        ));
        assert!(debug_toggles_output(
            KeyCode::F(4),
            KeyModifiers::NONE,
            false,
            true
        ));
        assert!(!debug_toggles_output(
            KeyCode::F(4),
            KeyModifiers::CONTROL,
            false,
            false
        ));
    }

    #[test]
    fn debugger_output_keys_cannot_resume_or_edit_the_program() {
        assert_eq!(
            debug_output_key(KeyCode::Esc, KeyModifiers::NONE),
            DebugOutputKey::Return
        );
        for code in [KeyCode::Char('c'), KeyCode::Char('C')] {
            assert_eq!(
                debug_output_key(code, KeyModifiers::CONTROL),
                DebugOutputKey::Abort
            );
        }
        for code in [
            KeyCode::F(1),
            KeyCode::F(2),
            KeyCode::F(5),
            KeyCode::F(6),
            KeyCode::F(7),
            KeyCode::F(8),
            KeyCode::Char('x'),
            KeyCode::Char(' '),
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::Up,
        ] {
            assert_eq!(
                debug_output_key(code, KeyModifiers::NONE),
                DebugOutputKey::Ignore,
                "{code:?}"
            );
        }
    }

    #[test]
    fn debugger_view_keys_consume_releases_and_identifiable_repeats() {
        let mut keys = DebugViewKeys::default();
        for code in [
            KeyCode::F(3),
            KeyCode::F(4),
            KeyCode::F(9),
            KeyCode::Esc,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Enter,
            KeyCode::Char(' '),
        ] {
            let key = |kind| KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind);
            assert!(keys.accepts(key(KeyEventKind::Press)));
            assert!(!keys.accepts(key(KeyEventKind::Repeat)));
            assert_eq!(keys.accepts(key(KeyEventKind::Press)), !cfg!(windows));
            assert!(!keys.accepts(key(KeyEventKind::Release)));
            assert!(keys.accepts(key(KeyEventKind::Press)));
            assert!(!keys.accepts(key(KeyEventKind::Release)));
        }
        // Existing held-key stepping/navigation is unaffected.
        assert!(keys.accepts(KeyEvent::new_with_kind(
            KeyCode::F(6),
            KeyModifiers::NONE,
            KeyEventKind::Repeat
        )));
    }

    #[test]
    fn debugger_paste_capability_is_optional_and_restored_after_editing() {
        let mut guard = DebugEditPasteGuard::default();
        let mut operations = Vec::new();
        for enabled in [true, true, false, false, true, false] {
            guard
                .set_enabled_with(enabled, |enabled| {
                    operations.push(enabled);
                    Ok(())
                })
                .unwrap();
        }
        assert_eq!(operations, [true, false, true, false]);
        let mut attempts = 0;
        for enabled in [true, true, false, true, false] {
            guard
                .set_enabled_with(enabled, |_| {
                    attempts += 1;
                    Err(io::ErrorKind::Unsupported.into())
                })
                .unwrap();
        }
        assert_eq!(attempts, 1);
        assert!(!guard.enabled);
        assert!(guard.unsupported);
    }

    #[test]
    fn debugger_inline_text_accepts_space_repeats_but_not_repeated_confirmation() {
        let mut keys = DebugViewKeys::default();
        let key = |code, kind| KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind);
        assert!(keys.accepts_with_edit(key(KeyCode::Char(' '), KeyEventKind::Press), true));
        assert!(keys.accepts_with_edit(key(KeyCode::Char(' '), KeyEventKind::Repeat), true));
        assert!(!keys.accepts_with_edit(key(KeyCode::Char(' '), KeyEventKind::Release), true));
        assert!(!keys.accepts_with_edit(key(KeyCode::Char(' '), KeyEventKind::Repeat), false));
        assert!(keys.accepts_with_edit(key(KeyCode::Enter, KeyEventKind::Press), false));
        assert!(!keys.accepts_with_edit(key(KeyCode::Enter, KeyEventKind::Repeat), true));
        assert!(!keys.accepts_with_edit(key(KeyCode::Enter, KeyEventKind::Release), true));
        assert!(keys.accepts_with_edit(key(KeyCode::Enter, KeyEventKind::Press), true));
    }

    #[test]
    fn debugger_output_view_switches_screens_without_releasing_input() {
        use crate::debugger::DebugAction;
        use DebugTerminalOperation::*;

        let (terminal, operations) = DebugTerminalSession::recording();
        let guard = terminal.enter_pause().unwrap();
        // Keep the runtime-only API's existing pause protection.
        assert!(terminal.reveal_runtime_console().is_err());
        guard.set_output_visible(true).unwrap();
        guard.set_output_visible(true).unwrap();
        assert!(!terminal.inner.alternate_screen.get());
        assert!(terminal.inner.debugger_raw_mode.get());
        guard.set_output_visible(false).unwrap();
        guard.set_output_visible(false).unwrap();
        assert!(terminal.inner.alternate_screen.get());
        assert!(terminal.inner.debugger_raw_mode.get());
        guard.finish(DebugAction::StepInto).unwrap();
        assert!(terminal.inner.alternate_screen.get());
        assert!(!terminal.inner.debugger_raw_mode.get());
        assert_eq!(
            operations.borrow().as_slice(),
            [
                EnableRawMode,
                EnterAlternateScreen,
                ShowCursor,
                LeaveAlternateScreen,
                EnterAlternateScreen,
                ShowCursor,
                DisableRawMode,
            ]
        );
    }

    #[test]
    fn debugger_output_view_abort_does_not_reopen_the_debugger_screen() {
        use crate::debugger::DebugAction;
        use DebugTerminalOperation::*;

        let (terminal, operations) = DebugTerminalSession::recording();
        let guard = terminal.enter_pause().unwrap();
        guard.set_output_visible(true).unwrap();
        guard.finish(DebugAction::Abort).unwrap();
        assert!(terminal.primary_screen_restored_for_test());
        assert_eq!(
            operations.borrow().as_slice(),
            [
                EnableRawMode,
                EnterAlternateScreen,
                ShowCursor,
                LeaveAlternateScreen,
                ShowCursor,
                DisableRawMode,
            ]
        );
    }

    #[test]
    fn debugger_output_view_restores_terminal_on_error() {
        use DebugTerminalOperation::*;

        let (terminal, operations) = DebugTerminalSession::recording();
        let failed_inspection = || -> io::Result<()> {
            let guard = terminal.enter_pause()?;
            guard.set_output_visible(true)?;
            Err(io::Error::new(io::ErrorKind::Other, "input failed"))
        };
        assert!(failed_inspection().is_err());
        assert!(terminal.primary_screen_restored_for_test());
        assert_eq!(
            operations.borrow().as_slice(),
            [
                EnableRawMode,
                EnterAlternateScreen,
                ShowCursor,
                LeaveAlternateScreen,
                DisableRawMode,
            ]
        );
    }

    #[test]
    fn debugger_output_view_preserves_all_resume_actions() {
        use crate::debugger::DebugAction;

        for action in [
            DebugAction::StepInto,
            DebugAction::StepOver,
            DebugAction::StepOut,
            DebugAction::Continue,
        ] {
            let (terminal, _) = DebugTerminalSession::recording();
            let guard = terminal.enter_pause().unwrap();
            guard.set_output_visible(true).unwrap();
            guard.set_output_visible(false).unwrap();
            guard.finish(action).unwrap();
            assert_eq!(
                terminal.inner.alternate_screen.get(),
                debug_action_keeps_alternate_screen(action)
            );
            assert!(!terminal.inner.debugger_raw_mode.get());
        }
    }

    #[test]
    fn debugger_terminal_retains_silent_steps_and_reveals_runtime_io_once() {
        use crate::debugger::DebugAction;
        use DebugTerminalOperation::*;

        let (terminal, operations) = DebugTerminalSession::recording();

        terminal
            .enter_pause()
            .unwrap()
            .finish(DebugAction::StepInto)
            .unwrap();
        terminal
            .enter_pause()
            .unwrap()
            .finish(DebugAction::StepOver)
            .unwrap();
        assert!(terminal.reveal_runtime_console().unwrap());
        assert!(!terminal.reveal_runtime_console().unwrap());
        terminal
            .enter_pause()
            .unwrap()
            .finish(DebugAction::Continue)
            .unwrap();

        assert_eq!(
            operations.borrow().as_slice(),
            [
                EnableRawMode,
                EnterAlternateScreen,
                ShowCursor,
                DisableRawMode,
                EnableRawMode,
                ShowCursor,
                DisableRawMode,
                ShowCursor,
                LeaveAlternateScreen,
                EnableRawMode,
                EnterAlternateScreen,
                ShowCursor,
                LeaveAlternateScreen,
                DisableRawMode,
            ]
        );
    }

    #[test]
    fn debugger_terminal_guard_restores_primary_screen_on_early_exit() {
        use DebugTerminalOperation::*;

        let (terminal, operations) = DebugTerminalSession::recording();
        let guard = terminal.enter_pause().unwrap();
        drop(guard);

        assert_eq!(
            operations.borrow().as_slice(),
            [
                EnableRawMode,
                EnterAlternateScreen,
                ShowCursor,
                LeaveAlternateScreen,
                DisableRawMode,
            ]
        );
        assert!(!terminal.inner.alternate_screen.get());
        assert!(!terminal.inner.debugger_raw_mode.get());
    }

    #[test]
    fn debugger_terminal_session_restores_an_idle_alternate_screen_on_drop() {
        use crate::debugger::DebugAction;
        use DebugTerminalOperation::*;

        let (terminal, operations) = DebugTerminalSession::recording();
        terminal
            .enter_pause()
            .unwrap()
            .finish(DebugAction::StepOut)
            .unwrap();
        assert!(terminal.inner.alternate_screen.get());
        assert!(!terminal.inner.debugger_raw_mode.get());

        drop(terminal);
        assert_eq!(
            operations.borrow().as_slice(),
            [
                EnableRawMode,
                EnterAlternateScreen,
                ShowCursor,
                DisableRawMode,
                ShowCursor,
                LeaveAlternateScreen,
            ]
        );
    }

    #[test]
    fn debugger_horizontal_scroll_is_read_only_and_bounded() {
        let lines = vec![format!("10 PRINT {}", "X".repeat(80))];
        let mut editor = BasicEditor::new(&lines);
        let original = editor.lines_as_strings();

        let view_line_len = editor.current_line_len();
        editor.scroll_debug_right(20, view_line_len);
        assert_eq!(editor.left_col, 4);
        editor.scroll_debug_left();
        assert_eq!(editor.left_col, 0);
        assert_eq!(editor.lines_as_strings(), original);
        assert!(!editor.dirty);
        assert!(editor.undo_stack.is_empty());
    }

    #[test]
    fn debugger_horizontal_scroll_accounts_for_the_inline_marker_width() {
        let lines = vec![format!("10 A=1 : PRINT \"{}\"", "X".repeat(80))];
        let mut editor = BasicEditor::new(&lines);
        let display_len = editor.current_line_len() + 2;
        for _ in 0..100 {
            editor.scroll_debug_right(20, display_len);
        }
        assert_eq!(editor.left_col, display_len - 20);

        let (visible, marker_col) =
            debug_source_window(&editor.lines[0], editor.left_col, 20, 1, None);
        assert_eq!(marker_col, None);
        assert_eq!(visible.chars().count(), 20);
        assert!(visible.ends_with('"'));
    }

    #[test]
    fn debugger_panel_adapts_and_contains_all_snapshot_categories() {
        let snapshot = sample_debug_snapshot();
        let wide = debug_panel_lines(&snapshot, 120);
        assert!(wide.iter().all(|line| line.chars().count() == 120));
        let wide_text = wide.join("\n");
        for expected in [
            "VARIABLES",
            "I = 4",
            "NAME$ = \"SHIP\"",
            "P(7,3) = 19",
            "ARRAYS",
            "P -> A(20,10)",
            "STACK",
            "SUB DRAW @20",
            "MOUSE @900",
            "ERR=5 ERL=120",
            "TIMERS",
            "#1 EVERY -> 500 active 250/1000ms",
            "DATA",
            "Ln 100 Item 3: \"READY\"",
        ] {
            assert!(
                wide_text.contains(expected),
                "missing {expected:?}: {wide_text}"
            );
        }

        let narrow = debug_panel_lines(&snapshot, 42);
        assert!(narrow.iter().all(|line| line.chars().count() == 42));
        assert!(narrow.len() > wide.len());
        let narrow_text = narrow.join("\n");
        assert!(narrow_text.contains("VARIABLES"));
        assert!(narrow_text.contains("DATA"));
        assert!(!narrow_text.contains("LOCATION"));
        assert!(!narrow_text.contains("PRINT I"));
    }

    #[test]
    fn debugger_edits_extend_highlights_and_become_the_next_pause_baseline() {
        use crate::debugger::DebugValue;
        let before = sample_debug_snapshot();
        let mut after = before.clone();
        after.variables[0].value = DebugValue::Number(42.0);
        after.array_elements[0].value = DebugValue::Number(99.0);
        let mut changes = DebugPanelChanges::default();
        changes.variables.insert("NAME$".into());
        changes.state = true;
        record_debug_edit_changes(&mut changes, &before, &after);
        assert_eq!(
            changes.variables,
            HashSet::from(["I".into(), "NAME$".into(), "P(7,3)".into()])
        );
        assert!(changes.state);
        assert!(!changes.data);
        let mut history = DebugInspectionHistory::default();
        history.remember(&after);
        assert_eq!(history.changes(&after), DebugPanelChanges::default());

        let mut unchanged = DebugPanelChanges::default();
        record_debug_edit_changes(&mut unchanged, &after, &after);
        assert_eq!(unchanged, DebugPanelChanges::default());
    }

    #[test]
    fn debugger_inline_edit_status_only_offers_edit_actions_even_when_hidden() {
        let snapshot = sample_debug_snapshot();
        let changes = DebugPanelChanges::default();
        let mut inspector = InspectorState::default();
        inspector.focused = true;
        inspector.set_editable(true);
        for _ in 0..10 {
            if inspector.begin_edit(&snapshot, &changes, 42, 30) {
                break;
            }
            inspector.handle_key(KeyCode::Down, &snapshot, &changes, 42, 30);
        }
        assert!(inspector.is_editing());
        for width in [12, 40, 80, 120] {
            let status = debug_status(&snapshot, true, &inspector, false, width);
            assert!(status.contains("Enter"));
            assert!(status.contains("Esc"));
            assert!(!status.contains("Tab"));
            assert!(!status.contains("Abort"));
            assert!(!status.contains("F6"));
            assert!(status.chars().count() <= width);
            let hidden = debug_status(&snapshot, false, &inspector, false, width);
            assert!(hidden.contains("Resize"));
            assert!(hidden.contains("Esc"));
            assert!(!hidden.contains("Enter"));
        }
        inspector.edit_failed("Invalid number".into());
        let status = debug_status(&snapshot, true, &inspector, false, 120);
        assert!(status.contains("Invalid number"));
        assert!(status.contains("Esc Cancel"));
        inspector.handle_edit_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!inspector.is_editing());
        assert!(debug_status(&snapshot, true, &inspector, false, 200).contains("Esc Abort"));
    }

    #[test]
    fn debugger_data_marks_visible_changes_and_distinguishes_empty_from_end() {
        use crate::debugger::{DebugDataSnapshot, DebugValue};

        let snapshot = sample_debug_snapshot();
        let mut history = DebugInspectionHistory::default();
        history.remember(&snapshot);

        assert!(!history.changes(&snapshot).data);

        let mut changed_at_same_position = snapshot.clone();
        changed_at_same_position.data = DebugDataSnapshot::Next {
            position: 4,
            line: 999,
            line_item: 99,
            value: DebugValue::Number(123.0),
        };
        assert!(
            history.changes(&changed_at_same_position).data,
            "a change in any displayed DATA field must be highlighted"
        );

        let mut duplicate_value_at_next_position = snapshot.clone();
        duplicate_value_at_next_position.data = DebugDataSnapshot::Next {
            position: 5,
            line: 100,
            line_item: 4,
            value: DebugValue::String(String::from("READY")),
        };
        assert!(
            history.changes(&duplicate_value_at_next_position).data,
            "advancing over duplicate DATA values must still be highlighted"
        );

        let mut nan = snapshot.clone();
        nan.data = DebugDataSnapshot::Next {
            position: 4,
            line: 100,
            line_item: 3,
            value: DebugValue::Number(f64::NAN),
        };
        history.remember(&nan);
        assert!(
            !history.changes(&nan).data,
            "an unchanged displayed NaN must not flash on every pause"
        );

        let mut negative_zero = nan.clone();
        negative_zero.data = DebugDataSnapshot::Next {
            position: 4,
            line: 100,
            line_item: 3,
            value: DebugValue::Number(-0.0),
        };
        history.remember(&negative_zero);
        let mut positive_zero = negative_zero.clone();
        positive_zero.data = DebugDataSnapshot::Next {
            position: 4,
            line: 100,
            line_item: 3,
            value: DebugValue::Number(0.0),
        };
        assert!(
            history.changes(&positive_zero).data,
            "values displayed as -0 and 0 must be distinguished"
        );

        let mut exhausted = snapshot.clone();
        exhausted.data = DebugDataSnapshot::Exhausted {
            position: 5,
            total: 5,
        };
        let changes = history.changes(&exhausted);
        assert!(changes.data);
        let exhausted_text = debug_panel_lines_with_changes(&exhausted, &changes, 120).join("\n");
        assert!(exhausted_text.contains("* (end)"));

        let mut empty = snapshot;
        empty.data = DebugDataSnapshot::Empty;
        let empty_text = debug_panel_lines(&empty, 120).join("\n");
        assert!(empty_text.contains("DATA"));
        assert!(empty_text.contains("  (none)"));
    }

    #[test]
    fn debugger_panel_styles_semantic_headings_without_leaking_into_values() {
        let snapshot = sample_debug_snapshot();
        let panel =
            InspectorState::default().panel(&snapshot, &DebugPanelChanges::default(), 120, 30);
        let lines = panel.render_lines(true, SyntaxTheme::Dark);
        assert!(lines.iter().all(|line| visible_width(line) == 120));
        assert_eq!(
            lines.join("\n").matches(DEBUG_PANEL_HEADER_STYLE).count(),
            7
        );
        for line in lines {
            for cell in line.split(" | ") {
                if cell.contains("I = 4") || cell.contains("NAME$ =") {
                    assert!(!cell.contains(DEBUG_PANEL_HEADER_STYLE));
                }
                if cell.contains(DEBUG_PANEL_HEADER_STYLE) {
                    assert!(cell.ends_with(RESET) || cell.trim_end().ends_with(RESET));
                }
            }
        }
    }

    #[test]
    fn debugger_panel_colors_changed_cells_in_each_column_and_keeps_plain_fallback() {
        fn strip_ansi(text: &str) -> String {
            let mut chars = text.chars();
            let mut plain = String::new();
            while let Some(ch) = chars.next() {
                if ch == '\x1b' {
                    for code in chars.by_ref() {
                        if code == 'm' {
                            break;
                        }
                    }
                } else {
                    plain.push(ch);
                }
            }
            plain
        }
        let snapshot = sample_debug_snapshot();
        let changes = DebugPanelChanges {
            variables: HashSet::from([String::from("I")]),
            state: true,
            timers: HashSet::from([1]),
            ..DebugPanelChanges::default()
        };
        for width in [1, 42, 60, 120] {
            let panel = InspectorState::default().panel(&snapshot, &changes, width, 30);
            let plain = panel.render_lines(false, SyntaxTheme::Dark);
            assert!(!plain.join("\n").contains('\x1b'));
            for theme in [SyntaxTheme::Dark, SyntaxTheme::Light] {
                let styled = panel.render_lines(true, theme);
                assert!(styled.iter().all(|line| visible_width(line) == width));
                assert_eq!(
                    styled
                        .join("\n")
                        .matches(debug_panel_changed_style(theme))
                        .count(),
                    3,
                );
                for (rendered, plain) in styled.iter().zip(&plain) {
                    assert_eq!(strip_ansi(rendered), *plain);
                    if width == 120 && rendered.contains("* I = 4") {
                        let first_gap = rendered.find(" | ").unwrap();
                        assert!(rendered[..first_gap].contains(debug_panel_changed_style(theme)));
                        assert!(!rendered[first_gap..].contains(debug_panel_changed_style(theme)));
                    }
                }
            }
        }
    }

    #[test]
    fn debugger_panel_change_style_ignores_separator_text_inside_values() {
        use crate::debugger::{DebugValue, DebugVariable};
        let mut snapshot = sample_debug_snapshot();
        snapshot.variables = vec![DebugVariable {
            name: String::from("NAME$"),
            value: DebugValue::String(String::from("LEFT | RIGHT")),
        }];
        snapshot.array_elements.clear();
        let changes = DebugPanelChanges {
            variables: HashSet::from([String::from("NAME$")]),
            ..DebugPanelChanges::default()
        };
        let lines = InspectorState::default()
            .panel(&snapshot, &changes, 120, 30)
            .render_lines(true, SyntaxTheme::Dark);
        let styled = lines.iter().find(|line| line.contains("* NAME$")).unwrap();
        assert!(styled.contains("* NAME$ = \"LEFT | RIGHT\""));
        assert_eq!(styled.matches(DEBUG_PANEL_CHANGED_DARK_STYLE).count(), 1);
        assert_eq!(visible_width(styled), 120);
    }

    #[test]
    fn debugger_inspector_marks_net_changes_since_the_previous_pause() {
        use crate::debugger::{DebugValue, DebugVariable};

        let snapshot = sample_debug_snapshot();
        let mut history = DebugInspectionHistory::default();
        assert_eq!(history.changes(&snapshot), DebugPanelChanges::default());
        history.remember(&snapshot);

        let mut countdown_only = snapshot.clone();
        countdown_only.timers[0].remaining = Duration::from_millis(10);
        assert_eq!(
            history.changes(&countdown_only),
            DebugPanelChanges::default(),
            "the natural timer countdown must not flash on every pause"
        );

        let mut changed = countdown_only;
        changed.variables[0].value = DebugValue::Number(5.0);
        changed.variables.push(DebugVariable {
            name: String::from("NEW$"),
            value: DebugValue::String(String::from("VISIBLE")),
        });
        changed.array_elements[0] = DebugVariable {
            name: String::from("P(12,3)"),
            value: DebugValue::Number(8.0),
        };
        changed.arrays[0].elements += 1;
        changed.err = 6;
        changed.timers[0].active = false;
        changed.data = crate::debugger::DebugDataSnapshot::Next {
            position: 5,
            line: 100,
            line_item: 4,
            value: DebugValue::Number(9.0),
        };

        let changes = history.changes(&changed);
        assert_eq!(
            changes.variables,
            HashSet::from([
                String::from("I"),
                String::from("NEW$"),
                String::from("P(12,3)"),
            ])
        );
        assert_eq!(changes.arrays, HashSet::from([String::from("P")]));
        assert!(changes.state);
        assert_eq!(changes.timers, HashSet::from([1]));
        assert!(changes.data);

        for width in [42, 120] {
            let lines = debug_panel_lines_with_changes(&changed, &changes, width);
            assert!(lines.iter().all(|line| line.chars().count() == width));
            let text = lines.join("\n");
            for expected in [
                "* I = 5",
                "* NEW$ = \"VISIBLE\"",
                "* P(12,3) = 8",
                "* P -> A",
                "* ERR=6",
                "* #1",
                "* Ln 100 Item 4: 9",
            ] {
                assert!(text.contains(expected), "missing {expected:?}: {text}");
            }
            assert!(text.contains("  NAME$ = \"SHIP\""));
        }
    }
}
