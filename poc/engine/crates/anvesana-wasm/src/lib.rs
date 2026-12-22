//! Browser WASM ABI for the shared Anvesana engine (topology TA).
//!
//! One `wasm32-unknown-unknown` module, one linear memory, and a tiny JSON
//! message ABI. All filesystem access is through `anvesana-vfs`; the module
//! imports no host filesystem, process, network, or storage functions.
//!
//! The JS glue allocates an input buffer with `anv_alloc`, writes UTF-8 JSON,
//! calls `anv_dispatch`, then reads the response from `anv_output_ptr/len`.

use anvesana_engine::contract::{Mode, Session};
use anvesana_engine::runtime::Limits;
use serde_json::Value;
use std::collections::BTreeMap;

static mut SESSION: Option<Session> = None;
static mut OUTPUT: Vec<u8> = Vec::new();
static mut STATE: u32 = 0;

fn session() -> &'static mut Session {
    unsafe {
        if SESSION.is_none() {
            SESSION = Some(Session::new(Mode::Workspace, Limits::default(), BTreeMap::new()));
            STATE = 1;
        }
        SESSION.as_mut().unwrap()
    }
}

/// Artifact/ABI version reported to the harness.
#[no_mangle]
pub extern "C" fn anv_version() -> u32 {
    1
}

/// Allocate `len` bytes in linear memory for an input message.
#[no_mangle]
pub extern "C" fn anv_alloc(len: usize) -> *mut u8 {
    let mut v: Vec<u8> = Vec::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// Free a buffer from [`anv_alloc`]. `len` is the capacity passed to alloc.
#[no_mangle]
pub extern "C" fn anv_free(ptr: *mut u8, len: usize) {
    if ptr.is_null() { return; }
    unsafe {
        let _ = Vec::from_raw_parts(ptr, 0, len.max(1));
    }
}

/// Dispatch one Engine Contract JSON message. Returns the output byte length;
/// read the bytes with [`anv_output_ptr`] afterwards.
#[no_mangle]
pub extern "C" fn anv_dispatch(ptr: *const u8, len: usize) -> usize {
    let input = if ptr.is_null() || len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(ptr, len) }
    };
    let response = match serde_json::from_slice::<Value>(input) {
        Ok(msg) => {
            let ty = msg.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if ty == "init" {
                if let Some(m) = msg.get("mode").and_then(|v| v.as_str()).and_then(Mode::parse) {
                    // Initialise a fresh session if mode changes before first use,
                    // or reconfigure the current session in place.
                    unsafe {
                        if SESSION.is_none() {
                            SESSION = Some(Session::new(m, Limits::default(), BTreeMap::new()));
                            STATE = 1;
                        }
                    }
                }
            }
            session().dispatch(&msg)
        }
        Err(e) => serde_json::json!({"ok": false, "error": format!("invalid JSON message: {e}")}),
    };
    let bytes = serde_json::to_vec(&response).unwrap_or_else(|_| b"{\"ok\":false}".to_vec());
    unsafe {
        OUTPUT = bytes;
        OUTPUT.len()
    }
}

#[no_mangle]
pub extern "C" fn anv_output_ptr() -> *const u8 {
    unsafe {
        if OUTPUT.is_empty() { std::ptr::null() } else { OUTPUT.as_ptr() }
    }
}

#[no_mangle]
pub extern "C" fn anv_output_len() -> usize {
    unsafe { OUTPUT.len() }
}

/// State code: 0 = no session yet, 1 = ready.
#[no_mangle]
pub extern "C" fn anv_state() -> u32 {
    unsafe { STATE }
}
