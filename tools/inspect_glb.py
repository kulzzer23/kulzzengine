import struct

d = open(r"D:\kulzzengine\tools\birch.glb", "rb").read()
print("total", len(d))
print("hex0-31", " ".join(f"{b:02x}" for b in d[:32]))
print("hex32-63", " ".join(f"{b:02x}" for b in d[32:64]))
print("bytes12-15:", d[12:16])
print("bytes8-11:", d[8:12])
# Try parsing as: header(12) + chunk_count(4) + chunks
n = struct.unpack("<I", d[12:16])[0]
print("chunk_count at 12:", n)
# Try: maybe bytes 12-15 is actually the JSON chunk length
print("as length:", struct.unpack("<I", d[12:16])[0])
# Let's find the JSON chunk end by looking for the next chunk type
# Search for "BIN" type
idx = d.find(b"BIN")
print("BIN at", idx)
if idx > 0:
    print("before BIN:", d[idx-8:idx])
    print("BIN len:", struct.unpack("<I", d[idx-8:idx-4])[0])
    print("BIN type:", d[idx-4:idx])
# Find end of JSON
jstart = d.find(b"JSON")
print("JSON at", jstart)
print("JSON len:", struct.unpack("<I", d[jstart:jstart+4])[0])
print("JSON type:", d[jstart+4:jstart+8])
json_len = struct.unpack("<I", d[jstart:jstart+4])[0]
print("json data end:", jstart + 8 + json_len)