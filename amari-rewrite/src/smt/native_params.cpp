// SPDX-License-Identifier: MIT OR Apache-2.0

#include "util/gparams.h"

extern "C" {

unsigned int amari_z3_get_uint(
    char const* module,
    char const* name,
    unsigned int fallback) {
    if (module[0] == '\0') {
        return gparams::get_ref().get_uint(name, fallback);
    }
    return gparams::get_module(module).get_uint(name, fallback);
}

double amari_z3_get_double(char const* module, char const* name, double fallback) {
    if (module[0] == '\0') {
        return gparams::get_ref().get_double(name, fallback);
    }
    return gparams::get_module(module).get_double(name, fallback);
}

} // extern "C"
