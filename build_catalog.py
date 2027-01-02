import os

BASE = r"D:\kulzzengine\crates\vfs_parser\src\catalog"

COMMON_USE = """\
use crate::diagnostics::DiagnosticReport;
use crate::dsl::{DslDecl, DslField, DslValue, Span, parse_dsl_document};
use crate::map_data::LoadedMap;
use crate::schema::{EntityKind, SchemaRegistry, value_as_fixed};
use crate::vfs::VfsRoot;
use core_sim::Fixed64;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use xxhash_rust::xxh3::Xxh3;

"""

# Every non-defs sub-module needs these types from defs.rs
DEFS_USE = "use super::defs::*;\n\n"

CROSS = {
    "loader.rs": """\
use super::loader_entities::{
    build_building, build_country, build_defines, build_event,
    build_good, build_modifier, build_pop_type, parse_dynamic_var_decl,
};
use super::loader_mechanics::build_mechanic;
use super::military::{
    insert_layered_military_def, parse_fort_decl, parse_tactic_decl, parse_unit_decl,
};
use super::validate::{
    validate_cross_references, validate_map_owner_links, validate_map_rgo_links,
};
use super::checksums::{compute_catalog_revision, compute_category_checksums};

""",
    "loader_entities.rs": """\
use super::loader::{find_field, get_bool, get_color_rgb, get_fixed, get_fixed_map, get_int, get_string, get_string_list};
use super::loader_effects::parse_effect_container;

""",
    "loader_mechanics.rs": """\
use super::loader::{find_field, get_bool, get_fixed, get_int, get_string, get_string_list};
use super::loader_effects::parse_effects;

""",
    "loader_effects.rs": """\
use super::loader::{find_field, get_fixed, get_int, get_string};

""",
    "validate.rs": """\
use super::loader::get_string;
use super::checksums::{
    hash_actions, hash_declarative_effect, hash_fixed_map, hash_str,
};

""",
    "checksums.rs": "",
    "military.rs": """\
use super::loader::{get_fixed, get_int, get_string};

""",
}

VIS = {
    "loader.rs": ["find_field<'a>", "get_string", "get_bool", "get_int", "get_fixed", "get_color_rgb", "get_string_list", "get_fixed_map"],
    "loader_entities.rs": ["parse_dynamic_var_decl", "build_event", "build_defines", "build_country", "build_good", "build_pop_type", "build_modifier", "build_building"],
    "loader_mechanics.rs": ["build_mechanic", "parse_council_seats", "parse_situation_phases", "parse_thresholds", "parse_actions"],
    "loader_effects.rs": ["parse_effects", "parse_effect_container", "parse_effect_entries"],
    "validate.rs": ["validate_map_owner_links", "validate_map_rgo_links", "validate_cross_references", "validate_optional_modifier", "validate_optional_event", "validate_action_refs", "validate_effect_refs"],
    "checksums.rs": ["compute_category_checksums", "compute_catalog_revision", "hash_str", "hash_fixed_map", "hash_actions", "hash_declarative_effect"],
    "military.rs": ["insert_layered_military_def<T>", "parse_unit_decl", "parse_tactic_decl", "parse_fort_decl"],
}

with open(r"D:\kulzzengine\crates\vfs_parser\src\catalog.rs", encoding="utf-8") as f:
    lines = f.readlines()

def extract(ranges):
    return "".join(lines[s-1:e] for s, e in ranges)

parts = {
    "defs.rs": [(16, 531)],
    "loader.rs": [(533, 1017)],
    "loader_entities.rs": [(1019, 1409), (2854, 2926)],
    "loader_mechanics.rs": [(1411, 1965)],
    "loader_effects.rs": [(1967, 2293)],
    "validate.rs": [(2295, 2852), (2928, 2962)],
    "checksums.rs": [(2964, 3350)],
    "military.rs": [(3352, 3546)],
}

for filename, ranges in parts.items():
    content = extract(ranges)
    header = COMMON_USE
    if filename != "defs.rs":
        header += DEFS_USE
    header += CROSS.get(filename, "")
    full = header + content
    
    for fn_name in VIS.get(filename, []):
        for suffix in ["(", "<"]:
            old = f"fn {fn_name}{suffix}"
            if old in full:
                full = full.replace(old, f"pub(super) fn {fn_name}{suffix}", 1)
                break
    
    if filename == "loader.rs":
        full = full.replace("struct ResolvedEntry", "pub(super) struct ResolvedEntry", 1)
    
    with open(os.path.join(BASE, filename), "w", encoding="utf-8", newline="") as f:
        f.write(full)

print("Done")
for f in sorted(os.listdir(BASE)):
    if f.endswith(".rs"):
        with open(os.path.join(BASE, f), encoding="utf-8") as fh:
            lc = sum(1 for _ in fh)
        print(f"  {f}: {lc} lines")