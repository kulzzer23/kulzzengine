import os

BASE = r"D:\kulzzengine\crates\vfs_parser\src\catalog"

# Change all pub(super) fn to pub(crate) fn in all sub-files
for filename in os.listdir(BASE):
    if filename in ("mod.rs",) or not filename.endswith(".rs"):
        continue
    path = os.path.join(BASE, filename)
    with open(path, "r", encoding="utf-8") as f:
        content = f.read()
    content = content.replace("pub(super) fn ", "pub(crate) fn ")
    content = content.replace("pub(super) struct ", "pub(crate) struct ")
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(content)

print("Changed pub(super) -> pub(crate)")

# Now remove explicit cross-module imports, and replace with simple use super::*;
for filename in os.listdir(BASE):
    if filename in ("mod.rs",) or not filename.endswith(".rs"):
        continue
    path = os.path.join(BASE, filename)
    with open(path, "r", encoding="utf-8") as f:
        content = f.read()
    
    # Remove any explicit super:: submodule imports
    lines = content.split("\n")
    new_lines = []
    skip = False
    for line in lines:
        if line.startswith("use super::") and not line.startswith("use super::*"):
            skip = True
            continue
        if skip:
            if line.strip() == "" or not line.startswith("    ") and not line.startswith("\t"):
                skip = False
            else:
                continue
        if line.startswith("use super::*;"):
            continue  # remove old one, will add fresh
        new_lines.append(line)
    
    content = "\n".join(new_lines).strip()
    content = "use super::*;\n\n" + content if content else "use super::*;\n"
    
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(content)

print("Replaced explicit imports with use super::*;")

# Verify
for f in sorted(os.listdir(BASE)):
    if f.endswith(".rs"):
        with open(os.path.join(BASE, f), encoding="utf-8") as fh:
            first = fh.readlines()[:3]
        print(f"{f}: {''.join(first).strip()[:80]}")