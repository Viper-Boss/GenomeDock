# SPDX-License-Identifier: AGPL-3.0-only
"""Build a GD110 snapshot from public 1000 Genomes Project Phase 3 data.

Run manually with Python 3.10+ and requests. See docs/PHASED.md.
"""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import gzip
import hashlib
import json
import struct
import time

import requests

ROOT = Path(__file__).resolve().parents[1] / "crates/genome-service/src/genome/frequencies"
BASE = "https://ftp.1000genomes.ebi.ac.uk/vol1/ftp/release/20130502/"
PHASE = json.loads((ROOT / "phase3.json").read_bytes())
CODES = PHASE["codes"][:26]


def require(ok, msg):
    if not ok:
        raise ValueError(msg)


def fetch(name, start, size):
    for attempt in range(7):
        try:
            with requests.get(BASE + name, headers={"Range": f"bytes={start}-{start+size-1}"},
                              timeout=25, allow_redirects=False, stream=True) as data:
                require(data.status_code == 206, f"Range failed: {name}, HTTP {data.status_code}")
                require(data.headers["Content-Range"].startswith(f"bytes {start}-"), "Wrong offset")
                require(0 < int(data.headers["Content-Length"]) <= size, "Size")
                require(data.headers.get("Content-Encoding", "identity") == "identity", "Encoding")
                chunk = b"".join(data.iter_content(65536))
                require(0 < len(chunk) <= size and len(chunk) == int(data.headers["Content-Length"]), "Length")
                return chunk
        except (requests.RequestException, ValueError, OSError, KeyError):
            if attempt == 6:
                raise
            time.sleep(min(5, 2**attempt))


def index_offsets(name):
    # One chromosome per TBI. Linear index entries are BGZF virtual offsets.
    raw = gzip.decompress(fetch(name + ".tbi", 0, 1024*1024))

    def u32(i):
        return struct.unpack_from("<I", raw, i)[0]

    require(raw[:4] == b"TBI\x01" and u32(4) == 1, "Index format")
    pos = 36 + u32(32)
    bins = u32(pos)
    pos += 4
    offsets = {}
    for _ in range(bins):
        if u32(pos) >= 4681 and u32(pos+4):
            offsets[u32(pos)-4681] = struct.unpack_from("<Q", raw, pos+8)[0]
        pos += 8 + 16*u32(pos+4)
    linear = struct.unpack_from(f"<{u32(pos)}Q", raw, pos+4)
    # Single-base SNPs always occupy the finest bin. Long structural
    # variants may push a linear offset back by many megabases.
    return [offsets.get(i, entry) for i, entry in enumerate(linear)]


def lines(name, offset):
    start, skip = divmod(offset, 65536)
    raw = partial = b""
    for _ in range(32):
        chunk = fetch(name, start, 131072)
        start += len(chunk)
        raw += chunk
        while len(raw) >= 18:
            require(raw[12:16] == b"BC\x02\x00", "BGZF header")
            size = struct.unpack_from("<H", raw, 16)[0]+1
            if len(raw) < size:
                break
            block = gzip.decompress(raw[:size])
            raw = raw[size:]
            pieces = (partial + block[skip:]).split(b"\n")
            skip = 0
            partial = pieces.pop()
            yield from pieces
    raise ValueError("Marker not found within bounded scan")


def calls(name, index, marker, groups):
    pos = marker["grch37"]
    for line in lines(name, index[(pos-1) >> 14]):
        if line.startswith(b"#"):
            continue
        site = int(line.split(b"\t", 2)[1])
        require(site <= pos, "Missing marker " + marker["rsid"])
        if site < pos:
            continue
        row = line.decode("ascii").split("\t")
        if row[2] != "." and marker["rsid"] not in row[2].split(";"):
            continue
        require(row[0] == str(marker["chromosome"]) and row[3] == marker["reference"]
                and row[4] == marker["alt"] and row[8] == "GT"
                and len(row) == len(groups)+9, "Allele mismatch " + marker["rsid"])
        out = [[] for _ in CODES]
        for group, pair in zip(groups, row[9:], strict=True):
            require(pair in {"0|0", "0|1", "1|0", "1|1"}, "Unphased or missing call")
            out[group].extend((int(pair[0]), int(pair[2])))
        for k, seq in enumerate(out):
            require(len(seq) == PHASE["an"][k] and sum(seq) == marker["ac"][k],
                    "Cohort mismatch " + marker["rsid"])
        return out


def chromosome(chrom, panel):
    name = f"ALL.chr{chrom}.phase3_shapeit2_mvncall_integrated_v5b.20130502.genotypes.vcf.gz"
    index = index_offsets(name)
    ids = next(row for row in lines(name, 0) if row.startswith(b"#CHROM\t")).decode().split("\t")[9:]
    require(len(ids) == len(panel) == 2504 and set(ids) == set(panel), "Sample mismatch")
    groups = [panel[key] for key in ids]
    markers = sorted((m for m in PHASE["markers"] if m["chromosome"] == chrom), key=lambda m: m["grch37"])
    require(markers == sorted(markers, key=lambda m: m["grch38"]), "Build order")
    results = []
    previous = None
    for i, m in enumerate(markers):
        current = calls(name, index, m, groups)
        if previous:
            counts = []
            for a, b in zip(previous, current, strict=True):
                cells = [0]*4
                for x, y in zip(a, b, strict=True):
                    cells[x*2+y] += 1
                require(sum(cells) == len(a) and cells[2]+cells[3] == sum(a)
                        and cells[1]+cells[3] == sum(b), "Count mismatch")
                counts.append(cells)
            results.append({"rsids": [markers[i-1]["rsid"], m["rsid"]], "counts": counts})
        previous = current
    print("Verified chromosome", chrom, len(markers), flush=True)
    return results


def main():
    panel = {}
    for row in fetch("integrated_call_samples_v3.20130502.ALL.panel", 0, 65536).decode().splitlines()[1:]:
        key, code = row.split()[:2]
        require(key not in panel, "Duplicate sample")
        panel[key] = CODES.index(code)
    with ThreadPoolExecutor(7) as pool:
        pairs = [p for group in pool.map(lambda c: chromosome(c, panel), range(1, 23)) for p in group]
    require(len(pairs) == 88, "Missing pairs")
    snapshot = {"source": "1000 Genomes Project Phase 3 (doi:10.1038/nature15393)",
                "release": "20130502 v5b / GD110 phased v1", "codes": CODES, "pairs": pairs}
    dest = ROOT / "phased.json"
    part = dest.with_suffix(".json.part")
    content = json.dumps(snapshot, separators=(",", ":")).replace('{"rsids"', '\n{"rsids"')
    data = (content+"\n").encode()
    digest = hashlib.sha256(data).hexdigest()
    require(digest == "193d4f76c461dcc7cb45224c1bc04e752b3eed2e852cec998e8595e6f314ba91",
            f"Unexpected snapshot {digest}. Review the upstream release before updating.")
    print("Verified snapshot", digest)
    f = part.open("xb")
    try:
        with f:
            f.write(data)
        part.replace(dest)
    except OSError:
        part.unlink(missing_ok=True)
        raise
    print("Pairs with zero cells", {code: sum(0 in p["counts"][i] for p in pairs)
                                     for i, code in enumerate(CODES)})


if __name__ == "__main__":
    main()
