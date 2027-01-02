import sys

with open(r"D:\kulzzengine\crates\vfs_parser\src\catalog.rs", encoding="utf-8") as f:
    lines = f.readlines()

def write_part(filename, ranges):
    out_lines = ["use super::*;\n", "\n"]
    for start, end in ranges:
        out_lines.extend(lines[start-1:end])
    with open(r"D:\kulzzengine\crates\vfs_parser\src\catalog\\" + filename, "w", encoding="utf-8", newline="") as f:
        f.writelines(out_lines)

write_part("defs.rs", [(16, 531)])
write_part("loader.rs", [(533, 1017)])
write_part("loader_entities.rs", [(1019, 1409), (2854, 2926)])
write_part("loader_mechanics.rs", [(1411, 1965)])
write_part("loader_effects.rs", [(1967, 2293)])
write_part("validate.rs", [(2295, 2852), (2928, 2962)])
write_part("checksums.rs", [(2964, 3350)])
write_part("military.rs", [(3352, 3546)])

print("OK")

# Verify line counts
import os
for f in sorted(os.listdir(r"D:\kulzzengine\crates\vfs_parser\src\catalog")):
    if f.endswith(".rs"):
        with open(r"D:\kulzzengine\crates\vfs_parser\src\catalog\\" + f, encoding="utf-8") as fh:
            lc = len(fh.readlines())
        print(f"{f}: {lc} lines")