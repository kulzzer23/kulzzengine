import os

BASE = r"D:\kulzzengine\crates\vfs_parser\src\catalog"

# Mapping: filename -> explicit use statements to prepend
# Based on analysis of cross-module calls
IMPORTS = {
    "defs.rs": "",
    
    "loader.rs": (
        "use super::loader_entities::{\n"
        "    build_building, build_country, build_defines, build_event,\n"
        "    build_good, build_modifier, build_pop_type, parse_dynamic_var_decl,\n"
        "};\n"
        "use super::loader_mechanics::build_mechanic;\n"
        "use super::military::{\n"
        "    insert_layered_military_def, parse_fort_decl, parse_tactic_decl, parse_unit_decl,\n"
        "};\n"
        "use super::validate::{\n"
        "    validate_cross_references, validate_map_owner_links, validate_map_rgo_links,\n"
        "};\n"
        "use super::checksums::{compute_catalog_revision, compute_category_checksums};\n"
    ),
    
    "loader_entities.rs": (
        "use super::loader_effects::parse_effect_container;\n"
    ),
    
    "loader_mechanics.rs": (
        "use super::loader_effects::parse_effects;\n"
    ),
    
    "loader_effects.rs": "",
    
    "validate.rs": (
        "use super::checksums::{\n"
        "    hash_actions, hash_declarative_effect, hash_fixed_map, hash_str,\n"
        "};\n"
    ),
    
    "checksums.rs": "",
    "military.rs": "",
}

for filename, imports in IMPORTS.items():
    path = os.path.join(BASE, filename)
    with open(path, "r", encoding="utf-8") as f:
        content = f.read()
    
    # Remove the old "use super::*;" line
    content = content.replace("use super::*;\n\n", "")
    content = content.replace("use super::*;\n", "")
    content = content.replace("use super::*;", "")
    
    # Prepend explicit imports
    if imports:
        content = imports + "\n" + content
    
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(content)

print("Explicit imports applied")
for f in sorted(os.listdir(BASE)):
    if f.endswith(".rs"):
        with open(os.path.join(BASE, f), encoding="utf-8") as fh:
            first_lines = "".join(fh.readlines()[:8])
        print(f"\n--- {f} ---")
        print(first_lines[:300])