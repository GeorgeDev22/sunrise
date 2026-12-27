import glob, struct, sys, zlib
n = 0
with open(sys.argv[2], 'wb') as out:
    for f in sorted(glob.glob(sys.argv[1] + '/**/region/r.*.mca', recursive=True)):
        d = open(f, 'rb').read()
        for i in range(1024):
            e = struct.unpack('>I', d[4 * i:4 * i + 4])[0]
            if not e or n >= 1500: continue
            at = (e >> 8) * 4096
            size, kind = struct.unpack('>IB', d[at:at + 5])
            if kind != 2: continue
            z = d[at + 5:at + 4 + size]; raw = zlib.decompress(z); n += 1
            out.write(struct.pack('<II', len(raw), len(z)) + raw + z)
print(n, 'chunks')
