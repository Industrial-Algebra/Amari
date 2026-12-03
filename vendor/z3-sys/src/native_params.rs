// SPDX-License-Identifier: MIT OR Apache-2.0

//! Exact typed reads of Z3's native parameter store.
//!
//! The public C API returns display strings, which lose precision for doubles
//! and cannot distinguish an absent override from its default. These functions
//! expose the typed values directly, including presence.

use core::ffi::{c_char, c_uint};

unsafe extern "C" {
    pub fn amari_z3_has_param(module: *const c_char, name: *const c_char) -> bool;
    pub fn amari_z3_get_uint(
        module: *const c_char,
        name: *const c_char,
        fallback: c_uint,
    ) -> c_uint;
    pub fn amari_z3_get_double(
        module: *const c_char,
        name: *const c_char,
        fallback: f64,
    ) -> f64;
}
