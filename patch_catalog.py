import os

BASE = r"D:\kulzzengine\crates\vfs_parser\src\catalog"

# Map: filename -> list of fn names to make pub(super)
# These are all functions called across sub-module boundaries
PATCH = {
    "loader.rs": [
        "find_field", "get_string", "get_bool", "get_int", "get_fixed",
        "get_color_rgb", "get_string_list", "get_fixed_map",
    ],
    "loader_entities.rs": [
        "parse_dynamic_var_decl", "build_event", "build_defines",
        "build_country", "build_good", "build_pop_type", "build_modifier",
        "build_building",
    ],
    "loader_mechanics.rs": [
        "build_mechanic", "parse_council_seats", "parse_situation_phases",
        "parse_thresholds", "parse_actions",
    ],
    "loader_effects.rs": [
        "parse_effects", "parse_effect_container", "parse_effect_entries",
    ],
    "validate.rs": [
        "validate_map_owner_links", "validate_map_rgo_links",
        "validate_cross_references", "validate_optional_modifier",
        "validate_optional_event", "validate_action_refs", "validate_effect_refs",
    ],
    "checksums.rs": [
        "compute_category_checksums", "compute_catalog_revision",
        "hash_str", "hash_fixed_map", "hash_actions", "hash_declarative_effect",
    ],
    "military.rs": [
        "insert_layered_military_def", "parse_unit_decl",
        "parse_tactic_decl", "parse_fort_decl",
    ],
}

# Functions that are generic (have <T> or <'a> after name)
GENERIC = {"find_field", "insert_layered_military_def"}

for filename, fn_names in PATCH.items():
    path = os.path.join(BASE, filename)
    with open(path, "r", encoding="utf-8") as f:
        content = f.read()
    
    for name in fn_names:
        # Match "fn name(" or "fn name<" or "fn name"
        # Replace with "pub(super) fn name(" (keeping generic params)
        old = f"fn {name}("
        new = f"pub(super) fn {name}("
        if old in content:
            content = content.replace(old, new, 1)
        else:
            # Maybe generic: "fn name<" or "fn name<'"
            old_g = f"fn {name}<"
            new_g = f"pub(super) fn {name}<"
            if old_g in content:
                content = content.replace(old_g, new_g, 1)
    
    # Fix struct ResolvedEntry in loader.rs  
    if filename == "loader.rs":
        content = content.replace("struct ResolvedEntry", "pub(super) struct ResolvedEntry", 1)
    
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(content)

print("All pub(super) patches applied")
for f in sorted(os.listdir(BASE)):
    if f.endswith(".rs"):
        with open(os.path.join(BASE, f), encoding="utf-8") as fh:
            lc = sum(1 for _ in fh)
        print(f"  {f}: {lc} lines")