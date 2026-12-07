//! Minimal `wasm32-unknown-unknown` facade.
//!
//! The module deliberately uses a small C ABI instead of `wasm-bindgen`: a web
//! caller can instantiate the `.wasm` directly, write UTF-8 FEN/variant bytes
//! into memory with `angora_alloc`, and read the JSON result with
//! `angora_result_len`. The JS wrapper in `web/angora.js` does that plumbing.
//!
//! Search is synchronous and single-threaded. WASM has no ambient clock in this
//! build, so the facade exposes depth-limited search only; node and time limits
//! remain a native/UCI concern.

use std::cell::RefCell;

use crate::board::Position;
use crate::rules;
use crate::search::{self, Limits};
use crate::uci::move_text;

thread_local! {
    static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn store_result(text: String) -> *const u8 {
    RESULT.with(|slot| {
        let mut bytes = slot.borrow_mut();
        bytes.clear();
        bytes.extend_from_slice(text.as_bytes());
        bytes.as_ptr()
    })
}

fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn pv_json(pos: &Position, v: &crate::variant::Variant, pv: &[crate::board::Move]) -> String {
    let mut out = String::from("[");
    let mut pv_pos = pos.clone();
    for (i, &mv) in pv.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&json_string(&move_text(&pv_pos, v, mv)));
        pv_pos.make(mv, v);
    }
    out.push(']');
    out
}

fn search_json(fen: &str, variant: &str, depth: u32) -> Result<String, String> {
    let variant = if variant.is_empty() {
        "orthodox"
    } else {
        variant
    };
    let rules = rules::find(variant)
        .ok_or_else(|| format!("unknown variant {variant:?} (try `angora variants`)"))?;
    let mut pos = rules.position(fen)?;
    let v = rules.variant();
    let result = search::search(&mut pos, rules.as_ref(), Limits::depth(depth.max(1)));
    let best = result
        .best
        .map(|mv| json_string(&move_text(&pos, v, mv)))
        .unwrap_or_else(|| "null".to_string());
    Ok(format!(
        "{{\"best\":{best},\"score\":{},\"depth\":{},\"nodes\":{},\"pv\":{}}}",
        result.score,
        result.depth,
        result.nodes,
        pv_json(&pos, v, &result.pv)
    ))
}

/// Allocate `len` zeroed bytes for a caller to fill with UTF-8 input.
#[no_mangle]
pub extern "C" fn angora_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    let bytes = vec![0u8; len].into_boxed_slice();
    Box::into_raw(bytes) as *mut u8
}

/// Release a buffer returned by [`angora_alloc`].
///
/// # Safety
/// `ptr` must come from `angora_alloc`, and `len` must match the allocation.
#[no_mangle]
pub unsafe extern "C" fn angora_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)));
    }
}

/// Search `fen` under `variant` and return a pointer to a UTF-8 JSON result.
///
/// The caller must read `angora_result_len()` bytes immediately; a following
/// search reuses the same result buffer.
///
/// # Safety
/// The input ranges must remain valid for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn angora_search(
    fen_ptr: *const u8,
    fen_len: usize,
    variant_ptr: *const u8,
    variant_len: usize,
    depth: u32,
) -> *const u8 {
    let result = read_str(fen_ptr, fen_len).and_then(|fen| {
        read_str(variant_ptr, variant_len).and_then(|variant| search_json(fen, variant, depth))
    });
    let text = result.unwrap_or_else(|message| format!("{{\"error\":{}}}", json_string(&message)));
    store_result(text)
}

/// Length in bytes of the current result returned by [`angora_search`].
#[no_mangle]
pub extern "C" fn angora_result_len() -> usize {
    RESULT.with(|slot| slot.borrow().len())
}

/// Release the retained result buffer when a page is done with the engine.
#[no_mangle]
pub extern "C" fn angora_clear() {
    RESULT.with(|slot| slot.borrow_mut().clear());
}

unsafe fn read_str<'a>(ptr: *const u8, len: usize) -> Result<&'a str, String> {
    if len == 0 {
        return Ok("");
    }
    if ptr.is_null() {
        return Err("null input pointer".to_string());
    }
    std::str::from_utf8(std::slice::from_raw_parts(ptr, len))
        .map_err(|e| format!("input is not UTF-8: {e}"))
}
